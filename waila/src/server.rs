//! Lado servidor: contesta qué energía, fluidos y objetos guarda el bloque que mira un jugador,
//! o cuánta vida tiene la criatura que mira.
//! Las preguntas se apuntan al llegar y se contestan al final del tick, fuera del turno del
//! jugador, como hace inventory_trash.
use crate::logic;
use crate::net::{Energy, Fluid, Health, INFO, Info, Item, Request};
use mod_api::{ENERGY, FLUIDS, IPayloadContext, ITEMS, ServerHost, VarInt, VarLong};
use std::sync::Mutex;

/// Distancia máxima (bloques) a la que se contesta: algo más que el alcance de un jugador.
const RANGE: f64 = 10.0;
/// Casillas que se miran como mucho (un contenedor enorme no frena el tick).
const MAX_SLOTS: usize = 512;
/// Depósitos de fluido que se mandan como mucho.
const MAX_TANKS: usize = 4;
/// Preguntas pendientes como mucho (un cliente no puede llenar la cola).
const MAX_QUEUE: usize = 256;

static QUEUE: Mutex<Vec<(u128, Request)>> = Mutex::new(Vec::new());

fn queue<R>(f: impl FnOnce(&mut Vec<(u128, Request)>) -> R) -> R {
    f(&mut QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Llega una pregunta: se apunta (una por jugador; vale la última).
pub fn handle(request: Request, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?.uuid();
    queue(|q| {
        q.retain(|(p, _)| *p != player);
        if q.len() < MAX_QUEUE {
            q.push((player, request));
        }
    });
    Ok(())
}

/// Contesta lo apuntado.
pub fn run_queued(host: &mut dyn ServerHost) {
    let jobs = queue(std::mem::take);
    let Some(token) = INFO.get() else { return };
    for (uuid, request) in jobs {
        let Some(player) = host.player(uuid) else { continue };
        let Some(eye) = player.entity().eye_position(host) else { continue };
        if let Some(id) = request.entity {
            let info = entity_info(host, eye, id.0 as u32);
            let _ = token.send(host, player, &info);
            continue;
        }
        let pos = request.pos();
        if !logic::within_range(eye, pos, RANGE) {
            continue;
        }
        let Some(level) = player.level(host) else { continue };
        let mut info = Info { x: pos[0], y: pos[1], z: pos[2], ..Info::default() };

        if let Some(energy) = level.capability(host, &ENERGY, pos, None) {
            let capacity = energy.capacity(host);
            if capacity > 0 {
                info.energy = Some(Energy {
                    amount: VarLong(energy.amount(host) as i64),
                    capacity: VarLong(capacity as i64),
                });
            }
        }

        if let Some(tanks) = level.capability(host, &FLUIDS, pos, None) {
            let size = tanks.size(host).min(MAX_TANKS);
            for i in 0..size {
                let Some(resource) = tanks.resource(host, i) else { continue };
                let amount = tanks.amount(host, i);
                if amount == 0 {
                    continue;
                }
                let Some(key) = resource.fluid().key() else { continue };
                let capacity = tanks.capacity(host, i, &resource);
                info.fluids.push(Fluid {
                    id: key.id(host),
                    amount: VarLong(amount as i64),
                    capacity: VarLong(capacity as i64),
                });
            }
        }

        if let Some(slots) = level.capability(host, &ITEMS, pos, None) {
            let size = slots.size(host).min(MAX_SLOTS);
            let mut found = Vec::new();
            for i in 0..size {
                let Some(resource) = slots.resource(host, i) else { continue };
                let amount = slots.amount(host, i);
                if amount > 0 {
                    found.push((resource.item().id(host), amount as i64));
                }
            }
            let merged = logic::merge_counts(found);
            info.distinct_items = VarInt(merged.len() as i32);
            info.items = merged
                .into_iter()
                .take(logic::MAX_ITEMS)
                .map(|(id, n)| Item { id, count: VarLong(n) })
                .collect();
        }

        // Se contesta siempre, aunque esté vacío: así el cliente borra lo que tuviera.
        let _ = token.send(host, player, &info);
    }
}

/// La vida de la criatura `id`, si está cerca del jugador.
fn entity_info(host: &mut dyn ServerHost, eye: [f64; 3], id: u32) -> Info {
    let mut info = Info { entity: Some(VarInt(id as i32)), ..Info::default() };
    let Some(entity) = host.entity(id) else { return info };
    if !entity.position(host).is_some_and(|at| logic::within_distance(eye, at, RANGE)) {
        return info;
    }
    if let Some(living) = host.living(entity)
        && let (Some(health), Some(max)) = (living.health(host), living.max_health(host))
    {
        info.health = Some(Health::new(health, max));
    }
    info
}
