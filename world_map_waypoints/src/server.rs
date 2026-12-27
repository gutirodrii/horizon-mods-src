//! Lado servidor (opcional): dice a los invitados qué mundo es y cuenta a cada jugador con el mod qué
//! estructuras ha tenido a la vista.
//! Solo mira chunks ya cargados cerca de él, cada uno una vez, y no revela nada enterrado: las minas,
//! las fortalezas o los tesoros salen cuando el jugador está dentro.
use crate::net::{clamp_radius, StructuresMsg, WorldMsg, MAX_PER_MSG};
use crate::session;
use crate::structures::Structure;
use mod_api::{EntityRef, Heightmap, LevelRef, PlayerRef, ServerHost};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

/// Ticks entre dos repasos.
const PERIOD: u32 = 10;
/// Chunks nuevos que se miran por jugador y repaso.
const CHUNKS_PER_PASS: usize = 16;
/// Hasta dónde se mira, en chunks, a cielo abierto y bajo techo.
const REACH: i32 = 6;
const REACH_CEILING: i32 = 3;
/// Estructuras enterradas: solo cuentan con el jugador dentro.
const BURIED: [&str; 6] = ["mineshaft", "stronghold", "ancient_city", "trial_chambers", "buried_treasure", "nether_fossil"];
/// Puntos del chunk donde se pregunta.
const POINTS: [i32; 2] = [4, 12];

#[derive(Default)]
struct Sub {
    radius: i32,
    probed: HashSet<(String, i32, i32)>,
    /// (dimensión, estructura, chunk) ya contados.
    sent: HashSet<(String, String, i32, i32)>,
}

#[derive(Default)]
struct State {
    subs: HashMap<PlayerRef, Sub>,
    /// Quién ha preguntado qué mundo es.
    asked: Vec<PlayerRef>,
    clock: u32,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
pub static STRUCTURES: OnceLock<mod_api::ToClient<StructuresMsg>> = OnceLock::new();
pub static WORLD: OnceLock<mod_api::ToClient<WorldMsg>> = OnceLock::new();

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

/// Un cliente con el mod se presenta (o cambia su radio).
pub fn hello(player: PlayerRef, radius: i32) {
    with(|s| s.subs.entry(player).or_default().radius = clamp_radius(radius));
}

/// Un invitado pregunta qué mundo es; se le contesta en el siguiente tick.
pub fn ask_world(player: PlayerRef) {
    with(|s| {
        if !s.asked.contains(&player) {
            s.asked.push(player);
        }
    });
}

fn answer(host: &mut dyn ServerHost) {
    let asked = with(|s| std::mem::take(&mut s.asked));
    let Some(token) = WORLD.get().filter(|_| !asked.is_empty()) else { return };
    let id = session::encode_id(host.level("minecraft:overworld").and_then(|l| l.world_uid(&*host)));
    for player in asked {
        let _ = token.send(host, player, &WorldMsg { id: id.clone() });
    }
}

pub fn stopped() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn buried(id: &str) -> bool {
    BURIED.iter().any(|b| id.contains(b))
}

pub fn tick(host: &mut dyn ServerHost) {
    answer(host);
    let due = with(|s| {
        s.clock = s.clock.wrapping_add(1);
        s.clock % PERIOD == 0 && !s.subs.is_empty()
    });
    if !due {
        return;
    }
    let online = host.players().server_players();
    let players: Vec<PlayerRef> = with(|s| {
        s.subs.retain(|p, _| online.contains(p));
        s.subs.keys().copied().collect()
    });
    for player in players {
        // Se saca del estado mientras se usa: nunca se llama al juego con el cerrojo echado.
        let Some(mut sub) = with(|s| s.subs.get_mut(&player).map(std::mem::take)) else { continue };
        let found = look_around(host, player, &mut sub);
        with(|s| s.subs.insert(player, sub));
        let (Some((dimension, list)), Some(token)) = (found, STRUCTURES.get()) else { continue };
        for part in list.chunks(MAX_PER_MSG) {
            let _ = token.send(host, player, &StructuresMsg::new(&dimension, part));
        }
    }
}

fn look_around(host: &dyn ServerHost, player: PlayerRef, sub: &mut Sub) -> Option<(String, Vec<Structure>)> {
    let level = player.level(host)?;
    let dimension = player.dimension(host)?.to_string();
    let me = EntityRef::from(player).position(host)?.map(|v| v.floor() as i32);
    let ceiling = level.dimension_type(host).is_some_and(|t| t.has_ceiling);
    let mut out = Vec::new();
    let mut note = |sub: &mut Sub, pos: [i32; 3], inside: bool| {
        for s in level.structures_at(host, pos).unwrap_or_default() {
            if s.in_piece
                && (inside || !buried(&s.structure))
                && sub.sent.insert((dimension.clone(), s.structure.clone(), pos[0] >> 4, pos[2] >> 4))
            {
                out.push(Structure::at(&s.structure, pos));
            }
        }
    };
    note(sub, me, true);
    let reach = sub.radius.min(if ceiling { REACH_CEILING } else { REACH });
    let (pcx, pcz) = (me[0] >> 4, me[2] >> 4);
    let mut todo: Vec<(i32, i32)> = (-reach..=reach)
        .flat_map(|dz| (-reach..=reach).map(move |dx| (pcx + dx, pcz + dz)))
        .filter(|(x, z)| !sub.probed.contains(&(dimension.clone(), *x, *z)))
        .collect();
    todo.sort_by_key(|(x, z)| (x - pcx).pow(2) + (z - pcz).pow(2));
    for (cx, cz) in todo.into_iter().take(CHUNKS_PER_PASS) {
        let Some(points) = points(host, level, cx, cz, ceiling) else { continue };
        for p in points {
            note(sub, p, false);
        }
        sub.probed.insert((dimension.clone(), cx, cz));
    }
    (!out.is_empty()).then_some((dimension, out))
}

/// Dónde preguntar en un chunk cargado: la superficie y el fondo del agua, o varias alturas bajo techo.
fn points(host: &dyn ServerHost, level: LevelRef, cx: i32, cz: i32, ceiling: bool) -> Option<Vec<[i32; 3]>> {
    let chunk = level.chunk_ref(host, [cx, cz])?;
    let maps = [chunk.heightmap(host, Heightmap::WorldSurface)?, chunk.heightmap(host, Heightmap::OceanFloor)?];
    let mut out: Vec<[i32; 3]> = Vec::new();
    for lz in POINTS {
        for lx in POINTS {
            let mut ys: Vec<i32> = if ceiling {
                (36..=100).step_by(8).collect()
            } else {
                maps.iter().map(|m| i32::from(m[(lx + lz * 16) as usize]) - 1).collect()
            };
            ys.dedup();
            out.extend(ys.into_iter().map(|y| [cx * 16 + lx, y, cz * 16 + lz]));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_underground_is_not_revealed() {
        for id in ["minecraft:mineshaft_mesa", "minecraft:stronghold", "minecraft:buried_treasure", "minecraft:trial_chambers"] {
            assert!(buried(id));
        }
        for id in ["minecraft:village_plains", "minecraft:fortress", "minecraft:shipwreck", "minecraft:monument"] {
            assert!(!buried(id));
        }
    }
}
