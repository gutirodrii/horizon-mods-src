//! Lado servidor: guarda la orientación manual que anuncia el cliente y la aplica en cuanto el
//! jugador coloca de verdad ese bloque en esa posición.
//!
//! No se toca la colocación del juego (que sigue su camino y sus comprobaciones): una vez puesto el
//! bloque, el servidor solo reescribe sus propiedades de orientación. Un aviso caduca a los 3 segundos.
use crate::net::{Manual, ORIENTATION, sanitize};
use mod_api::{BlockUpdateFlags, HostBlockStates, IPayloadContext, ServerHost};
use std::sync::Mutex;

/// Ticks que vive un aviso sin cumplirse.
const LIFETIME: u32 = 60;
/// Distancia máxima (bloques) entre el jugador y lo que anuncia: algo más que su alcance.
const RANGE: f64 = 10.0;
/// Avisos pendientes como mucho (un cliente no puede llenar la cola).
const MAX_PENDING: usize = 128;

struct Pending {
    player: u128,
    manual: Manual,
    /// Bloque que había en cada posición cuando llegó el aviso; `None` hasta que el servidor lo mira.
    before: Option<Vec<Option<String>>>,
    age: u32,
}

static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

fn pending<R>(f: impl FnOnce(&mut Vec<Pending>) -> R) -> R {
    f(&mut PENDING.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Llega un aviso: se apunta (uno por jugador; si repite lo mismo solo se renueva).
pub fn handle(manual: Manual, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?.uuid();
    let manual = sanitize(manual);
    pending(|q| record(q, player, manual));
    Ok(())
}

fn record(q: &mut Vec<Pending>, player: u128, manual: Manual) {
    if manual.parts.is_empty() {
        q.retain(|p| p.player != player);
        return;
    }
    if let Some(existing) = q.iter_mut().find(|p| p.player == player) {
        if existing.manual == manual {
            existing.age = 0;
        } else {
            *existing = Pending {
                player,
                manual,
                before: None,
                age: 0,
            };
        }
    } else if q.len() < MAX_PENDING {
        q.push(Pending {
            player,
            manual,
            before: None,
            age: 0,
        });
    }
}

/// Cada tick: mira si el bloque anunciado ya se colocó y, si es así, lo orienta.
pub fn run_queued(host: &mut dyn ServerHost) {
    let mut jobs = pending(std::mem::take);
    let mut keep = Vec::new();
    for mut job in jobs.drain(..) {
        job.age += 1;
        if job.age > LIFETIME {
            continue;
        }
        let Some(player) = host.player(job.player) else {
            continue;
        };
        let Some(level) = player.level(host) else {
            continue;
        };
        let Some(first) = job.manual.parts.first() else {
            continue;
        };
        let Some(eye) = player.entity().eye_position(host) else {
            continue;
        };
        if !within(eye, first.pos(), RANGE) {
            keep.push(job);
            continue;
        }
        let ids: Vec<Option<String>> = job
            .manual
            .parts
            .iter()
            .map(|p| level.block_state(host, p.pos()).map(|s| s.block().id(host)))
            .collect();
        let Some(before) = job.before.clone() else {
            job.before = Some(ids);
            keep.push(job);
            continue;
        };
        // Colocado: el bloque principal es el esperado y antes no lo era.
        let placed = ids[0].as_deref() == Some(first.block.as_str()) && before[0] != ids[0];
        if !placed {
            keep.push(job);
            continue;
        }
        for part in &job.manual.parts {
            let Some(mut state) = level.block_state(host, part.pos()) else {
                continue;
            };
            if state.block().id(host) != part.block {
                continue;
            }
            let meta = host.block_states();
            let mut changed = false;
            for entry in &part.props {
                if !ORIENTATION.contains(&entry.name.as_str()) {
                    continue;
                }
                // Una losa doble no se vuelve a partir.
                if entry.name == "type"
                    && state.property(&meta, "type").ok().flatten() == Some("double")
                {
                    continue;
                }
                if let Ok(next) = state.with(&meta, &entry.name, &entry.value) {
                    changed |= next != state;
                    state = next;
                }
            }
            if changed {
                let _ = level.set_block(
                    host,
                    part.pos(),
                    state,
                    BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS,
                );
            }
        }
    }
    // Lo que llegó mientras tanto se conserva junto a lo pendiente.
    pending(|q| {
        let arrived = std::mem::take(q);
        *q = keep;
        for p in arrived {
            record(q, p.player, p.manual);
        }
    });
}

fn within(eye: [f64; 3], pos: [i32; 3], range: f64) -> bool {
    let d = [
        eye[0] - f64::from(pos[0]) - 0.5,
        eye[1] - f64::from(pos[1]) - 0.5,
        eye[2] - f64::from(pos[2]) - 0.5,
    ];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= range * range
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{Entry, PartMsg};

    fn manual(x: i32) -> Manual {
        Manual {
            parts: vec![PartMsg {
                x,
                y: 64,
                z: 0,
                block: "minecraft:oak_stairs".into(),
                props: vec![Entry {
                    name: "facing".into(),
                    value: "east".into(),
                }],
            }],
        }
    }

    #[test]
    fn one_notice_per_player() {
        let mut q = Vec::new();
        record(&mut q, 1, manual(0));
        record(&mut q, 2, manual(0));
        record(&mut q, 1, manual(5));
        assert_eq!(q.len(), 2);
        assert_eq!(
            q.iter().find(|p| p.player == 1).unwrap().manual.parts[0].x,
            5
        );
    }

    #[test]
    fn repeating_the_same_notice_only_renews_it() {
        let mut q = Vec::new();
        record(&mut q, 1, manual(0));
        q[0].before = Some(vec![Some("minecraft:air".into())]);
        q[0].age = 30;
        record(&mut q, 1, manual(0));
        assert_eq!(q[0].age, 0);
        assert!(q[0].before.is_some(), "no se olvida lo que había antes");
    }

    #[test]
    fn an_empty_notice_cancels() {
        let mut q = Vec::new();
        record(&mut q, 1, manual(0));
        record(&mut q, 1, Manual::default());
        assert!(q.is_empty());
    }

    #[test]
    fn the_queue_is_bounded() {
        let mut q = Vec::new();
        for player in 0..(MAX_PENDING as u128 + 50) {
            record(&mut q, player, manual(0));
        }
        assert_eq!(q.len(), MAX_PENDING);
    }

    #[test]
    fn range_check() {
        assert!(within([0.5, 65.0, 0.5], [0, 64, 0], 10.0));
        assert!(!within([40.0, 65.0, 0.5], [0, 64, 0], 10.0));
    }
}
