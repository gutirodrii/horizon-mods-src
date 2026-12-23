//! Mobs Arena: desafíos PvE por criatura. Ver ENCARGO.md.
pub mod arena;
pub mod book;
pub mod config;
mod decor;
pub mod equipment;
pub mod health_bar;
pub mod nido;
pub mod osario;
pub mod portal;
pub mod progress;
pub mod salto;
pub mod victory;
pub mod wave;

use std::collections::HashMap;
use std::sync::Mutex;

use mod_api::{
    self, BlockKey, ChunkAccess, ChunkGenerator, DimensionSettings, EntityRef, Flow, Hooks,
    HostBlockStates, HostSide, InteractionResult, ItemPart, LivingRef, RegistrationContext, Registrar,
    ActiveEffect, Compound, ItemStack, MobRef, PlayerRef, RuntimeGenerator, RuntimeLevel, ServerHost, SpawnReason, Tag, ServerTickEvent, ServerTickPhase, Text,
};

pub const MOD_ID: &str = "mobs_arena";
use config::Creature;
/// El fluido declarado en `data/.../fluid/` crea un bloque con el mismo nombre.
const JUICE_BLOCK: &str = "mobs_arena:jugo_de_carne_podrida";

/// Estado en memoria de las entradas y salidas de arena (se pierde al cerrar el servidor).
#[derive(Default)]
struct Travel {
    /// Jugadores esperando a que se abra su arena: (jugador, nivel, intentos restantes).
    entering: Vec<(u128, String, u32)>,
    /// Dónde estaba cada jugador al entrar, para devolverlo.
    origin: HashMap<u128, (String, [f64; 3])>,
    /// Arenas vacías que hay que borrar en cuanto no quede nadie dentro.
    closing: Vec<String>,
    /// Partida en curso de cada arena abierta.
    runs: HashMap<String, Run>,
}

/// Una partida: el día que se juega y cómo va su oleada.
struct Run {
    creature: Creature,
    day: u8,
    /// Ticks desde que el jugador está en la arena.
    age: u32,
    spawned: bool,
    done: bool,
    /// Jefe del día 5, su próximo pisotón y, si está avisando, cuándo cae.
    boss: Option<EntityRef>,
    next_stomp: u32,
    windup_until: Option<u32>,
    /// Lluvia de huesos del jefe Esqueleto en curso: hasta qué tick dura.
    rain_until: Option<u32>,
    /// Salto de la Araña colosal: dónde va a caer, el vuelo en curso y hasta cuándo queda aturdida.
    aim: Option<[f64; 3]>,
    leap: Option<salto::Leap>,
    stun_until: Option<u32>,
    /// Telarañas que dejó un salto y el tick en el que se deshacen.
    webs: Vec<([i32; 3], u32)>,
    /// Día ganado: experiencia recibida y si era la primera vez (para la pantalla de victoria).
    won: Option<(u32, bool)>,
}

const ENEMY_TAG: &str = "mobs_arena:enemy";
/// Ticks de cuenta atrás antes de que aparezca la oleada.
/// Recetas del mod que se entregan al jugador.
const RECIPES: [&str; 7] = [
    "mobs_arena:carne_prensada",
    "mobs_arena:jugo_de_carne_podrida",
    "mobs_arena:libro_arenas",
    "mobs_arena:fragmento_de_medula",
    "mobs_arena:medula_osea",
    "mobs_arena:ovillo_de_seda",
    "mobs_arena:saco_de_huevos",
];
const BOOK_ITEM: &str = "mobs_arena:libro_arenas";
/// Marca en los datos del jugador: ya recibió el libro de las arenas en este mundo.
const BOOK_KEY: &str = "mobs_arena_book";
const CH_REQUEST: &str = "mobs_arena:request";
const CH_STATE: &str = "mobs_arena:state";
const CH_VICTORY: &str = "mobs_arena:victory";

/// Petición del cliente al servidor: `action` 0 = sincronizar el progreso,
/// 2 = seguir al día siguiente tras ganar, 3 = salir de la arena (tras ganar o abandonando).
#[derive(mod_api::PayloadCodec)]
struct Request {
    action: mod_api::VarInt,
    creature: mod_api::VarInt,
    day: mod_api::VarInt,
}

/// Respuesta del servidor: el progreso codificado y si el jugador está ahora en una arena.
#[derive(mod_api::PayloadCodec)]
struct State {
    progress: String,
    in_arena: bool,
}

static STATE_TOKEN: std::sync::OnceLock<mod_api::ToClient<State>> = std::sync::OnceLock::new();

/// Aviso del servidor: día ganado. El cliente lanza la celebración y la pantalla de victoria.
#[derive(mod_api::PayloadCodec)]
struct Victory {
    creature: mod_api::VarInt,
    day: mod_api::VarInt,
    xp: mod_api::VarInt,
    first: bool,
    progress: String,
}

static VICTORY_TOKEN: std::sync::OnceLock<mod_api::ToClient<Victory>> = std::sync::OnceLock::new();

/// Aviso del servidor: empieza la lluvia de huesos del jefe Esqueleto (para dibujarla).
#[derive(mod_api::PayloadCodec)]
struct Rain {
    ticks: mod_api::VarInt,
}

static RAIN_TOKEN: std::sync::OnceLock<mod_api::ToClient<Rain>> = std::sync::OnceLock::new();
const CH_RAIN: &str = "mobs_arena:rain";

/// Cliente: partícula de hueso y ticks que le quedan a la lluvia que está viendo.
static BONE_PARTICLE: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();
/// Hebra de seda: marca el suelo donde va a caer la Araña colosal.
static SILK_PARTICLE: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();
static RAIN_LEFT: Mutex<u32> = Mutex::new(0);

/// Huesos cayendo alrededor de la cámara mientras dura la lluvia del jefe.
fn draw_rain(host: &mut dyn mod_api::ClientHost) {
    let left = {
        let mut left = RAIN_LEFT.lock().unwrap_or_else(|e| e.into_inner());
        let now = *left;
        *left = left.saturating_sub(1);
        now
    };
    if left == 0 || !client_in_arena(host) {
        return;
    }
    let (Some(key), Some(cam)) = (BONE_PARTICLE.get(), host.camera()) else { return };
    // Generador sencillo: no hace falta calidad, solo que no se repita el dibujo.
    static SEED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0x2545_F491_4F6C_DD1D);
    let mut x = SEED.load(std::sync::atomic::Ordering::Relaxed);
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    for _ in 0..30 {
        let at = [
            cam.position[0] + (next() - 0.5) * 28.0,
            cam.position[1] + 8.0 + next() * 6.0,
            cam.position[2] + (next() - 0.5) * 28.0,
        ];
        let vel = [(next() - 0.5) * 0.05, -0.9 - next() * 0.4, (next() - 0.5) * 0.05];
        let _ = host.add_particle(&mod_api::ParticleOptions::simple(*key), at, vel);
    }
    SEED.store(x, std::sync::atomic::Ordering::Relaxed);
}

/// Ticks durante los que el cliente ignora avisos de victoria repetidos tras elegir.
const VICTORY_COOLDOWN: u32 = 60;

/// Lo que el cliente sabe del libro: pestaña, progreso recibido y aviso de cierre.
struct Screen {
    tab: book::Tab,
    /// Día seleccionado en la pestaña de la criatura.
    day: u8,
    progress: progress::Progress,
    known: bool,
    in_arena: bool,
    close: bool,
    sync: bool,
    /// Tamaño de la pantalla en píxeles de interfaz, tal como lo vio el último dibujo.
    size: [f32; 2],
    /// Día ganado pendiente de elegir seguir o salir, y ticks desde la victoria.
    victory: Option<victory::Won>,
    celebrate: u32,
    /// Ticks restantes en los que se ignoran avisos de victoria (tras elegir).
    ignore: u32,
}

static SCREEN: Mutex<Screen> = Mutex::new(Screen {
    tab: book::Tab::Inicio,
    day: 1,
    progress: progress::Progress::empty(),
    known: false,
    in_arena: false,
    close: false,
    sync: false,
    size: [427.0, 240.0],
    victory: None,
    celebrate: 0,
    ignore: 0,
});

fn with_screen<R>(f: impl FnOnce(&mut Screen) -> R) -> R {
    f(&mut SCREEN.lock().unwrap_or_else(|e| e.into_inner()))
}

/// El servidor atiende al libro y a la pantalla de victoria. Desde el libro no se entra a ninguna
/// arena: solo por los portales (ver [`check_portal_entries`]).
fn handle_request(req: Request, cx: &mut dyn mod_api::IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?;
    let host = cx.server_host().map_err(|e| format!("{e:?}"))?;
    let uuid = player.uuid();
    if let (2 | 3, Some(dim)) = (req.action.0, player.dimension(host).map(|d| d.to_string()).filter(|d| is_arena_level(d))) {
        let done = with_travel(|t| t.runs.get(&dim).filter(|r| r.done).map(|r| (r.creature, r.day)));
        match (req.action.0, done) {
            (2, Some((c, day))) if day < config::DAYS && load_progress(host, player).can_play(c.id(), day + 1) => {
                with_travel(|t| {
                    t.runs.remove(&dim);
                    t.closing.push(dim);
                });
                enter_arena(host, uuid, c, day + 1);
            }
            (3, done) => {
                leave_arena(host, player, dim);
                if done.is_none() {
                    let _ = player.tell(host, Text::literal("Has abandonado la arena. Puedes volver cuando quieras."));
                }
            }
            _ => {}
        }
    }
    let state = State {
        progress: load_progress(host, player).encode(),
        in_arena: in_arena(host, player) || with_travel(|t| t.entering.iter().any(|(u, ..)| *u == uuid)),
    };
    match STATE_TOKEN.get() {
        Some(token) => token.reply(cx, &state).map(drop).map_err(|e| format!("{e:?}")),
        None => Ok(()),
    }
}

/// El Trofeo Zombie es un bloque decorativo: al colocarlo mira hacia quien lo pone.
struct Trophy;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Trophy {
    fn state_for_placement(
        &self,
        level: &dyn mod_api::LevelHost,
        event: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<mod_api::BlockState>> {
        let facing = facing_toward_placer(placer_yaw(&event.context.source));
        level.state_with_property(event.state, "facing", facing).map(Some)
    }
}

/// Hacia dónde mira (yaw) quien coloca el bloque. Un dispensador no tiene yaw: cuenta el de su cara,
/// y el norte si apunta arriba o abajo (`DirectionalPlaceContext.getHorizontalDirection`).
fn placer_yaw(source: &mod_api::PlacementSource) -> f32 {
    match source {
        mod_api::PlacementSource::Player { yaw, .. } => *yaw,
        mod_api::PlacementSource::Directional { direction } => match direction {
            mod_api::Direction::South => 0.0,
            mod_api::Direction::West => 90.0,
            mod_api::Direction::East => 270.0,
            _ => 180.0,
        },
        _ => 180.0,
    }
}

/// Lado al que debe mirar el frente del trofeo para encararse con quien lo coloca (`yaw` de este).
fn facing_toward_placer(yaw: f32) -> &'static str {
    match (((yaw.rem_euclid(360.0) + 45.0) / 90.0) as u32) % 4 {
        0 => "north", // el jugador mira al sur
        1 => "east",  // mira al oeste
        2 => "south", // mira al norte
        _ => "west",  // mira al este
    }
}

/// El cubo de agua de la receta del jugo no deja un cubo vacío: el jugo sale ya en su cubo.
/// (Ninguna receta vanilla consume cubos de agua en la mesa de crafteo.)
struct WaterBucket;

#[mod_api::horizon_part]
impl ItemPart for WaterBucket {
    fn crafting_remainder(&self, _: &dyn mod_api::Host, event: &mut mod_api::CraftingRemainderEvent<'_>) {
        *event.remainder = None;
    }
}

/// Libro de las Arenas: al usarlo abre la interfaz propia (el cliente pide el progreso).
struct Book;

#[mod_api::horizon_part]
impl ItemPart for Book {
    fn use_item(&self, host: HostSide, _: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Client(host) = host {
            if host.mod_screen_open(MOD_ID) {
                with_screen(|s| s.sync = true);
            }
        }
        Some(InteractionResult::Success)
    }
}
const WAVE_DELAY: u32 = 100;

#[derive(Default)]
struct Mod;

static TRAVEL: Mutex<Option<Travel>> = Mutex::new(None);

fn with_travel<R>(f: impl FnOnce(&mut Travel) -> R) -> R {
    let mut guard = TRAVEL.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Travel::default))
}

/// Generador de las arenas: lee el día del id del nivel y escribe `arena::block_at`.
struct ArenaGenerator {
    keys: Vec<(&'static str, BlockKey)>,
}

impl ChunkGenerator for ArenaGenerator {
    fn build_terrain(&self, chunk: &mut dyn ChunkAccess) {
        let Some((creature, day)) = arena::parse_level(chunk.level()) else { return };
        let states: Vec<_> = self.keys.iter().map(|(n, k)| (*n, chunk.state(*k))).collect();
        let (cx, cz) = (chunk.pos().x * 16, chunk.pos().z * 16);
        for x in cx..cx + 16 {
            for z in cz..cz + 16 {
                // Solo la franja de la arena: bajo y sobre ella no hay nada.
                for y in (arena::FLOOR_Y - 6)..(arena::CEILING_Y + 1) {
                    if let Some(name) = arena::block_at(creature, day, x, y, z) {
                        if let Some((_, st)) = states.iter().find(|(n, _)| *n == name) {
                            chunk.set_block([x, y, z], *st);
                        }
                    }
                }
            }
        }
    }
}

/// Claves resueltas al registrar, para los hooks del cliente que se llaman miles de veces por tick.
struct JuiceKeys {
    block: BlockKey,
    bubble: mod_api::ParticleKey,
    vapor: mod_api::ParticleKey,
    /// Partículas de lava que el fluido base suelta y que el jugo no debe echar.
    lava: [mod_api::ParticleKey; 4],
}

static JUICE_KEYS: std::sync::OnceLock<JuiceKeys> = std::sync::OnceLock::new();

/// Celdas de jugo vistas hace poco por el cliente (para filtrar sus chispas de lava).
static JUICE_CELLS: Mutex<Vec<[i32; 3]>> = Mutex::new(Vec::new());
const JUICE_CELLS_MAX: usize = 1024;

/// Vertidos de jugo y médulas o sacos colocados pendientes de comprobar (el bloque se coloca después del aviso).
static POURS: Mutex<Vec<(u128, [i32; 3])>> = Mutex::new(Vec::new());

/// Bloque de la médula ósea, el «líquido» del altar del Esqueleto.
const MARROW_BLOCK: &str = "mobs_arena:medula_osea";
/// Bloque del saco de huevos, lo que llena el nido de la Araña.
const SACK_BLOCK: &str = "mobs_arena:saco_de_huevos";

/// Qué portal forma una celda: comprueba sus bloques con las claves del mundo.
struct Portals {
    juice: mod_api::BlockState,
    dirt: [BlockKey; 2],
    marrow: BlockKey,
    bone: BlockKey,
    sack: BlockKey,
    wool: BlockKey,
}

impl Portals {
    fn resolve(host: &dyn mod_api::Host) -> Option<Portals> {
        let juice = host.block_key(JUICE_BLOCK)?;
        Some(Portals {
            juice: host.block_states().states_of(juice).map(|r| r.first())?,
            dirt: [host.block_key("minecraft:dirt")?, host.block_key("minecraft:coarse_dirt")?],
            marrow: host.block_key(MARROW_BLOCK)?,
            bone: host.block_key("minecraft:bone_block")?,
            sack: host.block_key(SACK_BLOCK)?,
            wool: host.block_key("minecraft:white_wool")?,
        })
    }

    /// Criatura del portal completo al que pertenece `cell`, si lo hay.
    fn complete_at(&self, host: &dyn mod_api::Host, level: mod_api::LevelRef, cell: [i32; 3]) -> Option<Creature> {
        let block = |p| level.block_state(host, p);
        let state = block(cell)?;
        if state == self.juice {
            let wall = |p| block(p).is_some_and(|s| self.dirt.contains(&s.block()));
            portal::find_complete(cell, wall, |p| block(p) == Some(self.juice)).map(|_| Creature::Zombie)
        } else {
            let (fill, frame, creature) = [(self.marrow, self.bone, Creature::Skeleton), (self.sack, self.wool, Creature::Spider)]
                .into_iter()
                .find(|(fill, ..)| *fill == state.block())?;
            let is = |p, key| block(p).is_some_and(|s| s.block() == key);
            portal::find_complete(cell, |p| is(p, frame), |p| is(p, fill)).map(|_| creature)
        }
    }
}

/// Tras verter jugo o colocar médula o sacos: si con ello se completa un portal, se avisa de que está activo.
fn check_pours(host: &mut dyn ServerHost) {
    let pours = std::mem::take(&mut *POURS.lock().unwrap_or_else(|e| e.into_inner()));
    if pours.is_empty() {
        return;
    }
    let Some(portals) = Portals::resolve(host) else { return };
    for (uuid, pos) in pours {
        let Some(player) = host.player(uuid) else { continue };
        let Some(level) = player.level(host) else { continue };
        let text = match portals.complete_at(host, level, pos) {
            Some(Creature::Zombie) => "El estanque burbujea: el portal Zombie se ha activado. Métete en él.",
            Some(Creature::Skeleton) => "Los huesos crujen: el altar del Esqueleto se ha activado. Súbete a la médula.",
            Some(Creature::Spider) => "Los huevos se agitan: el nido de la Araña se ha activado. Súbete a los sacos.",
            None => continue,
        };
        let _ = player.tell(host, Text::literal(text));
    }
}

const PROGRESS_KEY: &str = "mobs_arena";

/// Lo único que Horizon pasa al jugador nuevo cuando muere es este subcompuesto.
const PERSISTED: &str = "PlayerPersisted";

/// Lee un dato del mod: el que sobrevive a la muerte o, si no, el suelto de las versiones <= 0.2.0.
fn read_kept(data: &Compound, key: &str) -> Option<Tag> {
    match data.get(&PERSISTED.into()) {
        Some(Tag::Compound(kept)) => kept.get(&key.into()).cloned(),
        _ => None,
    }
    .or_else(|| data.get(&key.into()).cloned())
}

/// Guarda un dato del mod donde sobrevive a la muerte, sin tocar lo que guarden otros mods.
fn write_kept(data: &mut Compound, key: &str, value: Tag) {
    let mut kept = match data.get(&PERSISTED.into()) {
        Some(Tag::Compound(kept)) => kept.clone(),
        _ => Compound::new(),
    };
    kept.insert(key.into(), value);
    data.insert(PERSISTED.into(), Tag::Compound(kept));
    data.remove(&key.into());
}

fn load_progress(host: &dyn mod_api::Host, player: PlayerRef) -> progress::Progress {
    let data = player.persistent_data(host).unwrap_or_default();
    match read_kept(&data, PROGRESS_KEY) {
        Some(Tag::String(text)) => progress::Progress::decode(&text.to_string_lossy()),
        _ => progress::Progress::default(),
    }
}
fn save_progress(host: &mut dyn ServerHost, player: PlayerRef, p: &progress::Progress) {
    let mut data = player.persistent_data(host).unwrap_or_default();
    write_kept(&mut data, PROGRESS_KEY, Tag::String(p.encode().as_str().into()));
    let _ = player.set_persistent_data(host, data);
}

/// Abre la arena del día para el jugador y lo deja en cola para teletransportarlo.
fn enter_arena(host: &mut dyn ServerHost, uuid: u128, creature: Creature, day: u8) {
    let run = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let id = arena::level_id(creature, day, uuid, run);
    let Some(player) = host.player(uuid) else { return };
    let seed = (uuid & 0xffff_ffff) as i64;
    let level = RuntimeLevel::new(arena_dimension(creature), RuntimeGenerator::Mod(ARENA_GENERATOR.into()), seed);
    match host.runtime_levels().open(&id, level) {
        Ok(_) | Err(mod_api::RuntimeLevelError::AlreadyOpen) => {}
        Err(e) => {
            let _ = player.tell(host, Text::literal(format!("No se pudo abrir la arena: {e:?}")));
            return;
        }
    }
    let here = EntityRef::from(player);
    if let (Some(pos), Some(dim)) = (here.position(host), player.dimension(host)) {
        with_travel(|t| { t.origin.entry(uuid).or_insert((dim.to_string(), pos)); });
    }
    with_travel(|t| {
        t.runs.insert(id.clone(), Run { creature, day, age: 0, spawned: false, done: false, boss: None, next_stomp: 0, windup_until: None, rain_until: None, aim: None, leap: None, stun_until: None, webs: Vec::new(), won: None });
        t.entering.push((uuid, id, 200));
    });
}

/// Jugadores que están dentro de un portal activo (para disparar solo al entrar) y cuántos ticks
/// seguidos llevan fuera de él.
static ON_PORTAL: Mutex<Vec<(u128, u32)>> = Mutex::new(Vec::new());
/// Ticks seguidos fuera del portal para que vuelva a funcionar: al salir de una arena se reaparece
/// encima, y mientras carga el terreno parece que no hay portal.
const PORTAL_REARM: u32 = 20;

/// Abre la arena a quien se meta en un portal activo; no vuelve a disparar hasta que salga.
fn check_portal_entries(host: &mut dyn ServerHost) {
    let Some(portals) = Portals::resolve(host) else { return };
    let mut enter = Vec::new();
    for player in host.players().server_players() {
        let uuid = player.uuid();
        let Some(dim) = player.dimension(host).map(|d| d.to_string()) else { continue };
        if is_arena_level(&dim) {
            continue;
        }
        let (Some(level), Some(pos)) = (player.level(host), EntityRef::from(player).position(host)) else { continue };
        let cell = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
        // Dentro del jugo (sus pies) o encima de la médula o los sacos (el bloque bajo los pies).
        let on = [cell, [cell[0], cell[1] - 1, cell[2]]].into_iter().find_map(|c| portals.complete_at(host, level, c));
        let loaded = level.block_state(host, cell).is_some();
        // El marcador solo se borra cuando el jugador, ya fuera de la arena, lleva un rato fuera del portal.
        let mut marked = ON_PORTAL.lock().unwrap_or_else(|e| e.into_inner());
        match on {
            Some(c) => match marked.iter_mut().find(|(u, _)| *u == uuid) {
                Some((_, off)) => *off = 0,
                None => {
                    marked.push((uuid, 0));
                    enter.push((uuid, c));
                }
            },
            None if loaded => marked.retain_mut(|(u, off)| {
                *off += u32::from(*u == uuid);
                *off < PORTAL_REARM
            }),
            None => {}
        }
    }
    for (uuid, creature) in enter {
        let Some(p) = host.player(uuid) else { continue };
        let progress = load_progress(host, p);
        if !progress.is_unlocked(creature.id()) {
            let boss = creature.previous().map(Creature::to_boss).unwrap_or_default();
            let _ = p.tell(host, Text::literal(format!("El portal no responde: antes tienes que derrotar {boss}.")));
            continue;
        }
        let day = progress.next_day(creature.id()).unwrap_or(config::DAYS);
        enter_arena(host, uuid, creature, day);
    }
}

fn entity_in_arena(host: &dyn mod_api::Host, id: u32) -> bool {
    host.entity(id)
        .and_then(|e| e.level(host))
        .and_then(|l| l.dimension().id(host))
        .is_some_and(|d| is_arena_level(&d))
}

fn client_in_arena(host: &dyn mod_api::ClientHost) -> bool {
    host.camera().is_some_and(|c| is_arena_level(&c.dimension))
}

fn in_arena(host: &dyn mod_api::Host, player: PlayerRef) -> bool {
    player.dimension(host).is_some_and(|d| is_arena_level(&d.to_string()))
}

/// Crea un objeto de equipo con sus encantamientos; si el componente no se acepta, lo da sin encantar.
fn make_stack(host: &dyn mod_api::Host, piece: &equipment::Piece) -> Option<ItemStack> {
    let mut stack = Tag::compound([("id", Tag::String(piece.item.as_str().into())), ("count", Tag::Int(1))]);
    let levels: Vec<(&str, Tag)> = piece.enchants.iter().map(|(n, l)| (*n, Tag::Int(i32::from(*l)))).collect();
    if let (Tag::Compound(map), false) = (&mut stack, levels.is_empty()) {
        map.insert("components".into(), Tag::compound([("minecraft:enchantments", Tag::compound(levels))]));
    }
    let Tag::Compound(plain) = &stack else { return None };
    ItemStack::from_nbt(host, plain).or_else(|| {
        let bare = Tag::compound([("id", Tag::String(piece.item.as_str().into())), ("count", Tag::Int(1))]);
        let Tag::Compound(bare) = bare else { return None };
        ItemStack::from_nbt(host, &bare)
    })
}

/// Texto de vida «actual/máx» que el cliente lee del nombre sincronizado para dibujar la barra.
/// Pide algo al servidor desde el libro (ver [`Request`]).
fn send_request(host: &dyn mod_api::ClientHost, action: i32, creature: Creature, day: i32) {
    let req = Request { action: mod_api::VarInt(action), creature: mod_api::VarInt(creature.index()), day: mod_api::VarInt(day) };
    if let Ok(bytes) = mod_api::encode_payload(&req, 64) {
        let _ = host.queue_payload_to_server(&mod_api::PayloadId(CH_REQUEST.into()), mod_api::PayloadBytes(bytes));
    }
}

/// Celebración en el cliente: fuegos artificiales y sonido al ganar y, pasado un momento,
/// la pantalla de victoria, que se reabre si algo la cierra hasta que se elija.
fn celebrate(host: &mut dyn mod_api::ClientHost) {
    let state = with_screen(|s| {
        s.ignore = s.ignore.saturating_sub(1);
        let t = s.celebrate;
        s.victory.map(|w| {
            s.celebrate = s.celebrate.saturating_add(1);
            (w, t)
        })
    });
    let Some((_, tick)) = state else { return };
    if !client_in_arena(host) {
        // Ya fuera de la arena (salida, muerte...): no queda nada que elegir.
        with_screen(|s| s.victory = None);
        if host.mod_screen() == Some(MOD_ID) {
            host.mod_screen_close(MOD_ID);
        }
        return;
    }
    if tick == 0 {
        if host.mod_screen() == Some(MOD_ID) {
            host.mod_screen_close(MOD_ID);
        }
        let _ = host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.toast.challenge_complete"), 0);
    }
    const SHOTS: [(u32, [f64; 3]); 5] = [(2, [3.0, 7.0, -4.0]), (10, [-4.0, 8.0, -3.0]), (18, [1.0, 9.0, 5.0]), (28, [-2.0, 7.5, 4.0]), (38, [4.5, 8.5, 1.0])];
    if let (Some(cam), Some((i, (_, off)))) = (host.camera(), SHOTS.iter().enumerate().find(|(_, (t, _))| *t == tick)) {
        let colors: [&[u32]; 3] = [&[0x4c_d0_3a, 0x9b_f0_6a], &[0xf0_c8_50, 0xff_f0_a0], &[0xc0_30_30, 0xf0_80_40]];
        let shape = match i % 3 {
            0 => mod_api::FireworkShape::LargeBall,
            1 => mod_api::FireworkShape::Star,
            _ => mod_api::FireworkShape::Burst,
        };
        let request = mod_api::FireworksRequest {
            at: [cam.position[0] + off[0], cam.position[1] + off[1], cam.position[2] + off[2]],
            velocity: [0.0; 3],
            explosions: vec![mod_api::FireworkExplosion {
                shape,
                colors: colors[i % 3].to_vec(),
                fade_colors: vec![0xff_ff_ff],
                trail: true,
                twinkle: i % 2 == 0,
            }],
            audible: true,
        };
        let _ = host.create_fireworks(&request);
    }
    if tick >= victory::CELEBRATION_TICKS && host.mod_screen() != Some(MOD_ID) {
        let _ = host.mod_screen_open(MOD_ID);
    }
}

/// Mundo cuyas arenas abandonadas ya se limpiaron en esta sesión.
static CLEANED: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// Borra las carpetas de arenas que quedaron en disco (cierre del juego, fallo...): ninguna
/// partida sobrevive a un reinicio, así que no pueden volver a usarse.
fn clean_abandoned_arenas(host: &mut dyn ServerHost) {
    let Some(world) = host.world_dir() else { return };
    {
        let mut last = CLEANED.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&world) {
            return;
        }
        *last = Some(world.clone());
    }
    let Ok(entries) = std::fs::read_dir(world.join("dimensions").join(MOD_ID)) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !arena::is_arena_folder(&name) {
            continue;
        }
        let id = format!("{MOD_ID}:{name}");
        if !host.runtime_levels().is_open(&id) {
            let _ = host.runtime_levels().delete(&id);
        }
    }
}

fn bar_text(health: f32, max: f32) -> Text {
    Text::literal(format!("{health:.1}/{max:.1}"))
}

/// Id de la barra de jefe de una arena.
fn boss_bar_id(dim: &str) -> String {
    let clean: String = dim.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    format!("mobs_arena:boss_{clean}")
}

/// Quita la barra de jefe de la arena, si existe.
fn remove_boss_bar(host: &mut dyn ServerHost, dim: &str) {
    if let Some(bar) = host.boss_bar(&boss_bar_id(dim)) {
        for p in bar.players(host).unwrap_or_default() {
            let _ = bar.remove_player(host, p);
        }
        let _ = bar.remove(host);
    }
}

/// Quita toda barra de jefe cuya arena ya no tiene a su jugador dentro (salida, muerte, desconexión).
fn sweep_boss_bars(host: &mut dyn ServerHost) {
    let live: Vec<String> = host
        .players()
        .server_players()
        .into_iter()
        .filter_map(|p| p.dimension(host).map(|d| boss_bar_id(&d.to_string())))
        .collect();
    for bar in host.boss_bars() {
        let Some(id) = bar.id(host) else { continue };
        if id.starts_with("mobs_arena:boss_") && !live.contains(&id) {
            for p in bar.players(host).unwrap_or_default() {
                let _ = bar.remove_player(host, p);
            }
            let _ = bar.remove(host);
        }
    }
}

/// Daño de las flechas de cada esqueleto arquero del desafío (id de entidad → daño).
static ARROW_DAMAGE: Mutex<Option<HashMap<i32, f32>>> = Mutex::new(None);

fn with_arrows<R>(f: impl FnOnce(&mut HashMap<i32, f32>) -> R) -> R {
    f(ARROW_DAMAGE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// Quita de encima de un enemigo a quien lo monte: no forma parte de la oleada.
fn drop_riders(host: &mut dyn ServerHost, e: EntityRef) {
    for rider in e.passengers(host).unwrap_or_default() {
        let _ = rider.discard(host);
    }
}

/// Crea los enemigos de la oleada del día alrededor de sus puntos de aparición.
fn spawn_wave(host: &mut dyn ServerHost, player: PlayerRef, arena_level: &str, creature: Creature, day: u8) {
    let Some(level) = player.level(host) else { return };
    let spec = creature.spec();
    let stats = spec.stats(day);
    let target = LivingRef::new(EntityRef::from(player));
    let y = f64::from(arena::FLOOR_Y + 1);
    let boss_day = day == config::DAYS;
    let mut index = 0u32;
    with_arrows(|m| {
        if m.len() > 4096 {
            m.clear();
        }
    });
    for side in wave::plan(&spec, day) {
        for i in 0..side.total {
            index += 1;
            let [x, z] = wave::spot(side.point, index, creature == Creature::Spider);
            let pos = [x, y, z];
            let special = i < side.special;
            let poisonous = special && spec.special == config::Special::Poisonous;
            let kind = if poisonous { creature.entities()[1] } else { creature.entity() };
            let Some(e) = level.spawn_mob(host, kind, pos, SpawnReason::Triggered) else { continue };
            let living = LivingRef::new(e);
            let health = if poisonous { stats.health * config::CAVE_SPIDER_HEALTH } else { stats.health };
            if creature == Creature::Spider {
                // Ni jinetes ni los efectos al azar con los que nacen algunas en difícil.
                drop_riders(host, e);
                let _ = living.remove_all_effects(host);
            }
            for (attr, value) in [
                ("minecraft:max_health", f64::from(health)),
                ("minecraft:attack_damage", f64::from(stats.damage)),
                ("minecraft:scale", f64::from(stats.scale)),
                ("minecraft:follow_range", 64.0),
                // Ni refuerzos ni enemigos extra: solo existen los de la oleada.
                ("minecraft:spawn_reinforcements", 0.0),
            ] {
                let _ = living.set_attribute_base(host, attr, value);
            }
            let _ = living.set_health(host, health);
            for slot in mod_api::EquipmentSlot::ALL {
                let _ = living.set_equipment(host, slot, None);
            }
            let seed = u64::from(index) ^ ((arena_level.len() as u64) << 32) ^ (pos[0].to_bits() >> 7);
            // Esqueletos: la mitad con arco y la otra mitad con espada de hueso.
            let archer = creature == Creature::Skeleton && !boss_day && index % 2 == 0;
            let loadout = match (creature, day) {
                (_, d) if d == config::DAYS => None,
                (Creature::Zombie, 4) => Some(equipment::roll(seed)),
                (Creature::Zombie, _) => None,
                (Creature::Skeleton, 4) => Some(equipment::roll_skeleton(seed, archer)),
                (Creature::Spider, _) => None,
                (Creature::Skeleton, _) => Some(equipment::Loadout { weapon: Some(equipment::skeleton_weapon(archer)), ..Default::default() }),
            };
            if creature == Creature::Spider && day == 4 {
                for name in equipment::roll_spider_effects(seed) {
                    if let Some(key) = host.effect_key(name) {
                        let _ = living.add_effect(host, &ActiveEffect::new(key, -1, 0, false, true, true));
                    }
                }
            }
            if let Some(loadout) = loadout {
                if let Some(weapon) = loadout.weapon.as_ref() {
                    if archer {
                        let dmg = stats.damage * equipment::power_bonus(weapon);
                        with_arrows(|m| m.insert(e.id() as i32, dmg));
                    }
                    if let Some(stack) = make_stack(host, weapon) {
                        let _ = living.set_equipment(host, mod_api::EquipmentSlot::MainHand, Some(stack));
                    }
                }
                let slots = [
                    mod_api::EquipmentSlot::Feet,
                    mod_api::EquipmentSlot::Legs,
                    mod_api::EquipmentSlot::Chest,
                    mod_api::EquipmentSlot::Head,
                ];
                for (slot, piece) in slots.into_iter().zip(loadout.armor.iter()) {
                    if let Some(stack) = piece.as_ref().and_then(|p| make_stack(host, p)) {
                        let _ = living.set_equipment(host, slot, Some(stack));
                    }
                }
            }
            if boss_day {
                with_travel(|t| t.runs.get_mut(arena_level).map(|r| r.boss = Some(e)));
                // El jefe Esqueleto empuña un hueso gigante (solo aspecto: su daño es el del jefe).
                if creature == Creature::Skeleton {
                    let bone = equipment::Piece { item: equipment::GIANT_BONE.to_owned(), enchants: Vec::new() };
                    if let Some(stack) = make_stack(host, &bone) {
                        let _ = living.set_equipment(host, mod_api::EquipmentSlot::MainHand, Some(stack));
                    }
                }
                let mut title = Text::literal(creature.boss_name());
                title.style.color = Some("dark_red".into());
                let _ = e.set_custom_name(host, Some(title));
                remove_boss_bar(host, arena_level);
                if let Ok(Some(bar)) = host.create_boss_bar(&boss_bar_id(arena_level), Text::literal(creature.boss_name())) {
                    let color = match creature {
                        Creature::Zombie => mod_api::BossBarColor::Red,
                        Creature::Skeleton => mod_api::BossBarColor::White,
                        Creature::Spider => mod_api::BossBarColor::Purple,
                    };
                    let _ = bar.set_color(host, color);
                    let _ = bar.set_overlay(host, mod_api::BossBarOverlay::Progress);
                    let _ = bar.set_max(host, stats.health.ceil() as i32);
                    let _ = bar.set_value(host, stats.health.ceil() as i32);
                    let _ = bar.add_player(host, player);
                }
            }
            let mob = MobRef::new(e);
            if special && spec.special == config::Special::Babies {
                let _ = mob.set_baby(host, true);
            }
            let _ = mob.set_persistence_required(host);
            let _ = mob.set_target(host, Some(target));
            let _ = e.add_tag(host, ENEMY_TAG);
            if !boss_day {
                let _ = e.set_custom_name(host, Some(bar_text(health, health)));
            }
            let _ = e.set_custom_name_visible(host, true);
        }
    }
    let _ = player.tell(host, Text::literal(format!("Día {day}: ¡{} enemigos!", spec.enemy_count(day))));
}

/// Enemigos vivos del desafío en el nivel; de paso refresca sus barras de vida. Con `chase`, quien
/// haya perdido el objetivo vuelve a ir a por él: las arañas se calman solas donde hay luz.
fn refresh_enemies(host: &mut dyn ServerHost, level: mod_api::LevelRef, boss_id: Option<String>, chase: Option<LivingRef>) -> usize {
    let Some(all) = level.all_entities(host) else { return 0 };
    let mut alive = 0;
    for e in all {
        if !e.tags(host).is_some_and(|t| t.iter().any(|t| t == ENEMY_TAG)) {
            continue;
        }
        let living = LivingRef::new(e);
        let (Some(hp), Some(max)) = (living.health(host), living.max_health(host)) else { continue };
        if hp > 0.0 && living.alive(host).unwrap_or(false) {
            alive += 1;
            if let Some(prey) = chase {
                let mob = MobRef::new(e);
                if mob.target(host).is_none() {
                    let _ = mob.set_target(host, Some(prey));
                }
            }
            if boss_id.is_some() {
                if let Some(bar) = host.boss_bar(boss_id.as_deref().unwrap_or_default()) {
                    let _ = bar.set_value(host, hp.ceil() as i32);
                }
            } else {
                let _ = e.set_custom_name(host, Some(bar_text(hp, max)));
            }
        }
    }
    alive
}

/// Avanza la partida de cada jugador que está en una arena: aparición, barras y fin de día.
fn run_waves(host: &mut dyn ServerHost) {
    for player in host.players().server_players() {
        let Some(dim) = player.dimension(host).map(|d| d.to_string()) else { continue };
        let Some(level) = player.level(host) else { continue };
        let Some((creature, day, age, spawned, done)) = with_travel(|t| {
            t.runs.get_mut(&dim).map(|r| {
                r.age += 1;
                (r.creature, r.day, r.age, r.spawned, r.done)
            })
        }) else { continue };
        clear_webs(host, &dim, level, age, done);
        if !spawned && age >= WAVE_DELAY {
            with_travel(|t| t.runs.get_mut(&dim).map(|r| r.spawned = true));
            spawn_wave(host, player, &dim, creature, day);
        } else if spawned && !done {
            if day == config::DAYS {
                match creature {
                    Creature::Zombie => boss_stomp(host, &dim, level, age),
                    Creature::Skeleton => bone_rain(host, &dim, level, age),
                    Creature::Spider => spider_leap(host, &dim, level, age),
                }
            }
            if age % 5 == 0 {
                // En pleno salto o aturdida, la Araña colosal no persigue a nadie.
                let busy = with_travel(|t| t.runs.get(&dim).is_some_and(|r| r.leap.is_some() || r.stun_until.is_some()));
                let chase = (creature == Creature::Spider && !busy).then(|| LivingRef::new(EntityRef::from(player)));
                let alive = refresh_enemies(host, level, (day == config::DAYS).then(|| boss_bar_id(&dim)), chase);
                if alive == 0 {
                    finish_day(host, player, &dim, creature, day);
                }
            }
        } else if done && age % 40 == 0 {
            // Hasta que elija, se repite el aviso (por si el cliente lo perdió o se reconectó).
            if let Some((xp, first)) = with_travel(|t| t.runs.get(&dim).and_then(|r| r.won)) {
                send_victory(host, player, creature, day, xp, first);
            }
        }
    }
}

/// Pisotón de ultratumba: cada 12-16 s, tras un aviso de sonido y brillo, daña y empuja en 5 bloques.
fn boss_stomp(host: &mut dyn ServerHost, dim: &str, level: mod_api::LevelRef, age: u32) {
    let Some((boss, next, windup)) = with_travel(|t| t.runs.get(dim).and_then(|r| r.boss.map(|b| (b, r.next_stomp, r.windup_until)))) else { return };
    let Some(pos) = boss.position(host) else { return };
    if next == 0 {
        let wait = 240 + (u64::from(age).wrapping_mul(2_654_435_761) % 81) as u32;
        with_travel(|t| t.runs.get_mut(dim).map(|r| r.next_stomp = age + wait));
        return;
    }
    match windup {
        None if age >= next => {
            // Señal previa: rugido y brillo durante 1,5 s.
            let _ = level.play_sound(host, "minecraft:entity.ravager.roar", pos, mod_api::SoundSource::Hostile, 3.0, 0.6);
            if let Some(glow) = host.effect_key("minecraft:glowing") {
                let _ = LivingRef::new(boss).add_effect(host, &ActiveEffect::new(glow, 30, 0, false, true, false));
            }
            with_travel(|t| t.runs.get_mut(dim).map(|r| r.windup_until = Some(age + 30)));
        }
        Some(at) if age >= at => {
            let _ = level.play_sound(host, "minecraft:entity.generic.explode", pos, mod_api::SoundSource::Hostile, 3.0, 0.5);
            let slow = host.effect_key("minecraft:slowness");
            for player in host.players().server_players() {
                if player.dimension(host).map(|d| d.to_string()).as_deref() != Some(dim) {
                    continue;
                }
                let Some(pp) = EntityRef::from(player).position(host) else { continue };
                let (dx, dz) = (pp[0] - pos[0], pp[2] - pos[2]);
                let dist = (dx * dx + dz * dz).sqrt();
                if dist > config::STOMP_RADIUS {
                    continue;
                }
                let p = EntityRef::from(player);
                let _ = p.hurt(host, "minecraft:mob_attack", config::STOMP_DAMAGE, Some(boss), Some(boss));
                let norm = dist.max(0.1);
                let _ = p.push(host, [dx / norm * 1.4, 0.6, dz / norm * 1.4]);
                if let Some(slow) = slow {
                    let ticks = (config::STOMP_SLOWNESS_SECS * 20) as i32;
                    let _ = LivingRef::new(p).add_effect(host, &ActiveEffect::new(slow, ticks, 0, false, true, true));
                }
            }
            let wait = 240 + (u64::from(age).wrapping_mul(40_503) % 81) as u32;
            with_travel(|t| t.runs.get_mut(dim).map(|r| {
                r.windup_until = None;
                r.next_stomp = age + wait;
            }));
        }
        _ => {}
    }
}

/// Coloca las telarañas de un salto en las celdas libres a ras de suelo y las apunta para quitarlas.
fn place_webs(host: &mut dyn ServerHost, dim: &str, level: mod_api::LevelRef, cells: Vec<[i32; 2]>, until: u32) {
    let (Some(air), Some(web)) = (host.block_key("minecraft:air"), host.block_key("minecraft:cobweb")) else { return };
    let Some(web) = host.block_states().states_of(web).map(|r| r.first()) else { return };
    let mut placed = Vec::new();
    for [x, z] in cells {
        let pos = [x, arena::FLOOR_Y + 1, z];
        if level.block_state(host, pos).is_some_and(|s| s.block() == air)
            && matches!(level.set_block(host, pos, web, WEB_FLAGS), Ok(true))
        {
            placed.push((pos, until));
        }
    }
    with_travel(|t| t.runs.get_mut(dim).map(|r| r.webs.extend(placed)));
}

/// Deshace las telarañas de los saltos que ya han cumplido su tiempo, o todas con `all`.
fn clear_webs(host: &mut dyn ServerHost, dim: &str, level: mod_api::LevelRef, age: u32, all: bool) {
    let old: Vec<[i32; 3]> = with_travel(|t| {
        t.runs.get_mut(dim).map_or_else(Vec::new, |r| r.webs.extract_if(.., |(_, until)| all || age >= *until).map(|(p, _)| p).collect())
    });
    if old.is_empty() {
        return;
    }
    let (Some(air), Some(web)) = (host.block_key("minecraft:air"), host.block_key("minecraft:cobweb")) else { return };
    let Some(air) = host.block_states().states_of(air).map(|r| r.first()) else { return };
    for pos in old {
        if level.block_state(host, pos).is_some_and(|s| s.block() == web) {
            let _ = level.set_block(host, pos, air, WEB_FLAGS);
        }
    }
}

const WEB_FLAGS: mod_api::BlockUpdateFlags = mod_api::BlockUpdateFlags::CLIENTS;

/// Salto de la tejedora: cada 12-16 s marca el suelo donde está el jugador y 1,5 s después salta
/// ahí. Al caer daña a quien siga en el círculo, lo llena de telarañas y queda aturdida 1,5 s.
fn spider_leap(host: &mut dyn ServerHost, dim: &str, level: mod_api::LevelRef, age: u32) {
    let Some((boss, next, windup, aim, leap, stun)) = with_travel(|t| {
        t.runs.get(dim).and_then(|r| r.boss.map(|b| (b, r.next_stomp, r.windup_until, r.aim, r.leap, r.stun_until)))
    }) else { return };
    let Some(pos) = boss.position(host) else { return };
    let update = |f: &dyn Fn(&mut Run)| with_travel(|t| t.runs.get_mut(dim).map(f));
    let wait = |salt: u64| 240 + (u64::from(age).wrapping_mul(salt) % 81) as u32;
    if next == 0 {
        update(&|r| r.next_stomp = age + wait(2_654_435_761));
        return;
    }
    if let Some(until) = stun {
        if age >= until {
            let _ = MobRef::new(boss).set_no_ai(host, false);
            update(&|r| {
                r.stun_until = None;
                r.next_stomp = age + wait(40_503);
            });
        }
        return;
    }
    let players: Vec<EntityRef> = host
        .players()
        .server_players()
        .into_iter()
        .filter(|p| p.dimension(host).map(|d| d.to_string()).as_deref() == Some(dim))
        .map(EntityRef::from)
        .collect();
    if let Some(leap) = leap {
        let _ = boss.set_fall_distance(host, 0.0);
        let t = age.saturating_sub(leap.start);
        if t < salto::FLIGHT {
            let _ = boss.set_velocity(host, leap.velocity(pos, t));
            return;
        }
        // Impacto: donde haya caído de verdad, por si algo la frenó.
        let _ = boss.set_velocity(host, [0.0; 3]);
        let center = [pos[0], f64::from(arena::FLOOR_Y + 1), pos[2]];
        let _ = level.play_sound(host, "minecraft:entity.generic.explode", center, mod_api::SoundSource::Hostile, 2.5, 0.6);
        let _ = level.play_sound(host, "minecraft:block.cobweb.place", center, mod_api::SoundSource::Hostile, 3.0, 0.6);
        let mut cells = salto::web_cells(center, age);
        for p in players {
            let Some(pp) = p.position(host).filter(|pp| salto::hits(center, *pp)) else { continue };
            let _ = p.hurt(host, "minecraft:mob_attack", salto::DAMAGE, Some(boss), Some(boss));
            cells.push([pp[0].floor() as i32, pp[2].floor() as i32]);
        }
        place_webs(host, dim, level, cells, age + salto::WEB_TICKS);
        let _ = MobRef::new(boss).set_no_ai(host, true);
        update(&|r| {
            r.leap = None;
            r.stun_until = Some(age + salto::STUN);
        });
        return;
    }
    match (windup, aim) {
        (Some(at), Some(aim)) if age >= at => {
            let _ = level.play_sound(host, "minecraft:entity.ravager.roar", pos, mod_api::SoundSource::Hostile, 3.0, 1.5);
            let _ = MobRef::new(boss).set_target(host, None);
            let leap = salto::Leap { from: pos, to: aim, start: age };
            let _ = boss.set_velocity(host, leap.velocity(pos, 0));
            update(&|r| {
                r.windup_until = None;
                r.aim = None;
                r.leap = Some(leap);
            });
        }
        (Some(_), Some(aim)) => {
            if let (Some(silk), 0) = (SILK_PARTICLE.get(), age % 2) {
                let silk = mod_api::ParticleOptions::simple(*silk);
                for at in salto::ring(aim) {
                    let _ = level.send_particles(host, &silk, None, at, [0.05, 0.05, 0.05], 0.0, 1);
                }
            }
        }
        _ if age >= next => {
            let near = |p: [f64; 3]| (p[0] - pos[0]).powi(2) + (p[2] - pos[2]).powi(2);
            let Some(prey) = players.iter().filter_map(|p| p.position(host)).min_by(|a, b| near(*a).total_cmp(&near(*b))) else { return };
            let _ = level.play_sound(host, "minecraft:entity.spider.ambient", pos, mod_api::SoundSource::Hostile, 3.0, 0.4);
            let living = LivingRef::new(boss);
            for (effect, level) in [("minecraft:glowing", 0), ("minecraft:slowness", 5)] {
                if let Some(key) = host.effect_key(effect) {
                    let _ = living.add_effect(host, &ActiveEffect::new(key, salto::WINDUP as i32, level, false, true, false));
                }
            }
            let mut warn = Text::literal("¡La Araña colosal va a saltar! ¡Sal del círculo!");
            warn.style.color = Some("red".into());
            for p in host.players().server_players() {
                if p.dimension(host).map(|d| d.to_string()).as_deref() == Some(dim) {
                    let _ = p.action_bar(host, warn.clone());
                }
            }
            let aim = salto::landing(pos, prey, f64::from(arena::FLOOR_Y + 1));
            update(&|r| {
                r.aim = Some(aim);
                r.windup_until = Some(age + salto::WINDUP);
            });
        }
        _ => {}
    }
}

/// Duración de la lluvia de huesos, daño por impacto y cada cuántos ticks golpea.
const RAIN_TICKS: u32 = 60;
const RAIN_DAMAGE: f32 = 2.0;
const RAIN_EVERY: u32 = 10;

/// ¿Tiene `player` techo encima (algún bloque entre su cabeza y el techo invisible)?
fn under_cover(host: &dyn mod_api::Host, level: mod_api::LevelRef, pos: [f64; 3], air: BlockKey) -> bool {
    let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
    let from = pos[1].floor() as i32 + 2;
    (from..arena::CEILING_Y).any(|y| level.block_state(host, [x, y, z]).is_some_and(|s| s.block() != air))
}

/// Lluvia de huesos: cada 12-16 s el jefe ruge y alza el hueso; 1,5 s después llueven huesos
/// sobre toda la arena durante 3 s. No se esquiva: solo protege estar bajo techo.
fn bone_rain(host: &mut dyn ServerHost, dim: &str, level: mod_api::LevelRef, age: u32) {
    let Some((boss, next, windup, rain)) =
        with_travel(|t| t.runs.get(dim).and_then(|r| r.boss.map(|b| (b, r.next_stomp, r.windup_until, r.rain_until))))
    else { return };
    let Some(pos) = boss.position(host) else { return };
    let players: Vec<PlayerRef> = host
        .players()
        .server_players()
        .into_iter()
        .filter(|p| p.dimension(host).map(|d| d.to_string()).as_deref() == Some(dim))
        .collect();
    if next == 0 {
        let wait = 240 + (u64::from(age).wrapping_mul(2_654_435_761) % 81) as u32;
        with_travel(|t| t.runs.get_mut(dim).map(|r| r.next_stomp = age + wait));
        return;
    }
    if let Some(until) = rain {
        if age >= until {
            let wait = 240 + (u64::from(age).wrapping_mul(40_503) % 81) as u32;
            with_travel(|t| t.runs.get_mut(dim).map(|r| {
                r.rain_until = None;
                r.next_stomp = age + wait;
            }));
            return;
        }
        if age % RAIN_EVERY == 0 {
            let Some(air) = host.block_key("minecraft:air") else { return };
            for p in players {
                let Some(pp) = EntityRef::from(p).position(host) else { continue };
                if !under_cover(host, level, pp, air) {
                    let _ = EntityRef::from(p).hurt(host, "minecraft:mob_attack", RAIN_DAMAGE, Some(boss), Some(boss));
                    let _ = level.play_sound(host, "minecraft:block.bone_block.break", pp, mod_api::SoundSource::Hostile, 1.0, 0.8);
                }
            }
        }
        return;
    }
    match windup {
        None if age >= next => {
            let _ = level.play_sound(host, "minecraft:entity.wither_skeleton.ambient", pos, mod_api::SoundSource::Hostile, 3.0, 0.5);
            if let Some(glow) = host.effect_key("minecraft:glowing") {
                let _ = LivingRef::new(boss).add_effect(host, &ActiveEffect::new(glow, 30, 0, false, true, false));
            }
            let mut warn = Text::literal("¡Lluvia de huesos! ¡Ponte a cubierto!");
            warn.style.color = Some("red".into());
            for p in &players {
                let _ = p.action_bar(host, warn.clone());
            }
            with_travel(|t| t.runs.get_mut(dim).map(|r| r.windup_until = Some(age + 30)));
        }
        Some(at) if age >= at => {
            let _ = level.play_sound(host, "minecraft:entity.skeleton.shoot", pos, mod_api::SoundSource::Hostile, 3.0, 0.4);
            if let Some(token) = RAIN_TOKEN.get() {
                for p in players {
                    let _ = token.send(host, p, &Rain { ticks: mod_api::VarInt(RAIN_TICKS as i32) });
                }
            }
            with_travel(|t| t.runs.get_mut(dim).map(|r| {
                r.windup_until = None;
                r.rain_until = Some(age + RAIN_TICKS);
            }));
        }
        _ => {}
    }
}

/// Acerca al jugador las esferas de experiencia que quedan sueltas: la arena se borra al salir.
fn gather_experience(host: &mut dyn ServerHost, player: PlayerRef, dim: &str) {
    let Some(pos) = EntityRef::from(player).position(host) else { return };
    let r = 128.0;
    for orb in host.experience_orbs(dim, [-r, f64::from(arena::MIN_Y), -r], [r, f64::from(arena::CEILING_Y), r]) {
        if let Some(e) = host.entity(orb.id) {
            let _ = e.teleport_to(host, pos, None);
        }
    }
}

/// Día superado: guarda el progreso, da las recompensas y avisa al cliente de la victoria.
fn finish_day(host: &mut dyn ServerHost, player: PlayerRef, dim: &str, creature: Creature, day: u8) {
    remove_boss_bar(host, dim);
    gather_experience(host, player, dim);
    let mut p = load_progress(host, player);
    let first = p.creature(creature.id()).days_completed < day;
    let completed = p.complete_day(creature.id(), day);
    save_progress(host, player, &p);
    let mut xp = 0;
    if day == config::DAYS {
        xp = config::boss_xp(creature.id(), completed);
        let _ = player.give_experience_points(host, xp);
        if completed {
            give_trophy(host, player, creature);
        }
    }
    with_travel(|t| {
        t.runs.get_mut(dim).map(|r| {
            r.done = true;
            r.won = Some((xp, first));
        })
    });
    send_victory(host, player, creature, day, xp, first);
}

/// Manda (o repite) al cliente el aviso de victoria con el progreso actualizado.
fn send_victory(host: &mut dyn ServerHost, player: PlayerRef, creature: Creature, day: u8, xp: u32, first: bool) {
    let Some(token) = VICTORY_TOKEN.get() else { return };
    let value = Victory {
        creature: mod_api::VarInt(creature.index()),
        day: mod_api::VarInt(i32::from(day)),
        xp: mod_api::VarInt(xp as i32),
        first,
        progress: load_progress(host, player).encode(),
    };
    let _ = token.send(host, player, &value);
}

/// Entrega el trofeo de la criatura y avisa del desbloqueo de la siguiente.
fn give_trophy(host: &mut dyn ServerHost, player: PlayerRef, creature: Creature) {
    let piece = equipment::Piece { item: creature.trophy().to_owned(), enchants: Vec::new() };
    if let Some(stack) = make_stack(host, &piece) {
        let _ = player.give_stack(host, stack);
    }
    let (name, title) = (creature.name(), creature.completed());
    let text = match progress::Progress::next_creature(creature.id()).and_then(Creature::from_id) {
        Some(next) => format!("¡{title}! Recibes el Trofeo {name} y se desbloquea: {}.", next.name()),
        None => format!("¡{title}! Recibes el Trofeo {name}. Pronto llegarán más criaturas."),
    };
    let _ = player.tell(host, Text::literal(text));
}

/// Saca al jugador de su arena, lo devuelve a donde estaba y marca la arena para borrarla.
fn leave_arena(host: &mut dyn ServerHost, player: mod_api::PlayerRef, arena_level: String) {
    let uuid = player.uuid();
    let origin = with_travel(|t| t.origin.remove(&uuid));
    let known = origin.is_some();
    // Sin origen guardado (p. ej. el juego se cerró dentro de la arena): a su punto de
    // reaparición, o al centro del mundo con caída lenta.
    let (target, back) = origin.unwrap_or_else(|| match player.respawn_config(host).flatten() {
        Some(c) => {
            let p = c.position.pos();
            (c.position.dimension().to_string(), [f64::from(p.x) + 0.5, f64::from(p.y) + 1.0, f64::from(p.z) + 0.5])
        }
        None => ("minecraft:overworld".to_owned(), [0.5, 100.0, 0.5]),
    });
    if !known {
        if let Some(slow) = host.effect_key("minecraft:slow_falling") {
            let _ = LivingRef::new(EntityRef::from(player)).add_effect(host, &ActiveEffect::new(slow, 200, 0, false, true, true));
        }
    }
    remove_boss_bar(host, &arena_level);
    {
        let mut marked = ON_PORTAL.lock().unwrap_or_else(|e| e.into_inner());
        marked.retain(|(u, _)| *u != uuid);
        marked.push((uuid, 0));
    }
    EntityRef::from(player).teleport_to_level(host, &target, back, None);
    with_travel(|t| {
        t.runs.remove(&arena_level);
        t.closing.push(arena_level);
    });
}

/// Jugadores dentro de una arena: red de seguridad contra el vacío y arenas huérfanas.
fn check_arena_players(host: &mut dyn ServerHost) {
    for player in host.players().server_players() {
        let Some(dim) = player.dimension(host).map(|d| d.to_string()) else { continue };
        if !is_arena_level(&dim) {
            continue;
        }
        // Arena sin partida (el juego se cerró con el jugador dentro): fuera de ella.
        let uuid = player.uuid();
        if with_travel(|t| !t.runs.contains_key(&dim) && !t.entering.iter().any(|(u, ..)| *u == uuid)) {
            leave_arena(host, player, dim);
            continue;
        }
        let Some(pos) = EntityRef::from(player).position(host) else { continue };
        // Nunca se cae al vacío: si se rompe el suelo (creativo), de vuelta al centro.
        if pos[1] < f64::from(arena::FLOOR_Y - 8) || pos[1] >= f64::from(arena::CEILING_Y) - 1.0 {
            EntityRef::from(player).teleport_to_level(host, &dim, [0.5, f64::from(arena::FLOOR_Y + 1), 3.5], None);
        }
    }
}

/// ¿Es el tipo de entidad de los enemigos de alguna criatura?
fn is_enemy_kind(kind: &str) -> bool {
    Creature::ALL.iter().any(|c| c.entities().contains(&kind))
}

/// Arena de un jugador a la que pertenece una posición de nivel, si lo es.
fn is_arena_level(id: &str) -> bool {
    arena::day_of_level(id).is_some()
}

/// Cada criatura tiene su propia dimensión (mismo generador, distinto cielo y niebla).
fn arena_dimension(creature: Creature) -> &'static str {
    match creature {
        Creature::Zombie => "mobs_arena:arena",
        Creature::Skeleton => "mobs_arena:arena_esqueleto",
        Creature::Spider => "mobs_arena:arena_arana",
    }
}
const ARENA_GENERATOR: &str = "mobs_arena:arena";

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = JUICE_KEYS.set(JuiceKeys {
            block: r.block_key(JUICE_BLOCK),
            bubble: r.particle_key("mobs_arena:burbuja"),
            vapor: r.particle_key("mobs_arena:vapor"),
            lava: [
                r.particle_key("minecraft:lava"),
                r.particle_key("minecraft:dripping_lava"),
                r.particle_key("minecraft:falling_lava"),
                r.particle_key("minecraft:landing_lava"),
            ],
        });
        let water_bucket = r.item_key("minecraft:water_bucket");
        r.item_part(water_bucket, WaterBucket);
        for c in Creature::ALL {
            let trophy_block = r.block_key(c.trophy());
            r.block_part(trophy_block, Trophy);
        }
        let _ = BONE_PARTICLE.set(r.particle_key("mobs_arena:hueso"));
        let _ = SILK_PARTICLE.set(r.particle_key("mobs_arena:seda"));
        let book_key = r.item_key(BOOK_ITEM);
        r.item_part(book_key, Book);
        {
            let mut payloads = r.payload_handlers();
            let mut view = payloads.registrar("1");
            view.play_to_server_typed::<Request>(mod_api::PayloadId(CH_REQUEST.into()), handle_request);
            let state = view.play_to_client_typed::<State>(mod_api::PayloadId(CH_STATE.into()), |value, _| {
                with_screen(|s| {
                    s.progress = progress::Progress::decode(&value.progress);
                    s.in_arena = value.in_arena;
                    s.known = true;
                });
                Ok(())
            });
            let _ = STATE_TOKEN.set(state);
            let victory = view.play_to_client_typed::<Victory>(mod_api::PayloadId(CH_VICTORY.into()), |value, _| {
                with_screen(|s| {
                    if s.victory.is_some() || s.ignore > 0 {
                        return;
                    }
                    s.progress = progress::Progress::decode(&value.progress);
                    s.known = true;
                    s.in_arena = true;
                    s.victory = Some(victory::Won {
                        creature: Creature::from_index(value.creature.0),
                        day: value.day.0.clamp(1, i32::from(config::DAYS)) as u8,
                        xp: value.xp.0.max(0) as u32,
                        first: value.first,
                    });
                    s.celebrate = 0;
                });
                Ok(())
            });
            let _ = VICTORY_TOKEN.set(victory);
            let rain = view.play_to_client_typed::<Rain>(mod_api::PayloadId(CH_RAIN.into()), |value, _| {
                *RAIN_LEFT.lock().unwrap_or_else(|e| e.into_inner()) = value.ticks.0.clamp(0, 200) as u32;
                Ok(())
            });
            let _ = RAIN_TOKEN.set(rain);
        }

        let keys = arena::BLOCKS.iter().map(|n| (*n, r.block_key(n))).collect();
        r.register_chunk_generator("arena", ArenaGenerator { keys });
        r.register_dimension(
            "arena",
            DimensionSettings {
                min_y: arena::MIN_Y,
                height: arena::HEIGHT,
                logical_height: arena::HEIGHT,
                generator: ARENA_GENERATOR.into(),
                has_fixed_time: true,
                // Sin ciclo de día: noche eterna y los zombis no arden al sol.
                day_cycle: "none".into(),
                // Noche cerrada pero visible: luz mínima alta para que se distinga la arena.
                ambient_light: 0.5,
                sky_color: Some("#07070d".into()),
                fog_color: Some("#0d0f14".into()),
                ..Default::default()
            },
        );
        // Dimensión del Esqueleto: mismo generador, crepúsculo polvoriento. Sin sol, así que no arden.
        r.register_dimension(
            "arena_esqueleto",
            DimensionSettings {
                min_y: arena::MIN_Y,
                height: arena::HEIGHT,
                logical_height: arena::HEIGHT,
                generator: ARENA_GENERATOR.into(),
                has_fixed_time: true,
                day_cycle: "none".into(),
                ambient_light: 0.5,
                sky_color: Some("#1c140d".into()),
                fog_color: Some("#2b2117".into()),
                ..Default::default()
            },
        );
        // Dimensión de la Araña: penumbra violeta. Por debajo de 0,5 de luz las arañas atacan solas.
        r.register_dimension(
            "arena_arana",
            DimensionSettings {
                min_y: arena::MIN_Y,
                height: arena::HEIGHT,
                logical_height: arena::HEIGHT,
                generator: ARENA_GENERATOR.into(),
                has_fixed_time: true,
                day_cycle: "none".into(),
                ambient_light: 0.42,
                sky_color: Some("#120b1a".into()),
                fog_color: Some("#1d1528".into()),
                ..Default::default()
            },
        );
    }

    // N configurable: `config/mobs_arena-common.toml`, que se relee al guardarlo.
    fn register_configs(&self, _: HostSide, event: &mut mod_api::RegisterConfigsEvent<'_>) {
        event.configs.push(mod_api::Config::new(MOD_ID, mod_api::ConfigKind::Common, config::CONFIG_DEFAULT));
    }

    fn config_loading(&self, _: HostSide, event: &mut mod_api::ConfigLoadingEvent<'_>) {
        if event.config.mod_id == MOD_ID {
            config::apply_config(&event.config.text);
        }
    }

    fn config_reloading(&self, _: HostSide, event: &mut mod_api::ConfigReloadingEvent<'_>) {
        if event.config.mod_id == MOD_ID {
            config::apply_config(&event.config.text);
        }
    }

    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut mod_api::RegisterCommandsEvent<'_>) {
        // Comandos de pruebas (solo operadores).
        event.commands.push(mod_api::Command::op("mobsarena day <day:integer>", 2));
        event.commands.push(mod_api::Command::op("mobsarena esqueleto <day:integer>", 2));
        event.commands.push(mod_api::Command::op("mobsarena arana <day:integer>", 2));
        event.commands.push(mod_api::Command::op("mobsarena reset", 2));
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut mod_api::RunModCommandEvent<'_>) -> Flow {
        let mod_api::CommandSource::Player { player, .. } = event.source else { return Flow::Continue };
        let player = *player;
        let lit: Vec<&str> = event.command.literals.iter().map(String::as_str).collect();
        match lit.as_slice() {
            [_, which @ ("day" | "esqueleto" | "arana")] => {
                let creature = match *which {
                    "arana" => Creature::Spider,
                    "esqueleto" => Creature::Skeleton,
                    _ => Creature::Zombie,
                };
                let Some(mod_api::CommandArgumentValue::Integer(day)) = event.command.argument("day") else { return Flow::Cancel };
                let day = (*day).clamp(1, i32::from(config::DAYS)) as u8;
                let mut p = load_progress(host, player);
                // Para probar una criatura se dan por vencidas las anteriores.
                if !p.is_unlocked(creature.id()) {
                    for before in Creature::ALL.into_iter().take_while(|c| *c != creature) {
                        p.set_completed(before.id());
                    }
                }
                p.set_days_completed(creature.id(), day - 1);
                save_progress(host, player, &p);
                if let Some(dim) = player.dimension(host).map(|d| d.to_string()).filter(|d| is_arena_level(d)) {
                    with_travel(|t| {
                        t.runs.remove(&dim);
                        t.closing.push(dim);
                    });
                }
                enter_arena(host, player.uuid(), creature, day);
                Flow::Cancel
            }
            ["mobsarena", "reset"] => {
                save_progress(host, player, &progress::Progress::default());
                let _ = player.tell(host, Text::literal("Progreso de Mobs Arena reiniciado."));
                Flow::Cancel
            }
            _ => Flow::Continue,
        }
    }

    fn mob_spawn_placement_check(&self, _: &dyn mod_api::Host, event: &mut mod_api::MobSpawnPlacementCheckEvent<'_>) {
        // En las arenas solo aparecen los enemigos del desafío, nunca los naturales.
        if is_arena_level(event.dimension) && event.spawner.is_none() {
            *event.result = mod_api::SpawnCheck::Fail;
        }
    }

    // Cliente: dentro de una arena se oculta el nombre vanilla y se dibuja la barra fina.
    fn render_name_tag(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::RenderNameTagEvent<'_>) {
        if is_enemy_kind(event.kind) && client_in_arena(host) {
            event.visible = false;
        }
    }

    // Texturas propias del jugo: superficie quieta y corriente animadas.
    fn register_fluid_models(&self, _: &RegistrationContext, event: &mut mod_api::RegisterFluidModelsEvent<'_>) {
        let mut model = mod_api::FluidModel::default();
        model.fluid = JUICE_BLOCK.into();
        model.still = Some("mobs_arena:block/jugo_still".into());
        model.flowing = Some("mobs_arena:block/jugo_flow".into());
        event.models.push(model);
    }

    // Burbujas que revientan y vapor verdoso sobre el jugo.
    fn block_animate_tick(&self, host: &mut dyn mod_api::ClientHost, event: &mut mod_api::BlockAnimateTickEvent<'_>) {
        use mod_api::RandomSource;
        let Some(keys) = JUICE_KEYS.get() else { return };
        if event.state.block() != keys.block {
            return;
        }
        {
            let mut cells = JUICE_CELLS.lock().unwrap_or_else(|e| e.into_inner());
            if !cells.contains(&event.pos) {
                if cells.len() >= JUICE_CELLS_MAX {
                    cells.remove(0);
                }
                cells.push(event.pos);
            }
        }
        let r = &mut *event.random;
        let [x, y, z] = event.pos.map(f64::from);
        for _ in 0..3 {
            if r.next_float() < 0.45 {
                let at = [x + 0.15 + r.next_double() * 0.7, y + 0.8, z + 0.15 + r.next_double() * 0.7];
                let _ = host.add_particle(&mod_api::ParticleOptions::simple(keys.bubble), at, [0.0; 3]);
            }
        }
        if r.next_float() < 0.12 {
            let at = [x + r.next_double(), y + 0.95, z + r.next_double()];
            let _ = host.add_particle(&mod_api::ParticleOptions::simple(keys.vapor), at, [0.0; 3]);
        }
    }

    // El fluido base suelta chispas de lava: en el jugo no.
    fn client_particle_added(&self, _: &dyn mod_api::LoopContext, event: &mut mod_api::ClientParticleAddedEvent<'_>) -> Flow {
        let Some(keys) = JUICE_KEYS.get() else { return Flow::Continue };
        if !keys.lava.contains(&event.options.ty) {
            return Flow::Continue;
        }
        let cell = event.position.map(|c| c.floor() as i32);
        let below = [cell[0], cell[1] - 1, cell[2]];
        let cells = JUICE_CELLS.lock().unwrap_or_else(|e| e.into_inner());
        if cells.contains(&cell) || cells.contains(&below) { Flow::Cancel } else { Flow::Continue }
    }

    fn client_tick_pre(&self, host: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientTickPreEvent) {
        let (sync, close) = with_screen(|s| (std::mem::take(&mut s.sync), std::mem::take(&mut s.close)));
        if sync {
            send_request(host, 0, Creature::Zombie, 0);
        }
        if close {
            host.mod_screen_close(MOD_ID);
        }
        celebrate(host);
        draw_rain(host);
    }

    // Enhorabuena en grande mientras estallan los fuegos.
    fn gui_render_post(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
        if host.mod_screen() == Some(MOD_ID) {
            return;
        }
        let Some((won, tick)) = with_screen(|s| s.victory.map(|w| (w, s.celebrate))) else { return };
        if tick < victory::CELEBRATION_TICKS {
            let size = event.batch.size();
            victory::render_congrats(event.batch, size, won, tick);
        }
    }

    // Con la victoria pendiente no hay forma de cerrar la pantalla: ni Escape ni otra tecla.
    fn screen_key_pressed_pre(&self, host: &dyn mod_api::ClientHost, _: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
        if host.mod_screen() == Some(MOD_ID) && with_screen(|s| s.victory.is_some()) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_render_post(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
        if host.mod_screen() != Some(MOD_ID) {
            return;
        }
        let size = event.draw.size();
        let mouse = event.screen.mouse;
        with_screen(|s| {
            s.size = size;
            if let Some(won) = s.victory {
                victory::render(event.draw, size, mouse, won, &s.progress);
                return;
            }
            let view = book::View { progress: &s.progress, known: s.known, in_arena: s.in_arena, tab: s.tab, day: s.day };
            book::render(event.draw, size, mouse, &view);
        });
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        if host.mod_screen() != Some(MOD_ID) || event.button != 0 {
            return Flow::Continue;
        }
        if let Some(won) = with_screen(|s| s.victory) {
            let choice = with_screen(|s| victory::click(&victory::layout(s.size, won), event.screen.mouse));
            let action = match choice {
                victory::Choice::Continue => 2,
                victory::Choice::Leave => 3,
                victory::Choice::None => return Flow::Cancel,
            };
            send_request(host, action, won.creature, 0);
            with_screen(|s| {
                s.victory = None;
                s.ignore = VICTORY_COOLDOWN;
                s.close = true;
                s.in_arena = action == 2;
            });
            return Flow::Cancel;
        }
        let act = with_screen(|s| {
            let layout = book::layout(s.size);
            let act = book::click(&layout, s.tab, event.screen.mouse, s.in_arena);
            match act {
                book::Click::Tab(t) => s.tab = t,
                book::Click::Day(d) => s.day = d,
                _ => {}
            }
            act
        });
        if act == book::Click::Abandon {
            send_request(host, 3, Creature::Zombie, 0);
            with_screen(|s| {
                s.close = true;
                s.in_arena = false;
            });
        }
        Flow::Cancel
    }

    fn render_level_stage(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::RenderLevelStageEvent<'_>) {
        if !matches!(event.stage, mod_api::RenderLevelStage::AfterLevel) {
            return;
        }
        let Some(cam) = host.camera() else { return };
        if !is_arena_level(&cam.dimension) {
            return;
        }
        let Some(level) = host.level(&cam.dimension) else { return };
        let r = health_bar::MAX_DISTANCE;
        let (p, yaw) = (cam.position, f64::from(cam.yaw).to_radians());
        let Some(near) = level.entities_in(host, [p[0] - r, p[1] - r, p[2] - r], [p[0] + r, p[1] + r, p[2] + r]) else { return };
        // Derecha de la cámara en horizontal: la barra siempre se ve de frente.
        let right = [-yaw.cos(), -yaw.sin()];
        let mut quads = Vec::new();
        for e in near {
            if !e.kind(host).map(|k| k.id(host)).is_some_and(|k| is_enemy_kind(&k)) {
                continue;
            }
            // La vida llega en el nombre sincronizado «actual/máx»; el jefe no lleva barra aquí.
            let Some((hp, max)) = e.name(host).and_then(|n| {
                let (a, b) = n.split_once('/')?;
                Some((a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?))
            }) else { continue };
            let Some(bb) = e.bounding_box(host) else { continue };
            if hp <= 0.0 || max <= 0.0 {
                continue;
            }
            let subject = health_bar::Subject {
                feet: [(bb[0][0] + bb[1][0]) / 2.0, bb[0][1], (bb[0][2] + bb[1][2]) / 2.0],
                height: bb[1][1] - bb[0][1],
                width: bb[1][0] - bb[0][0],
                health: hp,
                max_health: max,
            };
            for rect in health_bar::rects(&subject, right) {
                quads.push(mod_api::WorldQuad::new(rect.corners, rect.color, mod_api::WorldDepth::Tested));
            }
        }
        if !quads.is_empty() {
            let _ = event.draw.quads(&quads);
        }
    }

    // Flechas de los esqueletos del desafío: su daño es el del día (y el Poder del arco el día 4).
    fn living_incoming_damage(&self, _: &mut dyn mod_api::LevelRandomHost, event: &mut mod_api::LivingIncomingDamageEvent<'_>) -> Flow {
        if event.source.damage_type == "minecraft:arrow" {
            if let Some(dmg) = with_arrows(|m| m.get(&event.source.causing).copied()) {
                event.container.set_new_damage(dmg);
            }
        }
        Flow::Continue
    }

    // Los enemigos de una arena no se hieren entre ellos: sus proyectiles atraviesan a los compañeros
    // (y así tampoco se enfadan unos con otros).
    fn hears_projectile_impacts(&self, _: &dyn mod_api::Host, event: &mut mod_api::HearsProjectileImpactsEvent) {
        event.hears = true;
    }

    fn projectile_impact(&self, host: &mut dyn ServerHost, event: &mut mod_api::ProjectileImpactEvent<'_>) -> Flow {
        let Some(hit) = event.entity.filter(|_| is_arena_level(event.dimension)) else { return Flow::Continue };
        let enemy = |id: u32| host.entity(id).and_then(|e| e.tags(host)).is_some_and(|t| t.iter().any(|t| t == ENEMY_TAG));
        if enemy(event.owner) && enemy(hit) { Flow::Cancel } else { Flow::Continue }
    }

    // En las arenas los enemigos no sueltan objetos (el trofeo del jefe se entrega aparte), pero sí
    // la misma experiencia que en el mundo normal.
    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut mod_api::LivingDropsEvent<'_>) -> Flow {
        if entity_in_arena(host, event.entity) { Flow::Cancel } else { Flow::Continue }
    }

    // Las arenas son intocables: nada se rompe ni se coloca, ni siquiera en creativo.
    fn break_block(&self, host: &mut dyn ServerHost, _: &mut mod_api::BreakBlockEvent<'_>) -> Flow {
        match host.players().acting_player() {
            Some(p) if in_arena(host, p) => Flow::Cancel,
            _ => Flow::Continue,
        }
    }

    fn entity_place(&self, host: &mut dyn ServerHost, event: &mut mod_api::EntityPlaceEvent) -> Flow {
        let in_arena = event
            .placer
            .and_then(|e| e.level(host))
            .and_then(|l| l.dimension().id(host))
            .is_some_and(|d| is_arena_level(&d));
        if in_arena {
            return Flow::Cancel;
        }
        // Médula o saco colocado: comprobar en el siguiente tick si completa un portal.
        if [MARROW_BLOCK, SACK_BLOCK].iter().any(|b| host.block_key(b) == Some(event.state.block())) {
            if let Some(uuid) = event.placer.and_then(|e| e.uuid(host)) {
                POURS.lock().unwrap_or_else(|e| e.into_inner()).push((uuid, [event.pos.x, event.pos.y, event.pos.z]));
            }
        }
        Flow::Continue
    }

    fn bucket_empty(&self, host: &mut dyn ServerHost, event: &mut mod_api::BucketEmptyEvent<'_>) -> Flow {
        match host.player(event.player) {
            Some(p) if in_arena(host, p) => Flow::Cancel,
            _ => {
                if event.fluid == JUICE_BLOCK {
                    POURS.lock().unwrap_or_else(|e| e.into_inner()).push((event.player, event.pos));
                }
                Flow::Continue
            }
        }
    }

    fn living_death(&self, host: &mut dyn ServerHost, event: &mut mod_api::LivingDeathEvent<'_>) -> Flow {
        // Morir en una arena es misión fallida: no se muere de verdad, no se pierde nada
        // y la arena (con todo lo que hubiera dentro) se borra; la siguiente entrada es una arena nueva.
        for player in host.players().server_players() {
            if EntityRef::from(player).id() != event.entity {
                continue;
            }
            let Some(dim) = player.dimension(host).map(|d| d.to_string()) else { return Flow::Continue };
            if !is_arena_level(&dim) {
                return Flow::Continue;
            }
            let living = LivingRef::new(EntityRef::from(player));
            let max = living.max_health(host).unwrap_or(20.0);
            let _ = living.set_health(host, max);
            let _ = living.remove_all_effects(host);
            let _ = EntityRef::from(player).extinguish_fire(host);
            let _ = EntityRef::from(player).set_air_supply(host, 300);
            let _ = player.set_food_level(host, 20);
            leave_arena(host, player, dim);
            let _ = player.tell(host, Text::literal("Misión fallida: vuelves al mundo sin perder nada. La arena se reconstruirá al volver a entrar."));
            return Flow::Cancel;
        }
        Flow::Continue
    }

    // Las recetas del mod se desbloquean al entrar, para verlas en el libro de recetas.
    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut mod_api::PlayerLoggedInEvent<'_>) {
        if let Some(player) = host.player(event.player) {
            let _ = player.award_recipes(host, &RECIPES);
            let mut data = player.persistent_data(host).unwrap_or_default();
            // Pasa a su sitio lo que guardaron las versiones que perdían el progreso al morir.
            if let Some(old) = data.get(&PROGRESS_KEY.into()).cloned() {
                write_kept(&mut data, PROGRESS_KEY, old);
            }
            let has_book = read_kept(&data, BOOK_KEY).is_some();
            write_kept(&mut data, BOOK_KEY, Tag::Byte(1));
            let _ = player.set_persistent_data(host, data);
            if !has_book {
                let piece = equipment::Piece { item: BOOK_ITEM.to_owned(), enchants: Vec::new() };
                if let Some(stack) = make_stack(host, &piece) {
                    let _ = player.give_stack(host, stack);
                }
            }
        }
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if !matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            return;
        }
        clean_abandoned_arenas(host);
        check_pours(host);
        check_portal_entries(host);
        check_arena_players(host);
        run_waves(host);
        // Entradas pendientes: esperar a que el nivel esté abierto.
        let pending = with_travel(|t| std::mem::take(&mut t.entering));
        for (uuid, id, left) in pending {
            if host.runtime_levels().is_open(&id) {
                if let Some(player) = host.player(uuid) {
                    let e = EntityRef::from(player);
                    e.teleport_to_level(host, &id, [0.5, f64::from(arena::FLOOR_Y + 1), 3.5], None);
                }
            } else if left > 0 {
                with_travel(|t| t.entering.push((uuid, id, left - 1)));
            }
        }
        sweep_boss_bars(host);
        // Arenas vacías: borrarlas.
        let closing = with_travel(|t| std::mem::take(&mut t.closing));
        for id in closing {
            if host.runtime_levels().delete(&id).is_err() {
                with_travel(|t| t.closing.push(id));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::facing_toward_placer;

    #[test]
    fn trophy_faces_the_placer() {
        assert_eq!(facing_toward_placer(0.0), "north");
        assert_eq!(facing_toward_placer(90.0), "east");
        assert_eq!(facing_toward_placer(180.0), "south");
        assert_eq!(facing_toward_placer(-90.0), "west");
        assert_eq!(facing_toward_placer(350.0), "north");
    }
}

#[cfg(test)]
mod kept_tests {
    use super::*;

    /// El progreso de una versión anterior se lee, se muda a lo que sobrevive a la muerte y no pisa a otros mods.
    #[test]
    fn progress_moves_to_what_survives_death() {
        let mut data = Compound::new();
        data.insert(PROGRESS_KEY.into(), Tag::Byte(7));
        let mut other = Compound::new();
        other.insert("otro_mod".into(), Tag::Byte(3));
        data.insert(PERSISTED.into(), Tag::Compound(other));
        assert_eq!(read_kept(&data, PROGRESS_KEY), Some(Tag::Byte(7)));
        write_kept(&mut data, PROGRESS_KEY, Tag::Byte(8));
        assert!(data.get(&PROGRESS_KEY.into()).is_none());
        assert_eq!(read_kept(&data, PROGRESS_KEY), Some(Tag::Byte(8)));
        assert_eq!(read_kept(&data, "otro_mod"), Some(Tag::Byte(3)));
    }
}
