//! Lado servidor: ascensores en marcha, vinculación, paneles y desplazamiento de la cabina.
//!
//! Los datos permanentes viven en la entidad de bloque del motor (texto de `model::Elevator`) y en
//! la de cada panel (a qué ascensor pertenece). El estado de marcha (cola, fase) vive en memoria
//! y se reconstruye al volver a usar el ascensor.
#![allow(clippy::too_many_arguments)]
use crate::cabin;
use crate::flight::{self, Flight};
use crate::geometry::{self, GeomError};
use crate::machine::{Event, Machine, Request};
use crate::model::{self, Elevator, Floor, FloorError, Status};
use crate::motion;
use crate::{View, ViewFloor, KEYS};
use mod_api::{HostBlockStates, 
    BlockEntityRef, BlockKey, BlockState, BlockUpdateFlags, Compound, EntityRef, Flow, Hand, Host, HostSide,
    InteractionResult, LevelRef, PlayerRef, ServerHost, SoundSource, Tag, Text,
};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// Distancia máxima (bloques) a la que se puede manejar un ascensor desde su interfaz.
pub const REACH: f64 = 10.0;
/// Rango de búsqueda vertical del motor en su columna.
const WORLD_Y: std::ops::RangeInclusive<i32> = -64..=320;
/// Alcance (bloques) de los avisos y sonidos de un ascensor.
const NEAR: f64 = 24.0;
const FLAGS: BlockUpdateFlags = BlockUpdateFlags::CLIENTS;

pub const LINKER_ID: &str = "liftcraft:elevator_linker";

// ---------------------------------------------------------------------------------------------
// Estado en memoria.

struct Rt {
    machine: Machine,
    e: Elevator,
    steps: u32,
    /// Viaje fluido en curso: la cabina está fuera del mundo.
    flight: Option<Flight>,
}

type RtKey = (String, String);
/// Motor elegido con el vinculador: dimensión, columna del motor e identificador del ascensor.
type Pending = (String, [i32; 2], String);
static RUNTIME: LazyLock<Mutex<HashMap<RtKey, Rt>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Selección del vinculador de cada jugador.
static PENDING: LazyLock<Mutex<HashMap<u128, Pending>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static TICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn reset() {
    if let Ok(mut r) = RUNTIME.lock() {
        r.clear();
    }
    if let Ok(mut p) = PENDING.lock() {
        p.clear();
    }
    flight::reset();
}

fn take_rt(dim: &str, e: &Elevator) -> Rt {
    let key = (dim.to_owned(), e.id.clone());
    let existing = RUNTIME.lock().ok().and_then(|mut r| r.remove(&key));
    match existing {
        Some(mut rt) => {
            // Los datos guardados mandan en lo permanente; la marcha es la del runtime.
            let (status_keep, motor) = (rt.e.status, rt.e.motor);
            rt.e = e.clone();
            rt.e.status = status_keep;
            rt.e.motor = motor;
            rt
        }
        None => {
            let mut fresh = e.clone();
            // Tras reiniciar el servidor no puede seguir "en marcha".
            fresh.status = Status::Idle;
            Rt { machine: Machine::new(crate::config_speed()), e: fresh, steps: 0, flight: None }
        }
    }
}

fn put_rt(dim: &str, rt: Rt) {
    if let Ok(mut r) = RUNTIME.lock() {
        r.insert((dim.to_owned(), rt.e.id.clone()), rt);
    }
}

// ---------------------------------------------------------------------------------------------
// Lectura y escritura de datos.

fn is_air(keys: &crate::Keys, b: Option<BlockKey>) -> bool {
    b.is_some_and(|b| keys.air.contains(&b))
}

fn read_elevator(host: &dyn Host, be: BlockEntityRef) -> Option<Elevator> {
    let data = be.data(host)?;
    match data.get(&"lift".into())? {
        Tag::String(s) => Elevator::from_text(&s.to_string_lossy()),
        _ => None,
    }
}

fn elevator_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Elevator> {
    read_elevator(host, host.block_entity(level, pos)?)
}

fn write_elevator(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], e: &Elevator) -> bool {
    let Some(be) = host.block_entity(level, pos) else { return false };
    let mut data = be.data(&*host).unwrap_or_default();
    data.insert("lift".into(), Tag::String(e.to_text().as_str().into()));
    be.replace_data(host, data).is_ok()
}

/// Centro desde el que se mide el alcance: la cabina, que en un viaje fluido ya no está en el motor.
fn reach_center(dim: &str, id: Option<&str>, motor: [i32; 3]) -> [f64; 3] {
    let live = id.and_then(|id| {
        RUNTIME.lock().ok().and_then(|r| r.get(&(dim.to_owned(), id.to_owned())).map(|rt| rt.e.motor[1]))
    });
    center([motor[0], live.unwrap_or(motor[1]), motor[2]])
}

/// Guarda el ascensor en su motor. En un viaje fluido el motor sigue donde salió.
fn persist(host: &mut dyn ServerHost, level: LevelRef, rt: &Rt) -> bool {
    match &rt.flight {
        Some(f) => {
            let mut e = rt.e.clone();
            e.motor = f.origin;
            write_elevator(host, level, f.origin, &e)
        }
        None => write_elevator(host, level, rt.e.motor, &rt.e),
    }
}

/// A qué ascensor pertenece un panel: id y columna del motor.
fn read_link(host: &dyn Host, level: LevelRef, panel: [i32; 3]) -> Option<(String, [i32; 2])> {
    let data = host.block_entity(level, panel)?.data(host)?;
    let id = match data.get(&"lift_id".into())? {
        Tag::String(s) => s.to_string_lossy(),
        _ => return None,
    };
    let (x, z) = match (data.get(&"col_x".into())?, data.get(&"col_z".into())?) {
        (Tag::Int(x), Tag::Int(z)) => (*x, *z),
        _ => return None,
    };
    (!id.is_empty()).then_some((id, [x, z]))
}

fn write_link(host: &mut dyn ServerHost, level: LevelRef, panel: [i32; 3], link: Option<(&str, [i32; 2])>) -> bool {
    let Some(be) = host.block_entity(level, panel) else { return false };
    let mut data = Compound::new();
    if let Some((id, col)) = link {
        data.insert("lift_id".into(), Tag::String(id.into()));
        data.insert("col_x".into(), Tag::Int(col[0]));
        data.insert("col_z".into(), Tag::Int(col[1]));
    }
    be.replace_data(host, data).is_ok()
}

/// Busca el motor de un ascensor en su columna (el motor solo se mueve en vertical).
fn find_motor(host: &dyn Host, level: LevelRef, keys: &crate::Keys, col: [i32; 2], id: &str) -> Option<[i32; 3]> {
    for y in WORLD_Y {
        let p = [col[0], y, col[1]];
        if level.block(host, p) == Some(keys.core) && elevator_at(host, level, p).is_some_and(|e| e.id == id) {
            return Some(p);
        }
    }
    None
}

/// Motor cercano a una pieza de la cabina (panel interior): el más próximo bajo ella.
fn find_core_near(host: &dyn Host, level: LevelRef, keys: &crate::Keys, at: [i32; 3]) -> Option<[i32; 3]> {
    let reach = i32::from(model::MAX_SIZE);
    let mut best: Option<([i32; 3], i32)> = None;
    for dx in -reach..=reach {
        for dz in -reach..=reach {
            for dy in 0..model::MAX_CABIN_HEIGHT {
                let p = [at[0] + dx, at[1] - dy, at[2] + dz];
                if level.block(host, p) == Some(keys.core) {
                    let d = dx * dx + dz * dz + dy * dy;
                    if best.is_none_or(|(_, bd)| d < bd) {
                        best = Some((p, d));
                    }
                }
            }
        }
    }
    best.map(|(p, _)| p)
}

// ---------------------------------------------------------------------------------------------
// Mensajes y sonidos.

fn say(host: &mut dyn ServerHost, player: PlayerRef, msg: &str, ok: bool) {
    let color = if ok { "§a" } else { "§c" };
    let _ = player.action_bar(host, Text::literal(format!("{color}{msg}")));
}

fn center(pos: [i32; 3]) -> [f64; 3] {
    [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5]
}

fn sound(host: &mut dyn ServerHost, level: LevelRef, name: &str, at: [f64; 3], volume: f32, pitch: f32) {
    let _ = level.play_sound(host, name, at, SoundSource::Blocks, volume, pitch);
}

/// Avisa a los jugadores cercanos al motor.
fn notify_near(host: &mut dyn ServerHost, level: LevelRef, motor: [i32; 3], msg: &str, ok: bool) {
    let c = center(motor);
    for p in level.online_players(&*host).unwrap_or_default() {
        let Some(pos) = EntityRef::from(p).position(&*host) else { continue };
        let d2: f64 = (0..3).map(|i| (pos[i] - c[i]).powi(2)).sum();
        if d2 <= NEAR * NEAR {
            say(host, p, msg, ok);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Geometría contra el mundo.

fn refresh_geometry(host: &dyn Host, level: LevelRef, keys: &crate::Keys, e: &mut Elevator) -> Result<(), GeomError> {
    let is_platform = |p: [i32; 3]| {
        let b = level.block(host, p);
        b == Some(keys.platform) || b == Some(keys.core)
    };
    let (size, min) = geometry::detect_platform(e.motor, is_platform)?;
    e.size = size;
    e.min_xz = min;
    let is_part = |p: [i32; 3]| {
        let b = level.block(host, p);
        b == Some(keys.glass) || b == Some(keys.selector) || b == Some(keys.door)
    };
    e.height = geometry::cabin_height(size, min, e.motor[1], is_part);
    Ok(())
}

/// Comprobaciones antes de salir: plataforma, guías continuas y trayecto despejado hasta `target`.
fn preflight(host: &dyn Host, level: LevelRef, keys: &crate::Keys, e: &mut Elevator, target: i32) -> Result<(), &'static str> {
    refresh_geometry(host, level, keys, e).map_err(|g| match g {
        GeomError::NotSquare => "La plataforma debe ser un cuadrado completo (1x1 a 3x3)",
        GeomError::TooBig => "La plataforma no puede superar 3x3",
        _ => "No hay plataforma bajo el motor",
    })?;
    let (lo, hi) = match e.travel_range() {
        Some((lo, hi)) => (lo.min(target).min(e.motor[1]), hi.max(target).max(e.motor[1])),
        None => (e.motor[1], e.motor[1]),
    };
    if hi - lo > model::MAX_TRAVEL {
        return Err("El recorrido supera los 128 bloques");
    }
    let top = hi + i32::from(e.height) - 1;
    let is_rail = |p: [i32; 3]| level.block(host, p) == Some(keys.rail);
    e.rail_axis = geometry::check_rails(e.size, e.min_xz, lo, top, e.rail_axis, is_rail)
        .map_err(|_| "Faltan guías: hacen falta dos líneas continuas en lados opuestos del hueco")?;
    // Trayecto despejado: se simula cada paso.
    let dir = (target - e.motor[1]).signum();
    let mut y = e.motor[1];
    while y != target {
        let cells = geometry::cabin_cells(e.size, e.min_xz, y, e.height);
        for c in geometry::cells_to_clear(&cells, dir) {
            if !is_air(keys, level.block(host, c)) {
                return Err("Hay un obstáculo en el hueco");
            }
        }
        y += dir;
    }
    Ok(())
}

fn air_state(host: &dyn Host, keys: &crate::Keys) -> Option<BlockState> {
    BlockState::of(&host.block_states(), keys.air[0], &[]).ok()
}

/// El mundo del juego visto por `cabin::move_cabin`: cada bloque viaja con los datos de su
/// entidad de bloque (el motor guarda ahí el ascensor).
struct GameWorld<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    keys: &'a crate::Keys,
    air: BlockState,
}

impl cabin::CabinWorld for GameWorld<'_> {
    type Block = (BlockState, Option<Compound>);

    fn is_free(&self, pos: [i32; 3]) -> bool {
        is_air(self.keys, self.level.block(&*self.host, pos))
    }

    fn get(&self, pos: [i32; 3]) -> Option<Self::Block> {
        let state = self.level.block_state(&*self.host, pos)?;
        let data = if state.block() == self.keys.core {
            self.host.block_entity(self.level, pos).and_then(|be| be.data(&*self.host))
        } else {
            None
        };
        Some((state, data))
    }

    fn put(&mut self, pos: [i32; 3], block: &Self::Block) -> bool {
        if self.level.set_block(self.host, pos, block.0, FLAGS).is_err() {
            return false;
        }
        if let Some(data) = &block.1
            && let Some(be) = self.host.block_entity(self.level, pos) {
                let _ = be.replace_data(self.host, data.clone());
            }
        true
    }

    fn clear(&mut self, pos: [i32; 3]) -> bool {
        self.level.set_block(self.host, pos, self.air, FLAGS).is_ok()
    }
}

/// Desplaza la cabina un bloque. Todo o nada: si algo falla a medias se deshace lo hecho.
fn shift(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, e: &mut Elevator, dir: i32) -> Result<(), cabin::MoveError> {
    let cells = geometry::cabin_cells(e.size, e.min_xz, e.motor[1], e.height);
    let air = air_state(&*host, keys).ok_or(cabin::MoveError::WriteFailed)?;
    // Pasajeros: lo que hay sobre la plataforma, dentro de la cabina.
    let n = f64::from(e.size);
    let (x0, z0) = (f64::from(e.min_xz[0]), f64::from(e.min_xz[1]));
    let y0 = f64::from(e.motor[1]);
    let riders = level
        .entities_in(&*host, [x0, y0 + 0.9, z0], [x0 + n, y0 + f64::from(e.height) + 0.5, z0 + n])
        .unwrap_or_default();
    let riders: Vec<(EntityRef, [f64; 3])> =
        riders.into_iter().filter_map(|r| r.position(&*host).map(|p| (r, p))).collect();

    cabin::move_cabin(&mut GameWorld { host: &mut *host, level, keys, air }, &cells, dir)?;
    e.motor[1] += dir;
    // El motor guarda su nueva posición.
    let motor = e.motor;
    write_elevator(host, level, motor, e);
    // Pasajeros: se mueven con la cabina, sin daño por caída.
    for (r, p) in riders {
        let _ = r.teleport_to(host, [p[0], p[1] + f64::from(dir), p[2]], None);
        let _ = r.reset_fall_distance(host);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Indicadores.

fn set_property(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], block: BlockKey, name: &str, value: &str) {
    let Some(state) = level.block_state(&*host, pos) else { return };
    if state.block() != block {
        return;
    }
    if state.property(&host.block_states(), name).ok().flatten() == Some(value) {
        return;
    }
    if let Ok(next) = state.with(&host.block_states(), name, value) {
        let _ = level.set_block(host, pos, next, FLAGS);
    }
}

/// Pone el indicador de todos los paneles de llamada y de los paneles interiores de la cabina.
fn refresh_indicators(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, e: &Elevator) {
    for f in &e.floors {
        let status = model::panel_status(e.status, e.current_y(), f.y);
        set_property(host, level, f.panel, keys.call_panel, "status", status);
    }
    for c in geometry::cabin_cells(e.size, e.min_xz, e.motor[1], e.height) {
        let status = model::panel_status(e.status, e.current_y(), e.current_y());
        set_property(host, level, c, keys.selector, "status", status);
    }
}

fn set_doors(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, cells: &[[i32; 3]], open: bool) {
    let value = if open { "true" } else { "false" };
    for c in cells {
        set_property(host, level, *c, keys.door, "open", value);
    }
}

/// Puertas de la cabina (encima de la plataforma): viajan con ella.
fn cabin_door_cells(e: &Elevator) -> Vec<[i32; 3]> {
    geometry::cabin_cells(e.size, e.min_xz, e.motor[1], e.height).into_iter().filter(|c| c[1] > e.motor[1]).collect()
}

/// Abre las puertas de la cabina y las de la planta a nivel `floor_y`.
fn open_doors(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, e: &Elevator, floor_y: i32) {
    let mut cells = cabin_door_cells(e);
    cells.extend(geometry::entrance_cells(e.size, e.min_xz, floor_y));
    set_doors(host, level, keys, &cells, true);
}

/// Cierra todas las puertas del ascensor: las de la cabina y las de todas sus plantas.
fn close_doors(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, e: &Elevator) {
    let mut cells = cabin_door_cells(e);
    for f in &e.floors {
        cells.extend(geometry::entrance_cells(e.size, e.min_xz, f.y));
    }
    set_doors(host, level, keys, &cells, false);
}

/// Quita las plantas cuyo panel ya no existe (solo si el chunk está cargado).
fn prune_floors(host: &dyn Host, level: LevelRef, keys: &crate::Keys, e: &mut Elevator) -> bool {
    let before = e.floors.len();
    e.floors.retain(|f| match level.block(host, f.panel) {
        Some(b) => b == keys.call_panel,
        None => true,
    });
    e.floors.len() != before
}

// ---------------------------------------------------------------------------------------------
// Marcha.

/// Empieza el recorrido del siguiente bloque de un viaje fluido (la máquina ya espera `wait` ticks).
/// `false` si el hueco está obstruido.
fn begin_leg(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, rt: &mut Rt) -> bool {
    let crate::machine::Phase::Moving { dir, wait, .. } = rt.machine.phase else { return true };
    if !flight::path_clear(&*host, level, keys, &rt.e, dir) {
        return false;
    }
    if let Some(f) = &rt.flight {
        flight::begin_leg(host, f, dir, wait);
    }
    true
}

/// La cabina vuelve al mundo si viajaba como visualizaciones.
fn land_flight(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, rt: &mut Rt) {
    if let Some(f) = rt.flight.take() {
        flight::land(host, level, keys, f, &rt.e);
    }
}

fn handle_event(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, rt: &mut Rt, ev: Event) {
    let motor = rt.e.motor;
    let at = center(motor);
    match ev {
        Event::Close => {
            let target = rt.machine.target().unwrap_or(motor[1]);
            match preflight(&*host, level, keys, &mut rt.e, target) {
                Ok(()) => {
                    rt.e.status = if target > motor[1] { Status::Up } else { Status::Down };
                    rt.steps = 0;
                    close_doors(host, level, keys, &rt.e);
                    sound(host, level, "liftcraft:lift.door_close", at, 1.0, 1.0);
                    persist(host, level, rt);
                    refresh_indicators(host, level, keys, &rt.e);
                }
                Err(msg) => {
                    let blocked = rt.machine.fail();
                    handle_event(host, level, keys, rt, blocked);
                    notify_near(host, level, rt.e.motor, &format!("⚠ {msg}"), false);
                }
            }
        }
        Event::Step(dir) if rt.flight.is_some() => {
            // Viaje fluido: la cabina ya ha llegado a su nivel; solo se anota.
            rt.e.motor[1] += dir;
            rt.steps += 1;
            if rt.steps % 3 == 1 {
                sound(host, level, "liftcraft:lift.motor", center(rt.e.motor), 0.6, 1.0);
            }
            match rt.machine.step_result(true, rt.e.motor[1]) {
                Some(next) => handle_event(host, level, keys, rt, next),
                None => {
                    if !begin_leg(host, level, keys, rt) {
                        let blocked = rt.machine.fail();
                        handle_event(host, level, keys, rt, blocked);
                        notify_near(host, level, rt.e.motor, "⚠ Ascensor detenido: obstáculo en el hueco", false);
                    }
                }
            }
        }
        Event::Step(dir) => {
            let result = shift(host, level, keys, &mut rt.e, dir);
            let ok = result.is_ok();
            rt.steps += 1;
            if ok && rt.steps % 3 == 1 {
                sound(host, level, "liftcraft:lift.motor", center(rt.e.motor), 0.6, 1.0);
            }
            if let Some(next) = rt.machine.step_result(ok, rt.e.motor[1]) {
                handle_event(host, level, keys, rt, next);
            }
            if !ok {
                notify_near(host, level, rt.e.motor, "⚠ Ascensor detenido: obstáculo en el hueco", false);
            }
        }
        Event::Arrive(y) => {
            land_flight(host, level, keys, rt);
            rt.e.status = Status::Idle;
            sound(host, level, "liftcraft:lift.arrive", at, 1.0, 1.0);
            sound(host, level, "liftcraft:lift.door_open", at, 1.0, 1.0);
            open_doors(host, level, keys, &rt.e, y);
            persist(host, level, rt);
            refresh_indicators(host, level, keys, &rt.e);
            let name = rt.e.floor_at(y).and_then(|i| rt.e.floors.get(i)).map(|f| f.name.clone());
            if let Some(name) = name {
                notify_near(host, level, rt.e.motor, &format!("● {name}"), true);
            }
        }
        Event::Reopen => {
            sound(host, level, "liftcraft:lift.door_open", at, 1.0, 1.0);
        }
        Event::Blocked => {
            land_flight(host, level, keys, rt);
            rt.e.status = Status::Blocked;
            sound(host, level, "liftcraft:lift.blocked", center(rt.e.motor), 1.0, 1.0);
            persist(host, level, rt);
            refresh_indicators(host, level, keys, &rt.e);
        }
        Event::Recovered => {
            rt.e.status = Status::Idle;
            persist(host, level, rt);
            refresh_indicators(host, level, keys, &rt.e);
        }
    }
}

/// Un tick del servidor: avanza los ascensores que están en marcha.
pub fn tick(host: &mut dyn ServerHost) {
    TICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let Some(keys) = KEYS.get().copied() else { return };
    let active: Vec<RtKey> = match RUNTIME.lock() {
        Ok(r) => r
            .iter()
            .filter(|(_, rt)| rt.machine.phase != crate::machine::Phase::Idle || !rt.machine.queue.is_empty())
            .map(|(k, _)| k.clone())
            .collect(),
        Err(_) => return,
    };
    for key in active {
        let Some(mut rt) = RUNTIME.lock().ok().and_then(|mut r| r.remove(&key)) else { continue };
        let Some(level) = host.level(&key.0) else {
            put_rt(&key.0, rt);
            continue;
        };
        // El motor debe seguir donde se le espera; si no existe, el ascensor se olvida.
        // En un viaje fluido el motor se queda en el punto de partida.
        let anchor = rt.flight.as_ref().map_or(rt.e.motor, |f| f.origin);
        match level.block(&*host, anchor) {
            Some(b) if b == keys.core => {}
            Some(_) if rt.flight.is_some() => {}
            Some(_) => continue,
            None => {
                // Chunk descargado: se pausa sin perder la cola.
                put_rt(&key.0, rt);
                continue;
            }
        }
        rt.machine.speed = motion::clamp_speed(crate::config_speed());
        let before = rt.machine.phase;
        let ev = rt.machine.tick(rt.e.motor[1]);
        let departing = matches!(before, crate::machine::Phase::Closing { .. })
            && matches!(rt.machine.phase, crate::machine::Phase::Moving { .. });
        if departing && crate::config::smooth() {
            rt.flight = flight::lift_off(host, level, &key.0, &keys, &rt.e);
            if rt.flight.is_some() && !begin_leg(host, level, &keys, &mut rt) {
                let blocked = rt.machine.fail();
                handle_event(host, level, &keys, &mut rt, blocked);
            }
        }
        if let Some(ev) = ev {
            handle_event(host, level, &keys, &mut rt, ev);
        }
        put_rt(&key.0, rt);
    }
}

// ---------------------------------------------------------------------------------------------
// Acciones de jugadores.

fn new_elevator(host: &dyn Host, level: LevelRef, keys: &crate::Keys, dim: &str, motor: [i32; 3]) -> Elevator {
    let seed = TICKS.load(std::sync::atomic::Ordering::Relaxed) ^ (dim.len() as u64) << 32;
    let mut e = Elevator::new(model::new_id(seed, motor), dim.to_owned(), motor);
    let _ = refresh_geometry(host, level, keys, &mut e);
    e
}

/// El ascensor de un motor, creándolo la primera vez que se usa.
/// Si un viaje fluido quedó a medias (el servidor se detuvo), la cabina vuelve al punto de partida.
fn recover_interrupted(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, dim: &str, motor: [i32; 3]) {
    if !flight::interrupted(&*host, level, motor) {
        return;
    }
    let Some(e) = elevator_at(&*host, level, motor) else { return };
    let live = RUNTIME
        .lock()
        .ok()
        .is_some_and(|r| r.get(&(dim.to_owned(), e.id.clone())).is_some_and(|rt| rt.flight.is_some()));
    if !live {
        flight::recover(host, level, keys, motor);
    }
}

fn load_or_init(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, dim: &str, motor: [i32; 3]) -> Option<Elevator> {
    recover_interrupted(host, level, keys, dim, motor);
    if let Some(e) = elevator_at(&*host, level, motor) {
        return Some(e);
    }
    let e = new_elevator(&*host, level, keys, dim, motor);
    write_elevator(host, level, motor, &e).then_some(e)
}

/// Resuelve el motor al que se refiere un clic o una petición: el propio motor, un panel interior
/// de su cabina o (con `id` y columna) donde esté ahora.
fn resolve_core(host: &dyn Host, level: LevelRef, keys: &crate::Keys, pos: [i32; 3], id: Option<&str>) -> Option<[i32; 3]> {
    match level.block(host, pos)? {
        b if b == keys.core => Some(pos),
        b if b == keys.selector => find_core_near(host, level, keys, pos),
        _ => id.and_then(|id| find_motor(host, level, keys, [pos[0], pos[2]], id)),
    }
}

pub fn request_floor(host: &mut dyn ServerHost, level: LevelRef, keys: &crate::Keys, dim: &str, motor: [i32; 3], floor_y: i32) -> (String, bool) {
    let Some(e) = load_or_init(host, level, keys, dim, motor) else { return ("Motor no disponible".into(), false) };
    let Some(f) = e.floor_at(floor_y).and_then(|i| e.floors.get(i)).cloned() else { return ("Esa planta ya no existe".into(), false) };
    let mut rt = take_rt(dim, &e);
    // Tras un reinicio el guardado puede decir "en marcha": se normaliza el indicador.
    if rt.e.status != e.status && rt.flight.is_none() {
        write_elevator(host, level, rt.e.motor, &rt.e);
        refresh_indicators(host, level, keys, &rt.e);
    }
    let r = rt.machine.request(f.y, rt.e.motor[1]);
    let out = match r {
        Request::Here => {
            sound(host, level, "liftcraft:lift.door_open", center(rt.e.motor), 1.0, 1.0);
            open_doors(host, level, keys, &rt.e, f.y);
            (format!("Ya estás en {}", f.name), true)
        }
        Request::Queued => {
            sound(host, level, "liftcraft:lift.call", center(rt.e.motor), 0.8, 1.0);
            (format!("En camino a {}", f.name), true)
        }
        Request::Duplicate => (format!("{} ya está solicitada", f.name), true),
        Request::Full => ("Demasiadas solicitudes, espera un momento".into(), false),
        Request::Refused => ("Ascensor bloqueado: revisa el hueco".into(), false),
    };
    put_rt(dim, rt);
    out
}

/// Panel de llamada: pide el ascensor a esa planta.
fn press_panel(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, keys: &crate::Keys, dim: &str, panel: [i32; 3]) {
    let Some((id, col)) = read_link(&*host, level, panel) else {
        say(host, player, "Panel sin vincular: usa el vinculador de ascensores", false);
        return;
    };
    let Some(motor) = find_motor(&*host, level, keys, col, &id) else {
        say(host, player, "No se encuentra el motor de este ascensor", false);
        return;
    };
    let Some(e) = elevator_at(&*host, level, motor) else { return };
    let Some(floor) = e.floor_of_panel(panel).and_then(|i| e.floors.get(i)) else {
        say(host, player, "Este panel ya no está vinculado", false);
        return;
    };
    let (msg, ok) = request_floor(host, level, keys, dim, motor, floor.y);
    say(host, player, &msg, ok);
}

fn link_name(host: &dyn Host, stack: Option<&mod_api::ItemStack>) -> Option<String> {
    stack.and_then(|s| s.display_name_plain(host)).and_then(|n| model::clean_name(&n))
}

fn linker_core(host: &mut dyn ServerHost, player: PlayerRef, uuid: u128, level: LevelRef, keys: &crate::Keys, dim: &str, pos: [i32; 3], sneaking: bool, named: Option<String>) {
    let Some(mut e) = load_or_init(host, level, keys, dim, pos) else { return };
    if sneaking {
        if let Ok(mut p) = PENDING.lock() {
            p.remove(&uuid);
        }
        let names: Vec<String> = e.floors.iter().map(|f| f.name.clone()).collect();
        let list = if names.is_empty() { "ninguna".to_owned() } else { names.join(", ") };
        say(host, player, &format!("{}: {} plantas ({})", e.name, e.floors.len(), list), true);
        return;
    }
    if let Some(n) = named {
        e.name = n;
        write_elevator(host, level, pos, &e);
    }
    if let Ok(mut p) = PENDING.lock() {
        p.insert(uuid, (dim.to_owned(), [pos[0], pos[2]], e.id.clone()));
    }
    sound(host, level, "liftcraft:lift.link", center(pos), 0.8, 1.0);
    say(host, player, &format!("Motor «{}» seleccionado ({} plantas). Pulsa un panel de llamada", e.name, e.floors.len()), true);
}

fn linker_panel(host: &mut dyn ServerHost, player: PlayerRef, uuid: u128, level: LevelRef, keys: &crate::Keys, dim: &str, panel: [i32; 3], sneaking: bool, named: Option<String>) {
    // Desvincular.
    if sneaking {
        let Some((id, col)) = read_link(&*host, level, panel) else {
            say(host, player, "Este panel no está vinculado", false);
            return;
        };
        if let Some(motor) = find_motor(&*host, level, keys, col, &id)
            && let Some(mut e) = elevator_at(&*host, level, motor) {
                e.remove_panel(panel);
                write_elevator(host, level, motor, &e);
                if let Some(mut rt) = RUNTIME.lock().ok().and_then(|mut r| r.remove(&(dim.to_owned(), id.clone()))) {
                    rt.e = e;
                    put_rt(dim, rt);
                }
            }
        write_link(host, level, panel, None);
        set_property(host, level, panel, keys.call_panel, "status", "away");
        sound(host, level, "liftcraft:lift.unlink", center(panel), 0.8, 1.0);
        say(host, player, "Panel desvinculado", true);
        return;
    }
    let pending = PENDING.lock().ok().and_then(|p| p.get(&uuid).cloned());
    let Some((pdim, col, id)) = pending else {
        say(host, player, "Primero pulsa el motor con el vinculador", false);
        return;
    };
    if pdim != dim {
        say(host, player, "El motor está en otra dimensión: un ascensor solo funciona en una", false);
        return;
    }
    let Some(motor) = find_motor(&*host, level, keys, col, &id) else {
        say(host, player, "No se encuentra el motor seleccionado", false);
        return;
    };
    let Some(mut e) = elevator_at(&*host, level, motor) else { return };
    // Panel ya vinculado a otro ascensor.
    if let Some((other, _)) = read_link(&*host, level, panel)
        && other != id {
            say(host, player, "Este panel ya pertenece a otro ascensor: desvincúlalo antes (agachado)", false);
            return;
        }
    let _ = refresh_geometry(&*host, level, keys, &mut e);
    let dist = geometry::panel_distance(panel, e.size, e.min_xz);
    if dist > model::MAX_PANEL_DISTANCE {
        say(host, player, &format!("El panel está demasiado lejos del hueco ({dist} > {} bloques)", model::MAX_PANEL_DISTANCE), false);
        return;
    }
    prune_floors(&*host, level, keys, &mut e);
    // Ya vinculado a este ascensor: solo se renombra (si el vinculador trae nombre).
    if let Some(i) = e.floor_of_panel(panel) {
        match named {
            Some(n) => {
                e.rename_floor(i, &n);
                write_elevator(host, level, motor, &e);
                say(host, player, &format!("Planta renombrada: {n}"), true);
            }
            None => say(host, player, "Este panel ya está vinculado a este ascensor", true),
        }
        return;
    }
    let floor_y = panel[1] - 1;
    let name = named.unwrap_or_else(|| e.default_floor_name(floor_y));
    match e.add_floor(Floor { name: name.clone(), y: floor_y, panel }) {
        Ok(_) => {}
        Err(FloorError::TooMany) => {
            say(host, player, &format!("Un ascensor admite como máximo {} plantas", model::MAX_FLOORS), false);
            return;
        }
        Err(FloorError::DuplicateLevel) => {
            say(host, player, "Ya hay una planta registrada a esa altura", false);
            return;
        }
        Err(FloorError::OutOfRange) => {
            say(host, player, &format!("El recorrido no puede superar {} bloques", model::MAX_TRAVEL), false);
            return;
        }
        Err(FloorError::DuplicatePanel) => return,
    }
    write_elevator(host, level, motor, &e);
    write_link(host, level, panel, Some((&id, col)));
    if let Some(mut rt) = RUNTIME.lock().ok().and_then(|mut r| r.remove(&(dim.to_owned(), id.clone()))) {
        rt.e = e.clone();
        put_rt(dim, rt);
    }
    refresh_indicators(host, level, keys, &e);
    sound(host, level, "liftcraft:lift.link", center(panel), 0.8, 1.0);
    say(host, player, &format!("Vinculado: «{name}» ({} de {} plantas)", e.floors.len(), model::MAX_FLOORS), true);
}

// ---------------------------------------------------------------------------------------------
// Clic derecho.

pub fn on_right_click(host: HostSide, event: &mut mod_api::RightClickBlockEvent<'_>) -> Flow {
    let Some(keys) = KEYS.get().copied() else { return Flow::Continue };
    let click = event.click;
    if click.hand != Hand::Main {
        return Flow::Continue;
    }
    match host {
        HostSide::Client(h) => {
            let level = h.level(h.dimension());
            let Some(block) = level.and_then(|l| l.block(&*h, click.pos)) else { return Flow::Continue };
            if ![keys.core, keys.call_panel, keys.selector].contains(&block) {
                return Flow::Continue;
            }
            // Agachado con un bloque en la mano se coloca el bloque; si no, la acción es nuestra.
            let crouching = h.entity(click.player_entity_id as u32).and_then(|e| e.is_crouching(&*h)).unwrap_or(false);
            let holds_block = click.stack.is_some_and(|s| s.count() > 0 && s.item() != keys.linker);
            if crouching && holds_block {
                return Flow::Continue;
            }
            *event.cancellation_result = InteractionResult::Success;
            Flow::Cancel
        }
        HostSide::Server(h) => {
            let Some(player) = h.player(click.player) else { return Flow::Continue };
            let Some(level) = player.level(&*h) else { return Flow::Continue };
            let Some(block) = level.block(&*h, click.pos) else { return Flow::Continue };
            if ![keys.core, keys.call_panel, keys.selector].contains(&block) {
                return Flow::Continue;
            }
            let sneaking = h.entity(click.player_entity_id as u32).and_then(|e| e.is_crouching(&*h)).unwrap_or(false);
            let holds_linker = click.stack.is_some_and(|s| s.item() == keys.linker);
            let holds_block = click.stack.is_some_and(|s| s.count() > 0 && !holds_linker);
            if sneaking && holds_block {
                return Flow::Continue;
            }
            let dim = player.dimension(&*h).map(|d| d.to_string()).unwrap_or_default();
            *event.cancellation_result = InteractionResult::Success;
            if holds_linker {
                let named = link_name(&*h, click.stack);
                if block == keys.core {
                    linker_core(h, player, click.player, level, &keys, &dim, click.pos, sneaking, named);
                } else if block == keys.call_panel {
                    linker_panel(h, player, click.player, level, &keys, &dim, click.pos, sneaking, named);
                } else {
                    say(h, player, "El vinculador solo sirve con el motor y los paneles de llamada", false);
                }
                return Flow::Cancel;
            }
            if block == keys.call_panel {
                press_panel(h, player, level, &keys, &dim, click.pos);
            } else if let Some(v) = view_for(h, player, level, &keys, &dim, click.pos, None, String::new(), true) {
                crate::send_view(h, player, &v);
            } else {
                say(h, player, "No se encuentra el motor de este ascensor", false);
            }
            Flow::Cancel
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Interfaz: peticiones del cliente.

/// Construye la vista del ascensor de `pos` (motor o panel interior, o un id y columna).
pub fn view_for(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    level: LevelRef,
    keys: &crate::Keys,
    dim: &str,
    pos: [i32; 3],
    id: Option<&str>,
    message: String,
    open: bool,
) -> Option<View> {
    let motor = resolve_core(&*host, level, keys, pos, id)?;
    let mut e = load_or_init(host, level, keys, dim, motor)?;
    // Cerca del motor.
    let me = EntityRef::from(player).position(&*host)?;
    let c = reach_center(dim, Some(&e.id), motor);
    let d2: f64 = (0..3).map(|i| (me[i] - c[i]).powi(2)).sum();
    if d2 > REACH * REACH {
        return None;
    }
    if prune_floors(&*host, level, keys, &mut e) {
        write_elevator(host, level, motor, &e);
    }
    let rt = take_rt(dim, &e);
    let status = if rt.machine.is_blocked() { Status::Blocked } else { rt.e.status };
    let current_floor = rt.e.current_floor();
    let moving_to = rt.machine.target();
    let floors = e
        .floors
        .iter()
        .enumerate()
        .map(|(i, f)| ViewFloor {
            name: f.name.clone(),
            y: mod_api::VarInt(f.y),
            here: Some(i) == current_floor && !rt.machine.is_moving(),
            target: moving_to == Some(f.y) || rt.machine.queue.contains(f.y),
        })
        .collect();
    let queued = rt.machine.queue.len() as i32;
    let out = View {
        open,
        valid: true,
        name: e.name.clone(),
        id: e.id.clone(),
        x: mod_api::VarInt(motor[0]),
        y: mod_api::VarInt(motor[1]),
        z: mod_api::VarInt(motor[2]),
        status: status.code().to_owned(),
        current_y: mod_api::VarInt(rt.e.motor[1]),
        floors,
        queued: mod_api::VarInt(queued),
        message,
        ok: true,
    };
    put_rt(dim, rt);
    Some(out)
}

/// Petición de la interfaz: `action` 0 sincroniza, `GO_BASE + i` envía a la planta `i`.
pub fn serve(host: &mut dyn ServerHost, player: PlayerRef, req: &crate::Request) -> Option<View> {
    let keys = KEYS.get().copied()?;
    let level = player.level(&*host)?;
    let dim = player.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    let pos = [req.x.0, req.y.0, req.z.0];
    let id = (!req.id.is_empty()).then_some(req.id.as_str());
    let mut message = String::new();
    let mut ok = true;
    if req.action.0 == crate::ACTION_GO {
        let motor = resolve_core(&*host, level, &keys, pos, id)?;
        let me = EntityRef::from(player).position(&*host)?;
        let c = reach_center(&dim, id, motor);
        let d2: f64 = (0..3).map(|i| (me[i] - c[i]).powi(2)).sum();
        if d2 > REACH * REACH {
            return None;
        }
        let (m, o) = request_floor(host, level, &keys, &dim, motor, req.floor.0);
        message = m;
        ok = o;
    }
    if req.action.0 == crate::ACTION_RENAME_FLOOR || req.action.0 == crate::ACTION_RENAME_LIFT {
        let motor = resolve_core(&*host, level, &keys, pos, id)?;
        let me = EntityRef::from(player).position(&*host)?;
        let c = reach_center(&dim, id, motor);
        if (0..3).map(|i| (me[i] - c[i]).powi(2)).sum::<f64>() > REACH * REACH {
            return None;
        }
        let mut e = load_or_init(host, level, &keys, &dim, motor)?;
        let renamed = if req.action.0 == crate::ACTION_RENAME_LIFT {
            model::clean_name(&req.text).map(|n| e.name = n).is_some()
        } else {
            e.floor_at(req.floor.0).is_some_and(|i| e.rename_floor(i, &req.text))
        };
        if renamed {
            write_elevator(host, level, motor, &e);
            message = "Nombre guardado".into();
        } else {
            message = "Nombre no válido".into();
            ok = false;
        }
    }
    let mut v = view_for(host, player, level, &keys, &dim, pos, id, message, false)?;
    v.ok = ok;
    Some(v)
}

