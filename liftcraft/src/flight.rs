//! Viaje fluido: la cabina se retira del mundo y se desliza como entidades de visualización
//! (bloques que el cliente interpola), con los pasajeros sentados en asientos invisibles que se
//! mueven con ellas. Al llegar los bloques vuelven al mundo.
//!
//! El motor se queda en su sitio con la instantánea de la cabina guardada en su entidad de bloque,
//! así que si el servidor se detiene a medias la cabina se restaura en el punto de partida.
use crate::geometry;
use crate::model::Elevator;
use crate::snapshot::{self, Cell, Kind};
use crate::Keys;
use mod_api::{
    BlockKey, BlockState, BlockUpdateFlags, Compound, EntityRef, Flow, Host, HostBlockStates, LevelRef, ServerHost, Tag,
};
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

const FLAGS: BlockUpdateFlags = BlockUpdateFlags::CLIENTS;
/// Clave de la instantánea en la entidad de bloque del motor.
const FLIGHT_KEY: &str = "flight";
const DISPLAY: &str = "minecraft:block_display";
/// Ticks máximos de interpolación que admite una visualización.
const MAX_LERP: u32 = 59;

/// Entidades que son asientos del ascensor: no se puede bajar de ellas mientras viajan.
static SEATS: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub(crate) fn reset() {
    if let Ok(mut s) = SEATS.lock() {
        s.clear();
    }
}

/// Un pasajero y su asiento.
pub(crate) struct Seat {
    seat: u32,
    rider: u32,
    x: f64,
    z: f64,
}

/// Un viaje fluido en curso.
pub(crate) struct Flight {
    /// Donde se quedó el motor.
    pub origin: [i32; 3],
    cells: Vec<Cell>,
    shown: Vec<u32>,
    seats: Vec<Seat>,
}

fn key_of(keys: &Keys, kind: Kind) -> BlockKey {
    match kind {
        Kind::Platform => keys.platform,
        Kind::Core => keys.core,
        Kind::Glass => keys.glass,
        Kind::Selector => keys.selector,
        Kind::Door => keys.door,
    }
}

fn kind_of(keys: &Keys, block: BlockKey) -> Option<Kind> {
    Kind::ALL.into_iter().find(|k| key_of(keys, *k) == block)
}

fn is_air(keys: &Keys, b: Option<BlockKey>) -> bool {
    b.is_some_and(|b| keys.air.contains(&b))
}

fn rel(pos: [i32; 3], origin: [i32; 3]) -> [i32; 3] {
    [pos[0] - origin[0], pos[1] - origin[1], pos[2] - origin[2]]
}

fn as_f64(p: [i32; 3]) -> [f64; 3] {
    [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
}

/// Los bloques de la cabina tal y como están ahora.
fn capture(host: &dyn Host, level: LevelRef, keys: &Keys, e: &Elevator) -> Vec<Cell> {
    let states = host.block_states();
    let mut out = Vec::new();
    for c in geometry::cabin_cells(e.size, e.min_xz, e.motor[1], e.height) {
        let Some(state) = level.block_state(host, c) else { continue };
        let Some(kind) = kind_of(keys, state.block()) else { continue };
        let props = kind
            .properties()
            .iter()
            .filter_map(|p| state.property(&states, p).ok().flatten().map(|v| ((*p).to_owned(), v.to_owned())))
            .collect();
        out.push(Cell { rel: rel(c, e.motor), kind, props });
    }
    out
}

fn state_of(host: &dyn Host, keys: &Keys, cell: &Cell) -> Option<BlockState> {
    let states = host.block_states();
    let mut state = BlockState::of(&states, key_of(keys, cell.kind), &[]).ok()?;
    for (k, v) in &cell.props {
        if let Ok(next) = state.with(&states, k, v) {
            state = next;
        }
    }
    Some(state)
}

fn block_state_tag(name: &str, props: &[(String, String)]) -> Tag {
    let mut c = Compound::new();
    c.insert("Name".into(), Tag::String(name.into()));
    if !props.is_empty() {
        let mut p = Compound::new();
        for (k, v) in props {
            p.insert(k.as_str().into(), Tag::String(v.as_str().into()));
        }
        c.insert("Properties".into(), Tag::Compound(p));
    }
    Tag::Compound(c)
}

/// Crea una visualización de bloque (o un asiento: `minecraft:air`) y la deja fuera de los guardados.
fn spawn_display(host: &mut dyn ServerHost, dim: &str, at: [f64; 3], block: &str, props: &[(String, String)]) -> Option<u32> {
    let mut nbt = Compound::new();
    nbt.insert("block_state".into(), block_state_tag(block, props));
    nbt.insert("teleport_duration".into(), Tag::Int(1));
    let id = host.summon(dim, DISPLAY, at, nbt)?;
    if let Some(e) = host.entity(id) {
        let _ = e.set_saved(host, false);
    }
    Some(id)
}

fn discard(host: &mut dyn ServerHost, id: u32) {
    if let Some(e) = host.entity(id) {
        let _ = e.discard(host);
    }
}

/// Retira la cabina del mundo y la convierte en visualizaciones. `None` si no se pudo: el viaje
/// sigue entonces por pasos de bloque, y el mundo queda como estaba.
pub(crate) fn lift_off(host: &mut dyn ServerHost, level: LevelRef, dim: &str, keys: &Keys, e: &Elevator) -> Option<Flight> {
    let origin = e.motor;
    let cells = capture(&*host, level, keys, e);
    if cells.is_empty() {
        return None;
    }
    // Pasajeros: lo que hay sobre la plataforma, dentro de la cabina.
    let n = f64::from(e.size);
    let (x0, z0, y0) = (f64::from(e.min_xz[0]), f64::from(e.min_xz[1]), f64::from(origin[1]));
    let found = level
        .entities_in(&*host, [x0, y0 + 0.9, z0], [x0 + n, y0 + f64::from(e.height) + 0.5, z0 + n])
        .unwrap_or_default();
    let riders: Vec<(EntityRef, [f64; 3])> = found.into_iter().filter_map(|r| r.position(&*host).map(|p| (r, p))).collect();

    let mut flight = Flight { origin, cells, shown: Vec::new(), seats: Vec::new() };
    let mut ok = true;
    for c in &flight.cells {
        let at = as_f64(snapshot::place(origin, c.rel));
        match spawn_display(host, dim, at, c.kind.block_id(), &c.props) {
            Some(id) => flight.shown.push(id),
            None => {
                ok = false;
                break;
            }
        }
    }
    if ok {
        ok = save_snapshot(host, level, origin, Some(&flight.cells));
    }
    if !ok {
        for id in &flight.shown {
            discard(host, *id);
        }
        return None;
    }
    // Asientos. Lo que no puede sentarse (objetos sueltos) se queda como está.
    // El jugador sentado cuelga unos 0,6 bloques por debajo del punto del asiento.
    let top = y0 + 1.0 + crate::config::seat_rise();
    for (r, p) in riders {
        let Some(seat) = spawn_display(host, dim, [p[0], top, p[2]], "minecraft:air", &[]) else { continue };
        let Some(seat_entity) = host.entity(seat) else { continue };
        if let Ok(mut s) = SEATS.lock() {
            s.insert(seat);
        }
        if r.start_riding(host, seat_entity, true) {
            flight.seats.push(Seat { seat, rider: r.id(), x: p[0], z: p[2] });
        } else {
            if let Ok(mut s) = SEATS.lock() {
                s.remove(&seat);
            }
            discard(host, seat);
        }
    }
    // El mundo se queda sin cabina (el motor se queda como ancla).
    let air = keys.air[0];
    let air = BlockState::of(&host.block_states(), air, &[]).ok()?;
    for c in &flight.cells {
        let pos = snapshot::place(origin, c.rel);
        if pos != origin {
            let _ = level.set_block(host, pos, air, FLAGS);
        }
    }
    Some(flight)
}

/// Guarda (o borra) la instantánea en el motor.
fn save_snapshot(host: &mut dyn ServerHost, level: LevelRef, origin: [i32; 3], cells: Option<&[Cell]>) -> bool {
    let Some(be) = host.block_entity(level, origin) else { return false };
    let mut data = be.data(&*host).unwrap_or_default();
    match cells {
        Some(cells) => {
            data.insert(FLIGHT_KEY.into(), Tag::String(snapshot::encode(cells).as_str().into()));
        }
        None => {
            data.remove(&FLIGHT_KEY.into());
        }
    }
    be.replace_data(host, data).is_ok()
}

/// El motor guarda aún una instantánea (viaje interrumpido).
fn saved_snapshot(host: &dyn Host, level: LevelRef, origin: [i32; 3]) -> Option<Vec<Cell>> {
    let data = host.block_entity(level, origin)?.data(host)?;
    match data.get(&FLIGHT_KEY.into())? {
        Tag::String(s) => Some(snapshot::decode(&s.to_string_lossy())),
        _ => None,
    }
}

/// ¿Quedó un viaje a medias en el motor de `origin`?
pub(crate) fn interrupted(host: &dyn Host, level: LevelRef, origin: [i32; 3]) -> bool {
    saved_snapshot(host, level, origin).is_some()
}

/// Los bloques de la cabina vuelven a su sitio de partida tras un viaje interrumpido.
pub(crate) fn recover(host: &mut dyn ServerHost, level: LevelRef, keys: &Keys, origin: [i32; 3]) -> bool {
    let Some(cells) = saved_snapshot(&*host, level, origin) else { return false };
    for c in &cells {
        let pos = snapshot::place(origin, c.rel);
        if pos == origin || !is_air(keys, level.block(&*host, pos)) {
            continue;
        }
        if let Some(state) = state_of(&*host, keys, c) {
            let _ = level.set_block(host, pos, state, FLAGS);
        }
    }
    save_snapshot(host, level, origin, None)
}

/// ¿Está libre el camino para subir o bajar un bloque más desde el nivel `e.motor[1]`?
pub(crate) fn path_clear(host: &dyn Host, level: LevelRef, keys: &Keys, e: &Elevator, dir: i32) -> bool {
    let cells = geometry::cabin_cells(e.size, e.min_xz, e.motor[1], e.height);
    geometry::cells_to_clear(&cells, dir).into_iter().all(|c| is_air(keys, level.block(host, c)))
}

/// Empieza a recorrer un bloque: todo se desliza `dir` bloques durante `ticks` ticks.
pub(crate) fn begin_leg(host: &mut dyn ServerHost, flight: &Flight, dir: i32, ticks: u32) {
    let ticks = ticks.clamp(1, MAX_LERP);
    let ids = flight.shown.iter().chain(flight.seats.iter().map(|s| &s.seat));
    for id in ids {
        let Some(entity) = host.entity(*id) else { continue };
        if let Some(display) = host.display(entity) {
            let _ = display.set_teleport_duration(host, ticks as i32);
        }
        if let Some(p) = entity.position(&*host) {
            let _ = entity.teleport_to(host, [p[0], p[1] + f64::from(dir), p[2]], None);
        }
    }
}

/// La cabina vuelve al mundo con la plataforma en `e.motor`, y los pasajeros se bajan en ella.
pub(crate) fn land(host: &mut dyn ServerHost, level: LevelRef, keys: &Keys, flight: Flight, e: &Elevator) {
    let at = e.motor;
    // El motor de salida solo se retira si sigue ahí; si alguien lo rompió en el viaje, la
    // cabina llega sin él (el jugador ya tiene su objeto) y no se duplica.
    let core_alive = level.block(&*host, flight.origin) == Some(keys.core);
    if core_alive && let Ok(air) = BlockState::of(&host.block_states(), keys.air[0], &[]) {
        let _ = level.set_block(host, flight.origin, air, FLAGS);
    }
    for c in &flight.cells {
        if c.kind == Kind::Core && !core_alive {
            continue;
        }
        let pos = snapshot::place(at, c.rel);
        if !is_air(keys, level.block(&*host, pos)) {
            continue;
        }
        let Some(state) = state_of(&*host, keys, c) else { continue };
        if level.set_block(host, pos, state, FLAGS).is_ok() && c.kind == Kind::Core {
            let mut here = e.clone();
            here.motor = pos;
            if let Some(be) = host.block_entity(level, pos) {
                let mut data = Compound::new();
                data.insert("lift".into(), Tag::String(here.to_text().as_str().into()));
                let _ = be.replace_data(host, data);
            }
        }
    }
    // Pasajeros: se bajan de su asiento y quedan de pie sobre la plataforma.
    let floor = f64::from(at[1]) + 1.0;
    for s in &flight.seats {
        if let Ok(mut set) = SEATS.lock() {
            set.remove(&s.seat);
        }
        let Some(rider) = host.entity(s.rider) else { continue };
        let _ = rider.stop_riding(host);
        let _ = rider.teleport_to(host, [s.x, floor, s.z], None);
        let _ = rider.reset_fall_distance(host);
    }
    for id in flight.shown.iter().chain(flight.seats.iter().map(|s| &s.seat)) {
        discard(host, *id);
    }
}

/// Nadie baja de un asiento del ascensor mientras viaja.
pub(crate) fn on_mount(event: &mod_api::EntityMountEvent<'_>) -> Flow {
    if event.mounting {
        return Flow::Continue;
    }
    match SEATS.lock() {
        Ok(s) if s.contains(&event.vehicle) => Flow::Cancel,
        _ => Flow::Continue,
    }
}
