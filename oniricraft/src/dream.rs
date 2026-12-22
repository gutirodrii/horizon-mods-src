//! El sueño en el servidor: dormirse, el nivel del sueño, sus anomalías vivas, la lucidez y el despertar.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use mod_api::{
    ActiveEffect, BlockState, BlockUpdateFlags, ChunkAccess, ChunkGenerator, ClientEntitySpec, EntityDataItem, EntityRef,
    EquipmentSlot, Identifier, ItemStack, LevelRef, LivingRef, MobRef, PlayerAbilities, PlayerRef, RuntimeGenerator, RuntimeLevel,
    ServerHost, SoundSource, SpawnReason, Tag, Text,
};

use crate::anomaly::{self, Detection, Essence, Spec, Species};
use crate::history::{self, History};
use crate::journal::{self, Ending, Entry};
use crate::level as dreamer;
use crate::lucidity;
use crate::peso::{self, Peso};
use crate::plan::{self, DreamPlan, Snapshot};
use crate::rng::{self, Rng};
use crate::state::{Active, PlayerState};
use crate::{config, MOD_ID};

/// Prefijo de los niveles de sueño (`oniricraft:sueno/<jugador>_<n>`).
pub const LEVEL_PREFIX: &str = "oniricraft:sueno/";
/// Tipo de dimensión y generador del sueño.
pub const DIMENSION: &str = "oniricraft:sueno";
pub const GENERATOR: &str = "oniricraft:sueno";
pub const MASK_ITEM: &str = "oniricraft:mascara_morfeo";
/// El Diario de Sueños: el ítem que abre el Códice.
pub const DIARY_ITEM: &str = "oniricraft:diario_suenos";
/// Marca de los diarios antiguos (libros escritos vanilla), que se cambian por el ítem nuevo.
const DIARY_MARK: &str = "oniricraft_diario";
pub const INCENSE_BLOCK: &str = "oniricraft:incienso_onirico";
const STATE_KEY: &str = "oniricraft";
const STASH_KEY: &str = "oniricraft_stash";
const HISTORY_KEY: &str = "oniricraft_history";
const ENTITY_TAG: &str = "oniricraft:sueno";
/// Hora (ticks del día) que ve quien sueña: plena noche.
const DREAM_NIGHT: i64 = 18_000;
/// Retraso de la Sombra duplicada, en ticks.
const SHADOW_DELAY: usize = 40;
/// Cada cuántos ticks da un tercio de vuelta un objeto flotante.
const SPIN_TICKS: u32 = 40;
/// Tamaño de un objeto flotante.
const FLOAT_SCALE: f32 = 3.0;

pub fn is_dream_level(id: &str) -> bool {
    id.starts_with(LEVEL_PREFIX)
}

// ───────────────────────────── generador ─────────────────────────────

/// Bloques del sueño ya resueltos, por id de nivel, para el generador.
pub struct GenData {
    origin: [i32; 3],
    size: [i32; 3],
    states: Vec<Option<BlockState>>,
    cells: Vec<u16>,
}

static GEN: Mutex<Option<HashMap<String, Arc<GenData>>>> = Mutex::new(None);

fn gen_insert(level: &str, data: GenData) {
    GEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(level.to_owned(), Arc::new(data));
}

fn gen_remove(level: &str) {
    if let Some(m) = GEN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(level);
    }
}

fn gen_get(level: &str) -> Option<Arc<GenData>> {
    GEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(level).cloned())
}

/// Genera el sueño copiando el plan; fuera de él, vacío.
pub struct DreamGenerator;

impl ChunkGenerator for DreamGenerator {
    fn build_terrain(&self, chunk: &mut dyn ChunkAccess) {
        let Some(d) = gen_get(chunk.level()) else { return };
        let (cx, cz) = (chunk.pos().x * 16, chunk.pos().z * 16);
        for x in cx..cx + 16 {
            let lx = x - d.origin[0];
            if lx < 0 || lx >= d.size[0] {
                continue;
            }
            for z in cz..cz + 16 {
                let lz = z - d.origin[2];
                if lz < 0 || lz >= d.size[2] {
                    continue;
                }
                for ly in 0..d.size[1] {
                    let id = d.cells[(((ly * d.size[2]) + lz) * d.size[0] + lx) as usize];
                    if id == 0 {
                        continue;
                    }
                    if let Some(Some(state)) = d.states.get(id as usize) {
                        chunk.set_block([x, d.origin[1] + ly, z], *state);
                    }
                }
            }
        }
    }
}

// ───────────────────────────── estado en memoria ─────────────────────────────

/// Una anomalía viva dentro de un sueño.
struct Live {
    species: &'static Species,
    pos: [f64; 3],
    half: [f64; 3],
    entity: Option<EntityRef>,
    detected: bool,
    /// Ticks mirándola, o dentro de su zona.
    stare: u32,
    glowing: bool,
    next_sound: u32,
    /// Giro del objeto flotante, en grados.
    spin: f32,
    /// Ticks hasta volver a poner su entidad si desapareció.
    respawn: u32,
}

impl Live {
    fn new(species: &'static Species, pos: [f64; 3], half: [f64; 3]) -> Live {
        Live { species, pos, half, entity: None, detected: false, stare: 0, glowing: false, next_sound: 40, spin: 0.0, respawn: 0 }
    }

    fn is_creature(&self) -> bool {
        self.species.spec.mob().is_some()
    }
}

enum Phase {
    /// Esperando a que el nivel se abra.
    Opening { tries: u32 },
    Active,
}

/// Un sueño en curso.
struct Dream {
    level_id: String,
    phase: Phase,
    bed_dim: String,
    bed: [i32; 3],
    ret: [f64; 3],
    age: u32,
    duration: u32,
    day: i64,
    radius: i32,
    fragments: u32,
    essences: [u32; 3],
    anomalies: Vec<Live>,
    plan: DreamPlan,
    mask: bool,
    abilities: Option<PlayerAbilities>,
    trail: VecDeque<[f64; 3]>,
    shadow: Option<i32>,
    shadow_pos: [f64; 3],
    client_ids: Vec<i32>,
    ghosts: Vec<(EntityRef, u32)>,
    walked: HashSet<[i32; 3]>,
    walk_states: Vec<BlockState>,
    spawned: bool,
    /// Mobs del historial, Visitantes y Sombra ya puestos.
    extras: bool,
    flight: bool,
    toast: String,
    toast_seq: i32,
    toast_new: bool,
    toast_rarity: u8,
    /// Nivel de soñador con el que se entró.
    dreamer: u32,
    /// Bloques hasta la anomalía sin detectar más cercana (-1: no queda ninguna).
    near: i32,
    rng: Rng,
}

static DREAMS: Mutex<Option<HashMap<u128, Dream>>> = Mutex::new(None);

fn with_dreams<R>(f: impl FnOnce(&mut HashMap<u128, Dream>) -> R) -> R {
    f(DREAMS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

fn take_dream(uuid: u128) -> Option<Dream> {
    with_dreams(|d| d.remove(&uuid))
}

fn put_dream(uuid: u128, dream: Dream) {
    with_dreams(|d| d.insert(uuid, dream));
}

pub fn dreaming(uuid: u128) -> bool {
    with_dreams(|d| d.contains_key(&uuid))
}

/// Niveles de sueño vacíos pendientes de borrar.
static CLOSING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Historiales en memoria (se guardan en los datos del jugador de vez en cuando).
static HISTORIES: Mutex<Option<HashMap<u128, History>>> = Mutex::new(None);

fn with_history<R>(uuid: u128, f: impl FnOnce(&mut History) -> R) -> Option<R> {
    let mut g = HISTORIES.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(HashMap::new).get_mut(&uuid).map(f)
}

/// Estados guardados en memoria, para las comprobaciones de cada tick.
static STATES: Mutex<Option<HashMap<u128, PlayerState>>> = Mutex::new(None);

/// Ids de entidad de los jugadores (para los hooks que solo dan el id).
static PLAYER_IDS: Mutex<Option<HashMap<u32, u128>>> = Mutex::new(None);

/// Efectos del Peso fuera del sueño: sombra visible y próximos sustos.
#[derive(Default)]
struct PesoFx {
    shadow: Option<(i32, [f64; 3], u32)>,
    next_shadow: u32,
    next_echo: u32,
}

static PESO_FX: Mutex<Option<HashMap<u128, PesoFx>>> = Mutex::new(None);

/// Camas en las que se ha tumbado cada jugador (para saber dónde soñar).
static BEDS: Mutex<Option<HashMap<u128, [i32; 3]>>> = Mutex::new(None);

static TICK: Mutex<u64> = Mutex::new(0);

/// Último intento de empezar un sueño de cada jugador (en ticks de [`TICK`]).
static LAST_TRY: Mutex<Option<HashMap<u128, u64>>> = Mutex::new(None);

// ───────────────────────────── datos del jugador ─────────────────────────────

fn read_string(host: &dyn mod_api::Host, player: PlayerRef, key: &str) -> Option<String> {
    let data = player.persistent_data(host)?;
    match data.get(&key.into()) {
        Some(Tag::String(text)) => Some(text.to_string_lossy().to_string()),
        _ => None,
    }
}

fn write_tag(host: &mut dyn ServerHost, player: PlayerRef, key: &str, tag: Option<Tag>) {
    let mut data = player.persistent_data(host).unwrap_or_default();
    match tag {
        Some(t) => {
            data.insert(key.into(), t);
        }
        None => {
            data.remove(&key.into());
        }
    }
    let _ = player.set_persistent_data(host, data);
}

pub fn load_state(host: &dyn mod_api::Host, player: PlayerRef) -> PlayerState {
    let uuid = player.uuid();
    if let Some(s) = STATES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&uuid).cloned()) {
        return s;
    }
    let s = read_string(host, player, STATE_KEY).map(|t| PlayerState::decode(&t)).unwrap_or_default();
    STATES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(uuid, s.clone());
    s
}

pub fn save_state(host: &mut dyn ServerHost, player: PlayerRef, s: &PlayerState) {
    STATES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(player.uuid(), s.clone());
    write_tag(host, player, STATE_KEY, Some(Tag::String(s.encode().as_str().into())));
}

fn load_history(host: &dyn mod_api::Host, player: PlayerRef) {
    let h = read_string(host, player, HISTORY_KEY).map(|t| History::decode(&t)).unwrap_or_default();
    HISTORIES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).entry(player.uuid()).or_insert(h);
}

fn save_history(host: &mut dyn ServerHost, player: PlayerRef) {
    let Some(text) = with_history(player.uuid(), |h| h.encode()) else { return };
    write_tag(host, player, HISTORY_KEY, Some(Tag::String(text.as_str().into())));
}

/// Jornada de juego y tiempo de juego del nivel del jugador.
fn clock(host: &dyn mod_api::Host, player: PlayerRef) -> (i64, i64) {
    let level = player.level(host);
    let game = level.and_then(|l| l.game_time(host)).unwrap_or(0);
    let day = level.and_then(|l| l.day_time(host)).unwrap_or(game) / history::DAY_TICKS;
    (day, game)
}

fn player_dim(host: &dyn mod_api::Host, player: PlayerRef) -> Option<String> {
    player.dimension(host).map(|d| d.to_string())
}

pub fn in_dream(host: &dyn mod_api::Host, player: PlayerRef) -> bool {
    player_dim(host, player).is_some_and(|d| is_dream_level(&d))
}

fn item_id(host: &dyn mod_api::Host, stack: &ItemStack) -> String {
    stack.item().id(host)
}

/// Una pila de `id` con `count` y, si se dan, componentes.
pub fn make_stack(host: &dyn mod_api::Host, id: &str, count: i32, components: Option<Tag>) -> Option<ItemStack> {
    let mut entries = vec![("id", Tag::String(id.into())), ("count", Tag::Int(count))];
    if let Some(c) = components {
        entries.push(("components", c));
    }
    let Tag::Compound(c) = Tag::compound(entries) else { return None };
    ItemStack::from_nbt(host, &c)
}

fn tell(host: &mut dyn ServerHost, player: PlayerRef, text: &str, color: &str) {
    let mut t = Text::literal(text);
    t.style.color = Some(color.into());
    let _ = player.tell(host, t);
}

fn action_bar(host: &mut dyn ServerHost, player: PlayerRef, text: &str, color: &str) {
    let mut t = Text::literal(text);
    t.style.color = Some(color.into());
    let _ = player.action_bar(host, t);
}

// ───────────────────────────── HUD ─────────────────────────────

/// Lo que el cliente necesita para dibujar el sueño: la luna, el contador, el tiempo y los avisos.
#[derive(mod_api::PayloadCodec, Clone, Debug, Default)]
pub struct Hud {
    pub opening: bool,
    pub in_dream: bool,
    pub fragments: mod_api::VarInt,
    pub ticks_left: mod_api::VarInt,
    pub total: mod_api::VarInt,
    pub reflejo: mod_api::VarInt,
    pub eco: mod_api::VarInt,
    pub otro: mod_api::VarInt,
    pub peso: mod_api::VarInt,
    pub peso_ticks: mod_api::VarInt,
    /// Última anomalía detectada: nombre, secuencia, si es nueva en el Registro y su rareza.
    pub toast: String,
    pub toast_seq: mod_api::VarInt,
    pub toast_new: bool,
    pub toast_rarity: mod_api::VarInt,
    /// Anomalías encontradas y las que tiene el sueño.
    pub found: mod_api::VarInt,
    pub goal: mod_api::VarInt,
    /// Bloques hasta la anomalía sin detectar más cercana (-1: ninguna).
    pub near: mod_api::VarInt,
    /// Segundos que suma cada anomalía.
    pub bonus: mod_api::VarInt,
    /// Nivel de soñador.
    pub level: mod_api::VarInt,
    /// Resumen de la última noche y su secuencia (para enseñarlo una vez).
    pub summary: Vec<String>,
    pub summary_seq: mod_api::VarInt,
}

/// El estado del jugador para el Códice, en líneas de texto.
#[derive(mod_api::PayloadCodec, Clone, Debug, Default)]
pub struct Codex {
    pub lines: Vec<String>,
}

pub const CH_CODEX: &str = "oniricraft:codex";
pub static CODEX_TOKEN: std::sync::OnceLock<mod_api::ToClient<Codex>> = std::sync::OnceLock::new();

/// Manda al cliente el Registro, el nivel y el diario.
pub fn send_codex(host: &mut dyn ServerHost, player: PlayerRef) {
    let lines = load_state(host, player).lines(false);
    if let Some(token) = CODEX_TOKEN.get() {
        let _ = token.send(host, player, &Codex { lines });
    }
}

/// Resumen de la última noche de cada jugador: secuencia y líneas.
static LAST_NIGHT: Mutex<Option<HashMap<u128, (i32, Vec<String>)>>> = Mutex::new(None);
static SUMMARY_SEQ: Mutex<i32> = Mutex::new(0);

pub const CH_HUD: &str = "oniricraft:hud";
pub static HUD_TOKEN: std::sync::OnceLock<mod_api::ToClient<Hud>> = std::sync::OnceLock::new();
/// Partículas que usa el servidor.
pub static PARTICLES: std::sync::OnceLock<Particles> = std::sync::OnceLock::new();

pub struct Particles {
    pub end_rod: mod_api::ParticleKey,
    pub smoke: mod_api::ParticleKey,
    pub ash: mod_api::ParticleKey,
    pub witch: mod_api::ParticleKey,
}

fn send_hud(host: &mut dyn ServerHost, player: PlayerRef, hud: &Hud) {
    if let Some(token) = HUD_TOKEN.get() {
        let _ = token.send(host, player, hud);
    }
}

fn hud_for(host: &dyn mod_api::Host, player: PlayerRef, dream: Option<&Dream>) -> Hud {
    let (_, now) = clock(host, player);
    let s = load_state(host, player);
    let active = peso::active(s.peso, s.peso_until, now);
    let (summary_seq, summary) =
        LAST_NIGHT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&player.uuid()).cloned()).unwrap_or_default();
    let mut hud = Hud {
        peso: mod_api::VarInt(i32::from(active.index())),
        peso_ticks: mod_api::VarInt((s.peso_until - now).clamp(0, i64::from(i32::MAX)) as i32),
        level: mod_api::VarInt(s.level() as i32),
        bonus: mod_api::VarInt((config::bonus_ticks() / 20) as i32),
        near: mod_api::VarInt(-1),
        summary,
        summary_seq: mod_api::VarInt(summary_seq),
        ..Default::default()
    };
    if let Some(d) = dream {
        hud.opening = matches!(d.phase, Phase::Opening { .. });
        hud.in_dream = matches!(d.phase, Phase::Active);
        hud.fragments = mod_api::VarInt(d.fragments as i32);
        hud.ticks_left = mod_api::VarInt(d.duration.saturating_sub(d.age) as i32);
        hud.total = mod_api::VarInt(d.duration as i32);
        hud.reflejo = mod_api::VarInt(d.essences[0] as i32);
        hud.eco = mod_api::VarInt(d.essences[1] as i32);
        hud.otro = mod_api::VarInt(d.essences[2] as i32);
        hud.toast = d.toast.clone();
        hud.toast_seq = mod_api::VarInt(d.toast_seq);
        hud.toast_new = d.toast_new;
        hud.toast_rarity = mod_api::VarInt(i32::from(d.toast_rarity));
        hud.found = mod_api::VarInt(d.anomalies.iter().filter(|a| a.detected).count() as i32);
        hud.goal = mod_api::VarInt(d.anomalies.len() as i32);
        hud.near = mod_api::VarInt(d.near);
        hud.level = mod_api::VarInt(d.dreamer as i32);
    }
    hud
}

// ───────────────────────────── dormirse ─────────────────────────────

/// El jugador se tumba en una cama: Incienso, Insomnio y dónde está la cama.
pub fn on_bed_enter(host: &mut dyn ServerHost, uuid: u128, pos: [i32; 3]) -> bool {
    let Some(player) = host.player(uuid) else { return true };
    if in_dream(host, player) {
        action_bar(host, player, "Ya estás soñando.", "light_purple");
        return false;
    }
    let (_, now) = clock(host, player);
    let mut s = load_state(host, player);
    let active = peso::active(s.peso, s.peso_until, now);
    if active != Peso::Ninguno && burn_incense(host, player, pos) {
        s.peso = Peso::Ninguno;
        s.peso_until = 0;
        save_state(host, player, &s);
        tell(host, player, "El Incienso Onírico se consume junto a tu cama: el Peso Onírico se disipa.", "light_purple");
        clear_peso_fx(host, player);
    } else if active.insomnia() {
        action_bar(host, player, "Insomnio: el sueño no te quiere de vuelta todavía.", "dark_purple");
        return false;
    }
    BEDS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(uuid, pos);
    true
}

/// Quema un Incienso Onírico a 3 bloques de la cama, si hay alguno.
fn burn_incense(host: &mut dyn ServerHost, player: PlayerRef, bed: [i32; 3]) -> bool {
    let (Some(level), Some(key)) = (player.level(host), host.block_key(INCENSE_BLOCK)) else { return false };
    let Some(air) = host.block_state_id("minecraft:air") else { return false };
    for dx in -3..=3 {
        for dy in -2..=2 {
            for dz in -3..=3 {
                let p = [bed[0] + dx, bed[1] + dy, bed[2] + dz];
                if level.block(host, p) == Some(key) {
                    let _ = level.set_block(host, p, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
                    let at = [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.6, f64::from(p[2]) + 0.5];
                    if let Some(pk) = PARTICLES.get() {
                        let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(pk.smoke), None, at, [0.15, 0.4, 0.15], 0.01, 20);
                    }
                    let _ = level.play_sound(host, "minecraft:block.candle.extinguish", at, SoundSource::Blocks, 1.0, 0.7);
                    return true;
                }
            }
        }
    }
    false
}

/// El jugador ha dormido lo bastante: empieza el sueño.
pub fn on_deep_sleep(host: &mut dyn ServerHost, uuid: u128) {
    let Some(player) = host.player(uuid) else { return };
    if dreaming(uuid) || in_dream(host, player) || player.is_spectator(host) == Some(true) {
        return;
    }
    let bed = BEDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&uuid).copied())
        .or_else(|| LivingRef::new(EntityRef::from(player)).sleeping_pos(host));
    let Some(bed) = bed else { return };
    // Un intento por jugador cada 5 s como mucho (el aviso puede repetirse mientras duerme).
    let now = *TICK.lock().unwrap_or_else(|e| e.into_inner());
    {
        let mut tries = LAST_TRY.lock().unwrap_or_else(|e| e.into_inner());
        let map = tries.get_or_insert_with(HashMap::new);
        if map.get(&uuid).is_some_and(|t| now < t + 100) {
            return;
        }
        map.insert(uuid, now);
    }
    if let Err(e) = begin(host, player, bed) {
        tell(host, player, &format!("No consigues soñar: {e}"), "gray");
    }
}

/// Copia la zona de la cama, construye el plan y abre el nivel del sueño.
pub fn begin(host: &mut dyn ServerHost, player: PlayerRef, bed: [i32; 3]) -> Result<(), String> {
    let uuid = player.uuid();
    let level = player.level(host).ok_or("sin nivel")?;
    let dim = player_dim(host, player).ok_or("sin dimensión")?;
    if is_dream_level(&dim) {
        return Err("ya estás soñando".into());
    }
    let (min_y, height) = level.height(host).unwrap_or((-64, 384));
    let mut snap = Snapshot::around_bed(bed, min_y, min_y + height - 1);
    let (bcx, bcz) = (bed[0].div_euclid(16), bed[2].div_euclid(16));
    for cx in bcx - plan::CHUNK_RADIUS..=bcx + plan::CHUNK_RADIUS {
        for cz in bcz - plan::CHUNK_RADIUS..=bcz + plan::CHUNK_RADIUS {
            let Some(sections) = level.chunk_ref(host, [cx, cz]).and_then(|c| c.sections(host)) else { continue };
            for sec in sections {
                if sec.y * 16 + 15 < snap.origin[1] || sec.y * 16 > snap.top_y() {
                    continue;
                }
                snap.write_section([cx, cz], sec.y, &sec.block_palette, &sec.blocks);
            }
        }
    }

    load_history(host, player);
    let (day, now) = clock(host, player);
    let keep = config::days_kept();
    let (summary, hist_text) = with_history(uuid, |h| {
        h.prune(day, keep);
        let s = h.summary(day, keep, now);
        let text = h.encode();
        h.mark_slept(now);
        (s, text)
    })
    .unwrap_or_default();
    save_history(host, player);

    // Semilla = historial + fecha + el instante: cada noche sale un sueño distinto.
    let run = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let seed = rng::mix(rng::mix(rng::hash_str(&hist_text), day as u64 ^ rng::hash_str(&format!("{uuid:x}"))), run);
    let radius = config::radius();
    let dreamer_level = load_state(host, player).level();
    let count = dreamer::anomaly_count(dreamer_level, summary.awake_hours);
    let dream_plan = plan::build(&mut snap, bed, &summary, seed, plan::Params { radius, level: dreamer_level, count });
    let states = snap.palette.iter().map(|n| host.block_state_id(n)).collect();
    let level_id = format!("{LEVEL_PREFIX}{uuid:032x}_{run:x}");
    gen_insert(&level_id, GenData { origin: snap.origin, size: snap.size, states, cells: snap.cells });

    let runtime = RuntimeLevel::new(DIMENSION, RuntimeGenerator::Mod(GENERATOR.into()), seed as i64);
    match host.runtime_levels().open(&level_id, runtime) {
        Ok(_) | Err(mod_api::RuntimeLevelError::AlreadyOpen) => {}
        Err(e) => {
            gen_remove(&level_id);
            return Err(format!("{e:?}"));
        }
    }
    let ret = [f64::from(bed[0]) + 0.5, f64::from(bed[1]) + 0.6, f64::from(bed[2]) + 0.5];
    let mut s = load_state(host, player);
    s.active = Some(Active { level: level_id.clone(), dim: dim.clone(), pos: ret });
    save_state(host, player, &s);

    let walk_states = dream_plan.walk_palette.iter().filter_map(|n| host.block_state_id(n)).collect();
    let anomalies =
        dream_plan.anomalies.iter().filter_map(|a| anomaly::species(a.id).map(|s| Live::new(s, a.pos, a.half))).collect();
    let dream = Dream {
        level_id,
        phase: Phase::Opening { tries: 200 },
        bed_dim: dim,
        bed,
        ret,
        age: 0,
        duration: config::dream_ticks(),
        day,
        radius,
        fragments: 0,
        essences: [0; 3],
        anomalies,
        plan: dream_plan,
        mask: false,
        abilities: None,
        trail: VecDeque::new(),
        shadow: None,
        shadow_pos: ret,
        client_ids: Vec::new(),
        ghosts: Vec::new(),
        walked: HashSet::new(),
        walk_states,
        spawned: false,
        extras: false,
        flight: false,
        toast: String::new(),
        toast_seq: 0,
        toast_new: false,
        toast_rarity: 0,
        dreamer: dreamer_level,
        near: -1,
        rng: Rng::new(seed ^ 0xD8EA),
    };
    let hud = hud_for(host, player, Some(&dream));
    put_dream(uuid, dream);
    send_hud(host, player, &hud);
    Ok(())
}

// ───────────────────────────── inventario ─────────────────────────────

/// Guarda el inventario del jugador en sus datos y lo vacía: en el sueño no hay inventario normal.
fn stash_inventory(host: &mut dyn ServerHost, player: PlayerRef) {
    let slots = player.inventory_slots(host).unwrap_or_default();
    // Si quedó algo guardado de un sueño que no terminó bien, se conserva y lo nuevo va detrás
    // (con huecos que no existen: al devolverlo irá a donde quepa).
    let mut list = match player.persistent_data(host).and_then(|d| d.get(&STASH_KEY.into()).cloned()) {
        Some(Tag::List(old)) => old,
        _ => Vec::new(),
    };
    let offset = if list.is_empty() { 0 } else { 10_000 };
    for (slot, stack) in &slots {
        if let Some(nbt) = stack.to_saved_nbt(host) {
            list.push(Tag::compound([("slot", Tag::Int(*slot as i32 + offset)), ("item", Tag::Compound(nbt))]));
        }
    }
    write_tag(host, player, STASH_KEY, Some(Tag::List(list)));
    for (slot, _) in slots {
        let _ = player.set_inventory_slot(host, slot, None);
    }
}

/// Devuelve el inventario guardado. `clear`: vacía antes lo que lleve (lo del sueño no se queda).
/// Lo que no cabe en su hueco va a donde quepa.
fn restore_inventory(host: &mut dyn ServerHost, player: PlayerRef, clear: bool) {
    let Some(data) = player.persistent_data(host) else { return };
    let Some(Tag::List(list)) = data.get(&STASH_KEY.into()).cloned() else { return };
    if clear {
        for (slot, _) in player.inventory_slots(host).unwrap_or_default() {
            let _ = player.set_inventory_slot(host, slot, None);
        }
    }
    let used: HashSet<u32> = player.inventory_slots(host).unwrap_or_default().into_iter().map(|(s, _)| s).collect();
    for entry in list {
        let Tag::Compound(c) = entry else { continue };
        let (Some(Tag::Int(slot)), Some(Tag::Compound(item))) = (c.get(&"slot".into()), c.get(&"item".into())) else { continue };
        let Some(stack) = ItemStack::from_saved_nbt(host, item) else { continue };
        let slot = *slot as u32;
        if used.contains(&slot) || slot >= 10_000 || player.set_inventory_slot(host, slot, Some(stack.clone())).is_err() {
            let _ = player.give_stack(host, stack);
        }
    }
    write_tag(host, player, STASH_KEY, None);
}

// ───────────────────────────── llegar al sueño ─────────────────────────────

fn arrive(host: &mut dyn ServerHost, player: PlayerRef, d: &mut Dream) {
    let living = LivingRef::new(EntityRef::from(player));
    if living.is_sleeping(host) == Some(true) {
        let _ = living.stop_sleeping(host);
    }
    d.mask = living.equipment(host, EquipmentSlot::Head).is_some_and(|s| item_id(host, &s) == MASK_ITEM);
    stash_inventory(host, player);
    give_gear(host, player, d);
    d.abilities = player.abilities(host);
    let at = [f64::from(d.bed[0]) + 0.5, f64::from(d.bed[1]) + 0.6, f64::from(d.bed[2]) + 0.5];
    EntityRef::from(player).teleport_to_level(host, &d.level_id, at, None);
    let _ = player.set_time(host, DREAM_NIGHT, false);
    let mut s = load_state(host, player);
    d.fragments = std::mem::take(&mut s.carry);
    save_state(host, player, &s);
    d.phase = Phase::Active;
    d.age = 0;
    d.duration = config::dream_ticks();
    d.trail.clear();
    if d.fragments > 0 {
        tell(host, player, &format!("La Máscara de Morfeo te devuelve {} fragmentos de lucidez.", d.fragments), "light_purple");
    }
}

/// Un arma, una comida y una armadura al azar: el sueño te quita lo tuyo, pero no te deja indefenso.
fn give_gear(host: &mut dyn ServerHost, player: PlayerRef, d: &mut Dream) {
    let gear = dreamer::gear(&mut d.rng, d.dreamer);
    let living = LivingRef::new(EntityRef::from(player));
    if let Some(stack) = make_stack(host, &gear.weapon, 1, None) {
        let _ = player.set_inventory_slot(host, 0, Some(stack));
    }
    if let Some(stack) = make_stack(host, gear.food.0, gear.food.1, None) {
        let _ = player.set_inventory_slot(host, 1, Some(stack));
    }
    let slots = [EquipmentSlot::Head, EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet];
    for (slot, piece) in slots.into_iter().zip(&gear.armor) {
        if let Some(stack) = piece.as_deref().and_then(|id| make_stack(host, id, 1, None)) {
            let _ = living.set_equipment(host, slot, Some(stack));
        }
    }
    if gear.shield {
        if let Some(stack) = make_stack(host, "minecraft:shield", 1, None) {
            let _ = living.set_equipment(host, EquipmentSlot::OffHand, Some(stack));
        }
    }
}

/// Recoloca la cama (para que tenga su entidad de bloque) y mezcla los biomas visitados.
fn settle_level(host: &mut dyn ServerHost, level: LevelRef, d: &Dream) {
    if d.age == 3 {
        if let Some(air) = host.block_state_id("minecraft:air") {
            for (p, name) in &d.plan.bed_blocks {
                if let Some(state) = host.block_state_id(name) {
                    let _ = level.set_block(host, *p, air, BlockUpdateFlags::CLIENTS);
                    let _ = level.set_block(host, *p, state, BlockUpdateFlags::CLIENTS);
                }
            }
        }
    }
    if d.age == 20 {
        for (biome, min, max) in &d.plan.biome_patches {
            let mut y = min[1];
            while y <= max[1] {
                let top = (y + 31).min(max[1]);
                let _ = level.fill_biome(host, [min[0], y, min[2]], [max[0], top, max[2]], biome);
                y = top + 1;
            }
        }
    }
}

fn floats(values: &[f32]) -> Tag {
    Tag::List(values.iter().map(|v| Tag::Float(v.to_bits())).collect())
}

fn stack_tag(id: &str) -> Tag {
    Tag::compound([("id", Tag::String(id.into())), ("count", Tag::Int(1))])
}

/// Giro de `degrees` alrededor del eje vertical, como cuaternión.
fn turn(degrees: f32) -> [f32; 4] {
    let half = degrees.to_radians() / 2.0;
    [0.0, half.sin(), 0.0, half.cos()]
}

/// Un objeto gigante que flota y gira: un `item_display`.
fn spawn_floating(host: &mut dyn ServerHost, level_id: &str, pos: [f64; 3], item: &str) -> Option<EntityRef> {
    let transformation = Tag::compound([
        ("translation", floats(&[0.0; 3])),
        ("left_rotation", floats(&turn(0.0))),
        ("scale", floats(&[FLOAT_SCALE; 3])),
        ("right_rotation", floats(&[0.0, 0.0, 0.0, 1.0])),
    ]);
    let Tag::Compound(nbt) = Tag::compound([
        ("item", stack_tag(item)),
        ("transformation", transformation),
        ("billboard", Tag::String("fixed".into())),
        ("interpolation_duration", Tag::Int(SPIN_TICKS as i32)),
        ("brightness", Tag::compound([("sky", Tag::Int(15)), ("block", Tag::Int(15))])),
    ]) else {
        return None;
    };
    let id = host.summon(level_id, "minecraft:item_display", pos, nbt)?;
    host.entity(id)
}

/// Un maniquí: un soporte de armadura con cabeza y algo en la mano, de pie en `feet`.
fn spawn_mannequin(host: &mut dyn ServerHost, level_id: &str, feet: [f64; 3], head: &str, hand: &str) -> Option<EntityRef> {
    let yaw = ((feet[0] * 37.0 + feet[2] * 91.0).rem_euclid(360.0)) as f32;
    let Tag::Compound(nbt) = Tag::compound([
        ("ShowArms", Tag::Byte(1)),
        ("NoBasePlate", Tag::Byte(1)),
        ("Invulnerable", Tag::Byte(1)),
        ("NoGravity", Tag::Byte(1)),
        // Nadie le quita lo que lleva.
        ("DisabledSlots", Tag::Int(4_144_959)),
        ("Rotation", floats(&[yaw, 0.0])),
        ("equipment", Tag::compound([("head", stack_tag(head)), ("mainhand", stack_tag(hand))])),
        ("Pose", Tag::compound([("RightArm", floats(&[-70.0, 20.0, 0.0])), ("LeftArm", floats(&[10.0, 0.0, -12.0]))])),
    ]) else {
        return None;
    };
    let id = host.summon(level_id, "minecraft:armor_stand", feet, nbt)?;
    host.entity(id)
}

/// Una criatura anómala: el mob con lo que la hace rara.
fn spawn_creature(host: &mut dyn ServerHost, level: LevelRef, spec: Spec, pos: [f64; 3]) -> Option<EntityRef> {
    let e = level.spawn_mob(host, spec.mob()?, pos, SpawnReason::Triggered)?;
    let living = LivingRef::new(e);
    let _ = MobRef::new(e).set_persistence_required(host);
    match spec {
        Spec::Armed { item, .. } => {
            if let Some(stack) = make_stack(host, item, 1, None) {
                let _ = living.set_equipment(host, EquipmentSlot::MainHand, Some(stack));
            }
        }
        Spec::Hat { item, .. } => {
            if let Some(stack) = make_stack(host, item, 1, None) {
                let _ = living.set_equipment(host, EquipmentSlot::Head, Some(stack));
            }
        }
        Spec::Voice { .. } => {
            let _ = e.set_silent(host, true);
        }
        Spec::Sized { scale, .. } => {
            let _ = living.set_attribute_base(host, "minecraft:scale", f64::from(scale));
        }
        _ => {}
    }
    // Los no-muertos no arden aunque el cielo del sueño clarease.
    if let Some(key) = host.effect_key("minecraft:fire_resistance") {
        let _ = living.add_effect(host, &ActiveEffect::new(key, 1_000_000, 0, true, false, false));
    }
    Some(e)
}

fn spawn_entities(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, d: &mut Dream) {
    let mut missing = false;
    let level_id = d.level_id.clone();
    for a in d.anomalies.iter_mut() {
        if a.entity.is_some() || a.respawn > 0 {
            continue;
        }
        let spawned = match a.species.spec {
            Spec::Floating { item } => spawn_floating(host, &level_id, a.pos, item),
            Spec::Mannequin { head, hand } => spawn_mannequin(host, &level_id, [a.pos[0], a.pos[1] - 1.0, a.pos[2]], head, hand),
            spec if spec.mob().is_some() => spawn_creature(host, level, spec, a.pos),
            _ => continue,
        };
        match spawned {
            Some(e) => {
                let _ = e.add_tag(host, ENTITY_TAG);
                a.entity = Some(e);
            }
            None => missing = true,
        }
    }
    if !d.extras {
        d.extras = true;
        // Versiones oníricas de los mobs del historial: de otro tamaño, como en los sueños.
        for (kind, pos) in d.plan.mobs.clone() {
            if let Some(e) = level.spawn_mob(host, &kind, pos, SpawnReason::Triggered) {
                let _ = e.add_tag(host, ENTITY_TAG);
                let scale = if d.rng.chance(0.5) { 0.6 } else { 1.5 };
                let _ = LivingRef::new(e).set_attribute_base(host, "minecraft:scale", scale);
                let _ = MobRef::new(e).set_persistence_required(host);
                let mut name = Text::literal("Recuerdo");
                name.style.color = Some("light_purple".into());
                let _ = e.set_custom_name(host, Some(name));
            }
        }
        // Visitantes: los jugadores encontrados, con su cabeza.
        for (name, pos) in d.plan.visitors.clone() {
            if let Some(id) = spawn_figure(host, player, pos, &name, false) {
                d.client_ids.push(id);
            }
        }
        if d.anomalies.iter().any(|a| a.species.spec == Spec::Shadow) {
            let own = player.name(host).unwrap_or_default();
            d.shadow = spawn_figure(host, player, d.ret, &own, true);
        }
    }
    // Si algo no pudo aparecer (chunk aún sin cargar) se reintenta hasta el tick 200.
    d.spawned = !missing || d.age > 200;
}

/// Una figura solo visible para `viewer`: un soporte con la cabeza de `name`. La sombra va de negro.
fn spawn_figure(host: &mut dyn ServerHost, viewer: PlayerRef, pos: [f64; 3], name: &str, shadow: bool) -> Option<i32> {
    let kind = Identifier::parse("minecraft:armor_stand").ok()?;
    let id = viewer.spawn_client_entity(host, ClientEntitySpec::new(kind, pos)).ok()?;
    let head = make_stack(host, "minecraft:player_head", 1, Some(Tag::compound([("minecraft:profile", Tag::compound([("name", Tag::String(name.into()))]))])))
        .or_else(|| make_stack(host, "minecraft:player_head", 1, None));
    let mut slots = vec![EquipmentSlot::Head];
    let mut stacks = vec![head];
    let black = |host: &dyn mod_api::Host, item: &str| {
        make_stack(host, item, 1, Some(Tag::compound([("minecraft:dyed_color", Tag::Int(0x10_10_14))])))
    };
    let (chest, legs, feet) = if shadow {
        (black(host, "minecraft:leather_chestplate"), black(host, "minecraft:leather_leggings"), black(host, "minecraft:leather_boots"))
    } else {
        (
            make_stack(host, "minecraft:leather_chestplate", 1, Some(Tag::compound([("minecraft:dyed_color", Tag::Int(0xB0_A0_FF))]))),
            None,
            None,
        )
    };
    for (slot, stack) in [(EquipmentSlot::Chest, chest), (EquipmentSlot::Legs, legs), (EquipmentSlot::Feet, feet)] {
        if stack.is_some() {
            slots.push(slot);
            stacks.push(stack);
        }
    }
    let _ = viewer.set_client_entity_equipment(host, id, slots, stacks);
    Some(id)
}

// ───────────────────────────── cada tick del sueño ─────────────────────────────

fn detect(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, d: &mut Dream, index: usize) {
    let a = &mut d.anomalies[index];
    a.detected = true;
    a.stare = 0;
    if a.glowing {
        if let Some(e) = a.entity {
            let _ = e.set_glowing(host, false);
        }
        a.glowing = false;
    }
    let species = a.species;
    let pos = a.entity.filter(|_| a.is_creature()).and_then(|e| e.position(host)).unwrap_or(a.pos);
    let is_new = !load_state(host, player).registry.contains_key(&species.id);
    let before = lucidity::level(d.fragments);
    d.fragments += species.rarity.fragments();
    d.essences[species.rarity.essence().index()] += 1;
    let after = lucidity::level(d.fragments);
    // Cada anomalía encontrada alarga el sueño.
    d.duration = d.duration.saturating_add(config::bonus_ticks());
    d.toast = species.name.clone();
    d.toast_seq += 1;
    d.toast_new = is_new;
    d.toast_rarity = species.rarity as u8;
    let _ = level.play_sound(host, "minecraft:block.amethyst_block.resonate", pos, SoundSource::Master, 1.2, 1.4);
    let _ = player.play_sound(host, "minecraft:entity.experience_orb.pickup", SoundSource::Master, 0.7, if is_new { 1.6 } else { 1.0 });
    if let Some(pk) = PARTICLES.get() {
        let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(pk.witch), None, pos, [0.6, 0.6, 0.6], 0.05, 30);
    }
    if after > before {
        action_bar(host, player, &format!("Lucidez {after}: {}. {}", lucidity::name(after), lucidity::ability(after)), "aqua");
        let _ = player.play_sound(host, "minecraft:block.beacon.power_select", SoundSource::Master, 0.8, 1.6);
    }
    let hud = hud_for(host, player, Some(d));
    send_hud(host, player, &hud);
}

/// Ticks que dura cada aplicación de un efecto de zona (algunos parpadean o tardan en notarse).
fn zone_effect_ticks(effect: &str) -> i32 {
    match effect {
        "minecraft:night_vision" => 260,
        "minecraft:nausea" => 140,
        "minecraft:darkness" => 80,
        _ => 16,
    }
}

/// ¿Está `pos` dentro de la zona de centro `center`?
fn in_zone(pos: [f64; 3], center: [f64; 3], half: [f64; 3]) -> bool {
    anomaly::flat_distance(pos, center) <= half[0] && pos[1] - center[1] >= -1.5 && pos[1] - center[1] <= 6.0
}

/// Caja con la que se mira una criatura: alrededor de donde está ahora, según su tamaño.
fn creature_box(spec: Spec, at: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let scale = match spec {
        Spec::Sized { scale, .. } => f64::from(scale),
        _ => 1.0,
    };
    let (w, h) = ((0.5 * scale).max(0.35), (0.9 * scale).max(0.4));
    ([at[0], at[1] + h, at[2]], [w, h, w])
}

fn tick_dream(host: &mut dyn ServerHost, player: PlayerRef, d: &mut Dream) -> Option<Ending> {
    d.age += 1;
    let Some(dim) = player_dim(host, player) else { return None };
    if dim != d.level_id {
        // Algo lo sacó del sueño (otro mod, un comando): se acaba.
        return (d.age > 60).then_some(Ending::Interrumpido);
    }
    let level = player.level(host)?;
    settle_level(host, level, d);
    if d.age >= 30 && (!d.spawned || d.age % 40 == 0 && d.age <= 200) {
        spawn_entities(host, player, level, d);
    }
    let me = EntityRef::from(player);
    let pos = me.position(host).unwrap_or(d.ret);

    // La Sombra: repite tus pasos con 2 segundos de retraso.
    d.trail.push_back(pos);
    while d.trail.len() > SHADOW_DELAY {
        d.shadow_pos = d.trail.pop_front().unwrap_or(pos);
    }
    if let (Some(id), true) = (d.shadow, d.age % 2 == 0) {
        let yaw = me.rotation(host).map_or(0.0, |r| r[0]);
        let _ = player.move_client_entity(host, id, d.shadow_pos, yaw, 0.0);
    }

    // Lo que hace cada anomalía viva.
    let lost = d.plan.lost.clone();
    let mut respawn = false;
    for i in 0..d.anomalies.len() {
        let (spec, apos, half, detected) = {
            let a = &d.anomalies[i];
            (a.species.spec, a.pos, a.half, a.detected)
        };
        // Una criatura que muere o se cae del sueño vuelve a su sitio: nada se pierde aquí.
        if d.anomalies[i].is_creature() {
            let floor = f64::from(d.bed[1] - 40);
            let check = d.age % 20 == 0;
            let a = &mut d.anomalies[i];
            if a.respawn > 0 {
                a.respawn -= 1;
                respawn |= a.respawn == 0;
            } else if let (Some(e), true) = (a.entity, check) {
                let gone = LivingRef::new(e).alive(host) == Some(false) || e.position(host).is_none_or(|p| p[1] < floor);
                if gone {
                    let _ = e.discard(host);
                    a.entity = None;
                    a.glowing = false;
                    a.respawn = if detected { u32::MAX } else { 60 };
                }
            }
        }
        match spec {
            Spec::Voice { sound, .. } => {
                let a = &mut d.anomalies[i];
                a.next_sound = a.next_sound.saturating_sub(1);
                if a.next_sound == 0 {
                    a.next_sound = 60 + d.rng.below(80);
                    if let Some(p) = a.entity.and_then(|e| e.position(host)) {
                        let _ = level.play_sound(host, sound, p, SoundSource::Neutral, 1.0, 1.0);
                    }
                }
            }
            Spec::Floating { .. } if d.age % SPIN_TICKS == 0 => {
                let a = &mut d.anomalies[i];
                a.spin = (a.spin + 120.0) % 360.0;
                let spin = a.spin;
                if let Some(display) = a.entity.and_then(|e| host.display(e)) {
                    let bob = if spin < 180.0 { 0.18 } else { -0.18 };
                    let _ = display.set_interpolation_duration(host, SPIN_TICKS as i32);
                    let _ = display.set_start_interpolation(host, 0);
                    let _ = display.set_transformation(
                        host,
                        mod_api::Transformation {
                            translation: [0.0, bob, 0.0],
                            left_rotation: turn(spin),
                            scale: [FLOAT_SCALE; 3],
                            right_rotation: [0.0, 0.0, 0.0, 1.0],
                        },
                    );
                }
            }
            Spec::Zone { effect, amplifier } => {
                let inside = in_zone(pos, apos, half);
                if inside && d.age % 5 == 0 {
                    if let Some(key) = host.effect_key(effect) {
                        let fx = ActiveEffect::new(key, zone_effect_ticks(effect), i32::from(amplifier), true, false, false);
                        let _ = LivingRef::new(me).add_effect(host, &fx);
                    }
                }
                if d.age % 10 == 0 && !detected {
                    if let Some(pk) = PARTICLES.get() {
                        let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(pk.ash), None, apos, [1.2, 0.6, 1.2], 0.0, 12);
                        let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(pk.end_rod), None, apos, [1.0, 0.2, 1.0], 0.01, 2);
                    }
                }
                enter_zone(host, player, level, d, i, inside);
            }
            Spec::Sound { sound } => {
                let inside = in_zone(pos, apos, half);
                let a = &mut d.anomalies[i];
                a.next_sound = a.next_sound.saturating_sub(1);
                if a.next_sound == 0 {
                    a.next_sound = 30 + d.rng.below(50);
                    if anomaly::flat_distance(pos, apos) <= 16.0 {
                        let _ = level.play_sound(host, sound, apos, SoundSource::Ambient, 1.4, 1.0);
                        if let (Some(pk), false) = (PARTICLES.get(), detected) {
                            let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(pk.end_rod), None, apos, [1.0, 0.8, 1.0], 0.02, 6);
                        }
                    }
                }
                enter_zone(host, player, level, d, i, inside);
            }
            Spec::Rain { item } if d.age % 8 == 0 => {
                let item = if item.is_empty() {
                    lost.get(d.rng.below(lost.len().max(1) as u32) as usize).cloned().unwrap_or_else(|| "minecraft:paper".into())
                } else {
                    item.to_owned()
                };
                if let Some(stack) = make_stack(host, &item, 1, None) {
                    let (ox, oz) = (d.rng.unit() * 4.4 - 2.2, d.rng.unit() * 4.4 - 2.2);
                    let at = [apos[0] + ox, apos[1] + half[1], apos[2] + oz];
                    if let Ok(Some(e)) = level.spawn_item_with_motion(host, at[0], at[1], at[2], stack, [0.0, -0.2, 0.0], 32_767) {
                        let _ = e.add_tag(host, ENTITY_TAG);
                        d.ghosts.push((e, 50));
                    }
                }
            }
            _ => {}
        }
    }
    if respawn {
        d.spawned = false;
    }
    // Los objetos fantasma no se quedan: desaparecen al poco de caer.
    let mut keep = Vec::new();
    for (e, ttl) in std::mem::take(&mut d.ghosts) {
        if ttl == 0 {
            let _ = e.discard(host);
        } else {
            keep.push((e, ttl - 1));
        }
    }
    d.ghosts = keep;

    // Detección con la mirada: vale mirar cualquier parte de la anomalía.
    if d.age % 2 == 0 {
        let (Some(eye), Some(view)) = (me.eye_position(host), me.view_vector(host)) else { return None };
        for i in 0..d.anomalies.len() {
            let a = &d.anomalies[i];
            let spec = a.species.spec;
            if a.detected || spec.detection() != Detection::Stare {
                continue;
            }
            // Caja que hay que mirar, alcance y si hace falta verla sin nada en medio.
            let (center, half, reach, sight) = match spec {
                Spec::Shadow => {
                    if d.shadow.is_none() {
                        continue;
                    }
                    ([d.shadow_pos[0], d.shadow_pos[1] + 1.0, d.shadow_pos[2]], [0.45, 1.0, 0.45], 32.0, false)
                }
                Spec::Structure { .. } => (a.pos, a.half, anomaly::REACH, false),
                Spec::Rain { .. } => (a.pos, a.half, 40.0, false),
                Spec::Misplaced { .. } => (a.pos, a.half, 24.0, false),
                _ if a.is_creature() => {
                    let Some(p) = a.entity.and_then(|e| e.position(host)) else { continue };
                    let (center, half) = creature_box(spec, p);
                    (center, half, 32.0, true)
                }
                _ => (a.pos, a.half, 32.0, true),
            };
            let seen = anomaly::looking_at(eye, view, center, half, reach) && (!sight || level.line_of_sight(host, eye, center).unwrap_or(true));
            if seen {
                d.anomalies[i].stare += 2;
                if d.anomalies[i].stare >= anomaly::STARE_TICKS {
                    detect(host, player, level, d, i);
                }
            } else {
                d.anomalies[i].stare = d.anomalies[i].stare.saturating_sub(2);
            }
        }
    }

    let lvl = lucidity::level(d.fragments);
    // Lucidez 1: las anomalías cercanas se iluminan sutilmente.
    if lvl >= 1 && d.age % 10 == 0 {
        for i in 0..d.anomalies.len() {
            let a = &d.anomalies[i];
            if a.detected || a.species.spec == Spec::Shadow {
                continue;
            }
            let apos = a.entity.and_then(|e| e.position(host)).unwrap_or(a.pos);
            let near = anomaly::distance_to_box(pos, apos, a.half) <= anomaly::GLOW_RANGE;
            match a.entity {
                Some(e) if near != a.glowing => {
                    let _ = e.set_glowing(host, near);
                    d.anomalies[i].glowing = near;
                }
                None if near => {
                    if let Some(pk) = PARTICLES.get() {
                        let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(pk.end_rod), None, apos, [0.8, 0.8, 0.8], 0.01, 4);
                    }
                }
                _ => {}
            }
        }
    }
    // Lucidez 2: vuelas y el suelo cambia a tu paso.
    if lvl >= 2 {
        if !d.flight {
            if let Some(mut ab) = player.abilities(host) {
                ab.may_fly = true;
                let _ = player.set_abilities(host, ab);
            }
            d.flight = true;
        }
        if d.age % 4 == 0 && me.on_ground(host) == Some(true) && !d.walk_states.is_empty() {
            if let Some(below) = me.on_block(host) {
                let near_bed = (below[0] - d.bed[0]).abs() <= 1 && (below[2] - d.bed[2]).abs() <= 1;
                if !near_bed && d.walked.insert(below) && d.walked.len() < 4096 {
                    let ok = level.block_state(host, below).is_some_and(|s| {
                        let id = s.block().id(host);
                        !plan::is_air(&id) && !plan::is_liquid(&id) && !id.ends_with("_bed") && id != "minecraft:barrier"
                    });
                    if ok {
                        let st = d.walk_states[d.walked.len() % d.walk_states.len()];
                        let _ = level.set_block(host, below, st, BlockUpdateFlags::CLIENTS);
                    }
                }
            }
        }
    }

    if d.age % 10 == 0 {
        // Sentido onírico: a cuánto queda la anomalía sin detectar más cercana.
        d.near = d
            .anomalies
            .iter()
            .filter(|a| !a.detected && a.species.spec != Spec::Shadow)
            .map(|a| {
                let at = a.entity.filter(|_| a.is_creature()).and_then(|e| e.position(host)).unwrap_or(a.pos);
                anomaly::distance_to_box(pos, at, a.half)
            })
            .fold(None, |best: Option<f64>, dist| Some(best.map_or(dist, |b| b.min(dist))))
            .map_or(-1, |dist| dist.round() as i32);
        let hud = hud_for(host, player, Some(d));
        send_hud(host, player, &hud);
    }
    // Todas las anomalías encontradas: el sueño no tiene más que enseñar y amanece en unos segundos.
    if all_found(&d.anomalies) && d.duration > d.age + EARLY_DAWN {
        d.duration = d.age + EARLY_DAWN;
        action_bar(host, player, "Has encontrado todas las anomalías. El sueño empieza a deshacerse...", "light_purple");
        let _ = player.play_sound(host, "minecraft:block.beacon.deactivate", SoundSource::Master, 0.8, 0.8);
        let hud = hud_for(host, player, Some(d));
        send_hud(host, player, &hud);
    }
    (d.age >= d.duration).then_some(Ending::Amanecer)
}

/// Quedarse dentro de una zona la detecta.
fn enter_zone(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, d: &mut Dream, index: usize, inside: bool) {
    let a = &mut d.anomalies[index];
    if a.detected {
        return;
    }
    if inside {
        a.stare += 1;
        if a.stare >= anomaly::ENTER_TICKS {
            detect(host, player, level, d, index);
        }
    } else {
        a.stare = a.stare.saturating_sub(1);
    }
}

/// Ticks que tarda en amanecer tras encontrar todas las anomalías.
const EARLY_DAWN: u32 = 60;

fn all_found(anomalies: &[Live]) -> bool {
    !anomalies.is_empty() && anomalies.iter().all(|a| a.detected)
}

// ───────────────────────────── despertar ─────────────────────────────

/// Termina el sueño de `uuid` (si lo hay) con `ending`.
pub fn wake(host: &mut dyn ServerHost, uuid: u128, ending: Ending) -> bool {
    let Some(d) = take_dream(uuid) else { return false };
    let Some(player) = host.player(uuid) else {
        CLOSING.lock().unwrap_or_else(|e| e.into_inner()).push(d.level_id);
        return true;
    };
    finish(host, player, d, ending);
    true
}

fn finish(host: &mut dyn ServerHost, player: PlayerRef, d: Dream, ending: Ending) {
    let arrived = matches!(d.phase, Phase::Active);
    let lvl = lucidity::level(d.fragments);
    let (_, now) = clock(host, player);
    let mut s = load_state(host, player);
    let me = EntityRef::from(player);
    let living = LivingRef::new(me);

    for id in d.client_ids.iter().chain(d.shadow.iter()) {
        let _ = player.remove_client_entity(host, *id);
    }
    if arrived {
        if let Some(ab) = d.abilities.clone() {
            let _ = player.set_abilities(host, ab);
        }
        let _ = player.reset_time(host);
        if ending == Ending::Muerte {
            let max = living.max_health(host).unwrap_or(20.0);
            let _ = living.set_health(host, max);
            let _ = living.remove_all_effects(host);
            let _ = me.extinguish_fire(host);
            let _ = me.set_air_supply(host, 300);
            let _ = me.reset_fall_distance(host);
            let _ = player.set_food_level(host, 20);
            let peso = Peso::from_lucidity(lvl);
            s.peso = s.peso.max(peso);
            s.peso_until = now + peso::DURATION;
        }
        restore_inventory(host, player, true);
        for e in Essence::ALL {
            let n = d.essences[e.index()];
            if n > 0 {
                if let Some(stack) = make_stack(host, e.item(), n as i32, None) {
                    let _ = player.give_stack(host, stack);
                }
            }
        }
        me.teleport_to_level(host, &d.bed_dim, d.ret, None);
    } else {
        restore_inventory(host, player, false);
    }

    s.carry = if arrived { lucidity::carried(d.fragments, d.mask) } else { s.carry };
    s.active = None;
    let mut result = None;
    let found: Vec<anomaly::Id> = d.anomalies.iter().filter(|a| a.detected).map(|a| a.species.id).collect();
    let goal = d.anomalies.len() as u32;
    if arrived {
        let cells: Vec<(usize, usize)> =
            d.anomalies.iter().filter(|a| a.detected).filter_map(|a| plan::map_cell(d.bed, d.radius, a.pos)).collect();
        let entry = Entry {
            night: s.nights + 1,
            day: d.day,
            lucidity: lvl,
            ending,
            detected: found.clone(),
            goal,
            map: journal::mark_map(&d.plan.map, &cells),
        };
        result = Some(s.record_night(entry));
        let mobs: Vec<String> = d.plan.mobs.iter().map(|(k, _)| k.clone()).collect();
        if !mobs.is_empty() {
            s.dream_mobs = mobs;
        }
    }
    save_state(host, player, &s);
    if let Some(result) = result {
        convert_diaries(host, player);
        let head = match ending {
            Ending::Amanecer if goal > 0 && found.len() as u32 >= goal => "Noche perfecta: amanece.",
            Ending::Amanecer => "Amanece. Abres los ojos de verdad.",
            Ending::Muerte => "Mueres en el sueño y despiertas sobresaltado.",
            Ending::Interrumpido => "El sueño se deshace de golpe.",
        };
        let mut lines = vec![
            head.to_owned(),
            format!("Anomalías {}/{goal} · Lucidez {lvl} ({})", found.len(), lucidity::name(lvl)),
            format!("+{} XP · Nivel {} · {}", result.xp, result.level_after, dreamer::rank(result.level_after)),
        ];
        if result.level_after > result.level_before {
            lines.push(format!("¡Subes a nivel {}!", result.level_after));
            let _ = player.play_sound(host, "minecraft:entity.player.levelup", SoundSource::Master, 0.9, 1.0);
        }
        if !result.new_species.is_empty() {
            lines.push(format!("{} nuevas en el Registro", result.new_species.len()));
        }
        for t in &result.new_titles {
            lines.push(format!("Nuevo título: «{t}»"));
        }
        if !result.new_titles.is_empty() {
            let _ = player.play_sound(host, "minecraft:ui.toast.challenge_complete", SoundSource::Master, 0.8, 1.0);
        }
        tell(host, player, &lines[..2].join(" "), "light_purple");
        if s.carry > 0 {
            tell(host, player, &format!("La Máscara de Morfeo guarda {} fragmentos para la próxima noche.", s.carry), "aqua");
        }
        if ending == Ending::Muerte {
            let warning = Peso::from_lucidity(lvl).warning();
            tell(host, player, warning, "dark_purple");
        }
        let seq = {
            let mut seq = SUMMARY_SEQ.lock().unwrap_or_else(|e| e.into_inner());
            *seq += 1;
            *seq
        };
        LAST_NIGHT.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(player.uuid(), (seq, lines));
    }
    send_codex(host, player);
    let hud = hud_for(host, player, None);
    send_hud(host, player, &hud);
    CLOSING.lock().unwrap_or_else(|e| e.into_inner()).push(d.level_id);
}

/// Cambia los diarios antiguos (libros escritos con la marca del mod) por el Diario nuevo, que abre el Códice.
pub fn convert_diaries(host: &mut dyn ServerHost, player: PlayerRef) {
    for (slot, stack) in player.inventory_slots(host).unwrap_or_default() {
        if item_id(host, &stack) != "minecraft:written_book" {
            continue;
        }
        let Some(nbt) = stack.to_nbt(host) else { continue };
        let Some(Tag::Compound(components)) = nbt.get(&"components".into()) else { continue };
        let Some(Tag::Compound(data)) = components.get(&"minecraft:custom_data".into()) else { continue };
        if !data.contains_key(&DIARY_MARK.into()) {
            continue;
        }
        if let Some(new) = make_stack(host, DIARY_ITEM, stack.count() as i32, None) {
            let _ = player.set_inventory_slot(host, slot, Some(new));
        }
    }
}

// ───────────────────────────── el Peso en la vigilia ─────────────────────────────

fn clear_peso_fx(host: &mut dyn ServerHost, player: PlayerRef) {
    let fx = PESO_FX.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&player.uuid()));
    if let Some((id, ..)) = fx.and_then(|f| f.shadow) {
        let _ = player.remove_client_entity(host, id);
    }
    let hud = hud_for(host, player, None);
    send_hud(host, player, &hud);
}

/// Sombras que observan desde lejos y ecos del sueño, para quien carga Peso.
fn tick_peso(host: &mut dyn ServerHost, player: PlayerRef, tick: u64) {
    let uuid = player.uuid();
    let (_, now) = clock(host, player);
    let s = load_state(host, player);
    let active = peso::active(s.peso, s.peso_until, now);
    let had = PESO_FX.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains_key(&uuid));
    if active == Peso::Ninguno {
        if had {
            clear_peso_fx(host, player);
        }
        return;
    }
    let mut fx = PESO_FX.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).remove(&uuid).unwrap_or_default();
    let mut rng = Rng::new(tick ^ (uuid as u64));
    let Some(pos) = EntityRef::from(player).position(host) else { return };
    if active.shadows() {
        match fx.shadow {
            Some((id, at, ttl)) => {
                let close = anomaly::flat_distance(pos, at) < 12.0;
                if close || ttl == 0 {
                    let _ = player.remove_client_entity(host, id);
                    fx.shadow = None;
                    fx.next_shadow = 600 + rng.below(900);
                } else {
                    fx.shadow = Some((id, at, ttl - 1));
                    // Siempre mirándote.
                    let yaw = ((pos[2] - at[2]).atan2(pos[0] - at[0]).to_degrees() - 90.0) as f32;
                    let _ = player.move_client_entity(host, id, at, yaw, 0.0);
                }
            }
            None => {
                fx.next_shadow = fx.next_shadow.saturating_sub(1);
                if fx.next_shadow == 0 {
                    let a = rng.unit() * std::f64::consts::TAU;
                    let dist = 20.0 + rng.unit() * 8.0;
                    let at = [pos[0] + a.cos() * dist, pos[1], pos[2] + a.sin() * dist];
                    let kind = rng.pick(&s.dream_mobs).cloned().unwrap_or_else(|| "minecraft:zombie".into());
                    if let Ok(kind) = Identifier::parse(&kind) {
                        let mut spec = ClientEntitySpec::new(kind, at);
                        // Invisible y brillante: solo se ve su silueta.
                        spec.data = vec![EntityDataItem::new(0, 0, vec![0x60])];
                        if let Ok(id) = player.spawn_client_entity(host, spec) {
                            fx.shadow = Some((id, at, 600));
                        }
                    }
                    fx.next_shadow = 600 + rng.below(900);
                }
            }
        }
    }
    if active.echoes() {
        fx.next_echo = fx.next_echo.saturating_sub(1);
        if fx.next_echo == 0 {
            let (sound, pitch) = if rng.chance(0.5) {
                ("minecraft:entity.cow.ambient", 1.0)
            } else {
                ("minecraft:block.amethyst_block.chime", 0.5 + rng.unit() as f32)
            };
            let _ = player.play_sound(host, sound, SoundSource::Ambient, 0.7, pitch);
            fx.next_echo = 900 + rng.below(1500);
        }
    } else if fx.next_echo == 0 {
        fx.next_echo = 900;
    }
    PESO_FX.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(uuid, fx);
    if tick % 200 == 0 {
        let hud = hud_for(host, player, None);
        send_hud(host, player, &hud);
    }
}

// ───────────────────────────── el Inconsciente ─────────────────────────────

/// Muestreo del historial: biomas, mobs vistos y jugadores cercanos.
fn sample_history(host: &mut dyn ServerHost, players: &[PlayerRef], tick: u64) {
    let keep = config::days_kept();
    for &player in players {
        if in_dream(host, player) {
            continue;
        }
        let (Some(level), Some(pos)) = (player.level(host), EntityRef::from(player).position(host)) else { continue };
        let (day, _) = clock(host, player);
        let uuid = player.uuid();
        if tick % 200 == 0 {
            let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
            if let Some(biome) = level.biome_at(host, bp) {
                with_history(uuid, |h| h.record_biome(day, keep, &biome));
            }
        }
        if tick % 100 == 0 {
            let r = 16.0;
            let near = level.entities_in(host, [pos[0] - r, pos[1] - r, pos[2] - r], [pos[0] + r, pos[1] + r, pos[2] + r]).unwrap_or_default();
            let mut kinds = Vec::new();
            for e in near {
                if e.classification(host).is_some_and(|c| c != mod_api::MobCategory::Misc) {
                    if let Some(k) = e.kind(host).map(|k| k.id(host)) {
                        kinds.push(k);
                    }
                }
            }
            let others: Vec<String> = players
                .iter()
                .filter(|p| p.uuid() != uuid)
                .filter(|p| player_dim(host, **p) == player_dim(host, player))
                .filter(|p| EntityRef::from(**p).position(host).is_some_and(|q| anomaly::flat_distance(q, pos) <= 48.0))
                .filter_map(|p| p.name(host))
                .collect();
            with_history(uuid, |h| {
                for k in &kinds {
                    h.record_seen(day, keep, k);
                }
                for n in &others {
                    h.record_player(day, keep, n);
                }
            });
        }
        if tick % 1200 == 0 {
            save_history(host, player);
        }
    }
}

pub fn record_mined(host: &mut dyn ServerHost, block: &str) {
    let Some(player) = host.players().acting_player() else { return };
    if in_dream(host, player) {
        return;
    }
    let (day, _) = clock(host, player);
    with_history(player.uuid(), |h| h.record_mined(day, config::days_kept(), block));
}

pub fn player_uuid_by_entity(id: u32) -> Option<u128> {
    PLAYER_IDS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&id).copied())
}

/// Daño recibido fuera del sueño (desde un hook sin `ServerHost`: se apunta en el día guardado).
pub fn record_damage(entity: i32, amount: f32) {
    let Some(uuid) = player_uuid_by_entity(entity as u32) else { return };
    if dreaming(uuid) {
        return;
    }
    let day = DAYS_SEEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&uuid).copied()).unwrap_or(0);
    with_history(uuid, |h| h.record_damage(day, config::days_kept(), amount));
}

/// Última jornada vista de cada jugador (para los hooks que no pueden leerla).
static DAYS_SEEN: Mutex<Option<HashMap<u128, i64>>> = Mutex::new(None);

/// Una muerte: si la causó un jugador, apunta la caza; si murió un jugador fuera del sueño,
/// recuerda lo que llevaba encima (La Lluvia de Ayer).
pub fn record_death(host: &mut dyn ServerHost, entity: u32, kind: &str, causing: i32) {
    if let Some(killer) = player_uuid_by_entity(causing as u32) {
        if let Some(p) = host.player(killer) {
            if !in_dream(host, p) {
                let (day, _) = clock(host, p);
                with_history(killer, |h| h.record_kill(day, config::days_kept(), kind));
            }
        }
    }
    if let Some(victim) = player_uuid_by_entity(entity) {
        if let Some(p) = host.player(victim) {
            if !in_dream(host, p) {
                let items: Vec<String> = p.inventory(host).unwrap_or_default().iter().map(|s| item_id(host, s)).collect();
                with_history(victim, |h| h.record_lost(items.iter().take(8).map(String::as_str)));
            }
        }
    }
}

// ───────────────────────────── entradas y salidas ─────────────────────────────

pub fn on_login(host: &mut dyn ServerHost, uuid: u128) {
    let Some(player) = host.player(uuid) else { return };
    STATES.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|m| m.remove(&uuid));
    load_history(host, player);
    let mut s = load_state(host, player);
    // Un sueño que no terminó (el juego se cerró dentro): se vuelve a la cama sin más.
    if let (Some(active), false) = (s.active.clone(), dreaming(uuid)) {
        restore_inventory(host, player, true);
        if let Some(mut ab) = player.abilities(host) {
            if player.is_creative(host) != Some(true) && player.is_spectator(host) != Some(true) {
                ab.may_fly = false;
                ab.flying = false;
                let _ = player.set_abilities(host, ab);
            }
        }
        let _ = player.reset_time(host);
        EntityRef::from(player).teleport_to_level(host, &active.dim, active.pos, None);
        s.active = None;
        save_state(host, player, &s);
        CLOSING.lock().unwrap_or_else(|e| e.into_inner()).push(active.level);
        tell(host, player, "El sueño se desvaneció mientras no estabas. Despiertas en tu cama.", "light_purple");
    }
    convert_diaries(host, player);
    LAST_NIGHT.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|m| m.remove(&uuid));
    send_codex(host, player);
    let hud = hud_for(host, player, None);
    send_hud(host, player, &hud);
}

pub fn on_logout(host: &mut dyn ServerHost, uuid: u128) {
    if let Some(player) = host.player(uuid) {
        // Salir durante el sueño lo corta (sin Peso): se vuelve a la cama con lo suyo.
        if dreaming(uuid) {
            wake(host, uuid, Ending::Interrumpido);
        }
        save_history(host, player);
    }
    HISTORIES.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|m| m.remove(&uuid));
    STATES.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|m| m.remove(&uuid));
    PESO_FX.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|m| m.remove(&uuid));
}

/// Morir dentro del sueño: no se muere de verdad, se despierta con Peso Onírico.
pub fn on_death(host: &mut dyn ServerHost, entity: u32) -> bool {
    let Some(uuid) = player_uuid_by_entity(entity) else { return false };
    let Some(player) = host.player(uuid) else { return false };
    if !dreaming(uuid) || !in_dream(host, player) {
        return false;
    }
    wake(host, uuid, Ending::Muerte)
}

/// Mundo cuyos sueños abandonados ya se limpiaron en esta sesión.
static CLEANED: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// Borra las carpetas de sueños que quedaron en disco: ningún sueño sobrevive a un reinicio.
fn clean_abandoned(host: &mut dyn ServerHost) {
    let Some(world) = host.world_dir() else { return };
    {
        let mut last = CLEANED.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&world) {
            return;
        }
        *last = Some(world.clone());
    }
    let Ok(entries) = std::fs::read_dir(world.join("dimensions").join(MOD_ID).join("sueno")) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.chars().all(|c| c.is_ascii_hexdigit() || c == '_') {
            continue;
        }
        let id = format!("{LEVEL_PREFIX}{name}");
        if !host.runtime_levels().is_open(&id) {
            let _ = host.runtime_levels().delete(&id);
        }
    }
}

pub fn server_tick(host: &mut dyn ServerHost) {
    let tick = {
        let mut t = TICK.lock().unwrap_or_else(|e| e.into_inner());
        *t += 1;
        *t
    };
    clean_abandoned(host);
    let players = host.players().server_players();
    if tick % 20 == 1 {
        let mut ids = HashMap::new();
        let mut days = HashMap::new();
        for &p in &players {
            ids.insert(EntityRef::from(p).id(), p.uuid());
            days.insert(p.uuid(), clock(host, p).0);
        }
        *PLAYER_IDS.lock().unwrap_or_else(|e| e.into_inner()) = Some(ids);
        *DAYS_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(days);
    }
    sample_history(host, &players, tick);

    for &player in &players {
        let uuid = player.uuid();
        let Some(mut d) = take_dream(uuid) else {
            if !in_dream(host, player) {
                tick_peso(host, player, tick);
                // Por si el aviso de sueño profundo no llega: dormido del todo, a soñar.
                let sleeping = LivingRef::new(EntityRef::from(player)).is_sleeping(host) == Some(true);
                if sleeping && player.sleep_timer(host).is_some_and(|t| t >= 100) {
                    on_deep_sleep(host, uuid);
                }
            }
            continue;
        };
        let ending = match d.phase {
            Phase::Opening { tries } => {
                if host.runtime_levels().is_open(&d.level_id) {
                    arrive(host, player, &mut d);
                    let hud = hud_for(host, player, Some(&d));
                    send_hud(host, player, &hud);
                    None
                } else if tries == 0 {
                    Some(Ending::Interrumpido)
                } else {
                    d.phase = Phase::Opening { tries: tries - 1 };
                    None
                }
            }
            Phase::Active => tick_dream(host, player, &mut d),
        };
        match ending {
            Some(e) => finish(host, player, d, e),
            None => put_dream(uuid, d),
        }
    }
    // Sueños de jugadores que ya no están.
    let gone: Vec<u128> = with_dreams(|m| m.keys().copied().filter(|u| host.player(*u).is_none()).collect());
    for uuid in gone {
        if let Some(d) = take_dream(uuid) {
            CLOSING.lock().unwrap_or_else(|e| e.into_inner()).push(d.level_id);
        }
    }
    if tick % 100 == 0 {
        for &p in &players {
            convert_diaries(host, p);
        }
    }
    // Niveles de sueño vacíos: se borran.
    let closing = std::mem::take(&mut *CLOSING.lock().unwrap_or_else(|e| e.into_inner()));
    let mut retry = Vec::new();
    for id in closing {
        match host.runtime_levels().delete(&id) {
            Ok(_) | Err(mod_api::RuntimeLevelError::NotOpen) => gen_remove(&id),
            Err(_) => retry.push(id),
        }
    }
    CLOSING.lock().unwrap_or_else(|e| e.into_inner()).extend(retry);
}

// ───────────────────────────── comandos de prueba ─────────────────────────────

pub fn command(host: &mut dyn ServerHost, player: PlayerRef, literals: &[&str], n: Option<i32>) {
    let uuid = player.uuid();
    match literals {
        [_, "sonar"] => {
            let Some(pos) = EntityRef::from(player).block_position(host) else { return };
            if let Err(e) = begin(host, player, pos) {
                tell(host, player, &format!("No se pudo soñar: {e}"), "red");
            }
        }
        [_, "anomalias"] => {
            let Some(d) = take_dream(uuid) else {
                tell(host, player, "No estás soñando.", "gray");
                return;
            };
            if matches!(d.phase, Phase::Active) {
                let found = d.anomalies.iter().filter(|a| a.detected).count();
                tell(host, player, &format!("Anomalías: {found}/{}", d.anomalies.len()), "light_purple");
                for a in &d.anomalies {
                    let p = a.entity.and_then(|e| e.position(host)).unwrap_or(a.pos);
                    let mark = if a.detected { "✔" } else { "·" };
                    let missing = if a.entity.is_none() && a.is_creature() { " (sin entidad)" } else { "" };
                    let s = a.species;
                    tell(
                        host,
                        player,
                        &format!("{mark} #{} {} [{}] en {:.0} {:.0} {:.0}{missing}", s.id, s.name, s.category.singular(), p[0], p[1], p[2]),
                        "gray",
                    );
                }
            }
            put_dream(uuid, d);
        }
        [_, "despertar"] => {
            if !wake(host, uuid, Ending::Amanecer) {
                tell(host, player, "No estás soñando.", "gray");
            }
        }
        [_, "lucidez"] => {
            let n = n.unwrap_or(0).max(0) as u32;
            let ok = with_dreams(|m| m.get_mut(&uuid).map(|d| d.fragments = n).is_some());
            let text = if ok { format!("Fragmentos de lucidez: {n} (nivel {}).", lucidity::level(n)) } else { "No estás soñando.".into() };
            tell(host, player, &text, "gray");
        }
        [_, "peso"] => {
            let (_, now) = clock(host, player);
            let mut s = load_state(host, player);
            s.peso = Peso::from_index(n.unwrap_or(0).clamp(0, 4) as u8);
            s.peso_until = if s.peso == Peso::Ninguno { 0 } else { now + peso::DURATION };
            save_state(host, player, &s);
            if s.peso == Peso::Ninguno {
                clear_peso_fx(host, player);
            }
            let hud = hud_for(host, player, None);
            send_hud(host, player, &hud);
            tell(host, player, &format!("Peso Onírico: {}.", s.peso.name()), "gray");
        }
        [_, "historial"] => {
            let (day, now) = clock(host, player);
            let keep = config::days_kept();
            let summary = with_history(uuid, |h| h.summary(day, keep, now)).unwrap_or_default();
            let fmt = |v: &[(String, u32)]| v.iter().take(5).map(|(k, n)| format!("{k}×{n}")).collect::<Vec<_>>().join(", ");
            let lines = [
                format!("Inconsciente (últimas {keep} jornadas):"),
                format!("Minado (>50): {}", fmt(&summary.mined)),
                format!("Biomas: {}", summary.biomes.iter().take(5).cloned().collect::<Vec<_>>().join(", ")),
                format!("Mobs: {}", fmt(&summary.mobs)),
                format!("Daño recibido: {:.1}", summary.damage),
                format!("Jugadores: {}", summary.players.join(", ")),
                format!("Horas sin dormir: {}", summary.awake_hours),
                format!("Objetos perdidos: {}", summary.lost.len()),
            ];
            for l in lines {
                tell(host, player, &l, "gray");
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod early_dawn_tests {
    use super::*;

    fn live(detected: bool) -> Live {
        let mut live = Live::new(&anomaly::catalog()[0], [0.0; 3], [1.0; 3]);
        live.detected = detected;
        live
    }

    #[test]
    fn dawn_only_when_every_anomaly_is_found() {
        assert!(!all_found(&[]));
        assert!(!all_found(&[live(true), live(false)]));
        assert!(all_found(&[live(true), live(true)]));
    }

    #[test]
    fn zones_reach_from_the_floor_up() {
        let (center, half) = ([0.5, 65.0, 0.5], [2.6, 2.5, 2.6]);
        assert!(in_zone([1.5, 65.0, 0.5], center, half));
        // Levitando dentro de la zona sigue contando.
        assert!(in_zone([1.5, 69.0, 0.5], center, half));
        assert!(!in_zone([4.5, 65.0, 0.5], center, half));
        assert!(!in_zone([0.5, 75.0, 0.5], center, half));
    }

    #[test]
    fn creature_boxes_follow_their_size() {
        let normal = creature_box(Spec::Voice { mob: "minecraft:cow", sound: "" }, [0.0, 64.0, 0.0]);
        let giant = creature_box(Spec::Sized { mob: "minecraft:cow", scale: anomaly::GIANT }, [0.0, 64.0, 0.0]);
        let tiny = creature_box(Spec::Sized { mob: "minecraft:cow", scale: anomaly::TINY }, [0.0, 64.0, 0.0]);
        assert!(giant.1[1] > normal.1[1] && normal.1[1] > tiny.1[1]);
        // La caja se apoya en el suelo.
        for (center, half) in [normal, giant, tiny] {
            assert!((center[1] - half[1] - 64.0).abs() < 1e-9);
        }
    }

    #[test]
    fn a_third_of_a_turn() {
        let q = turn(120.0);
        assert!((q[1] - 60f32.to_radians().sin()).abs() < 1e-6 && (q[3] - 0.5).abs() < 1e-6);
        assert_eq!(zone_effect_ticks("minecraft:jump_boost"), 16);
    }
}
