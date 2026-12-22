//! Advanced Spawners: spawners configurables con materiales. Ver ENCARGO.md.
pub mod rules;
pub mod screen;
pub mod souls;
pub mod store;
mod client;

use mod_api::{
    self, BlockEntityPart, BlockKey, BlockPart, EntityTypeKey, Hand, Hooks, HostSide, InteractionResult, ItemKey, PlayerRef,
    RegistrationContext, Registrar, ServerHost, Text,
};
use rules::{SpawnerConfig, Upgrade, MATERIALS};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};

pub const MOD_ID: &str = "advanced_spawners";
const SPAWNER_ID: &str = "advanced_spawners:spawner";
const CH_REQUEST: &str = "advanced_spawners:request";
const CH_VIEW: &str = "advanced_spawners:view";
/// Acción de la petición que pausa o reanuda el spawner.
const ACTION_TOGGLE: i32 = 100;
/// Distancia máxima (en bloques) para manejar un spawner desde la interfaz.
const REACH: f64 = 8.0;

#[derive(Default)]
struct Mod;

/// Bloque y entidad de bloque del spawner (una Part sirve a ambos).
struct Spawner;

// ---------------------------------------------------------------------------------------------
// Claves resueltas al registrar: comparar claves es mucho más barato que comparar ids de texto.

#[derive(Clone, Copy)]
struct Keys {
    spawner_item: ItemKey,
    spawner_block: BlockKey,
    fragment: ItemKey,
    air: [BlockKey; 3],
    liquids: [BlockKey; 2],
    soul_flame: mod_api::ParticleKey,
    enchant: mod_api::ParticleKey,
}
static KEYS: OnceLock<Keys> = OnceLock::new();
static CONTROLLER: OnceLock<mod_api::TicketController> = OnceLock::new();
static VIEW_TOKEN: OnceLock<mod_api::ToClient<View>> = OnceLock::new();

// ---------------------------------------------------------------------------------------------
// Red: el cliente pide (sincronizar, mejorar, pausar) y el servidor responde con el estado.

/// Petición de la interfaz: `action` 0 = sincronizar, 1..=7 = mejora (`Upgrade::code`),
/// 100 = pausar/reanudar.
#[derive(mod_api::PayloadCodec)]
struct Request {
    action: mod_api::VarInt,
    x: mod_api::VarInt,
    y: mod_api::VarInt,
    z: mod_api::VarInt,
}

/// Estado del spawner para la interfaz. `valid = false` pide al cliente cerrarla.
#[derive(mod_api::PayloadCodec)]
struct View {
    valid: bool,
    mob: String,
    radius: mod_api::VarInt,
    speed: mod_api::VarInt,
    cap: mod_api::VarInt,
    /// Bits: 1 congelación, 2 pacífico, 4 carga de chunks, 8 activo.
    flags: mod_api::VarInt,
    nearby: mod_api::VarInt,
    elapsed: mod_api::VarInt,
    /// Unidades de cada `rules::MATERIALS` en el inventario.
    counts: Vec<mod_api::VarInt>,
    creative: bool,
    message: String,
    ok: bool,
}

fn flags_of(c: &SpawnerConfig) -> i32 {
    i32::from(c.freeze) | i32::from(c.peaceful) << 1 | i32::from(c.chunk_load) << 2 | i32::from(c.active) << 3
}

fn config_from_view(v: &View) -> SpawnerConfig {
    let f = v.flags.0;
    SpawnerConfig {
        mob: (!v.mob.is_empty()).then(|| v.mob.clone()),
        variant: String::new(),
        radius: v.radius.0.clamp(rules::RADIUS_MIN, rules::RADIUS_MAX),
        speed_level: v.speed.0.clamp(0, i32::from(rules::SPEED_MAX_LEVEL)) as u8,
        cap_level: v.cap.0.clamp(0, i32::from(rules::CAP_MAX_LEVEL)) as u8,
        freeze: f & 1 != 0,
        peaceful: f & 2 != 0,
        chunk_load: f & 4 != 0,
        active: f & 8 != 0,
    }
}

/// El servidor atiende a la interfaz: aplica la acción pedida y responde con el estado.
fn handle_request(req: Request, cx: &mut dyn mod_api::IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?;
    let host = cx.server_host().map_err(|e| format!("{e:?}"))?;
    let pos = [req.x.0, req.y.0, req.z.0];
    let view = serve(host, player, pos, req.action.0).unwrap_or_else(closed_view);
    match VIEW_TOKEN.get() {
        Some(token) => token.reply(cx, &view).map(drop).map_err(|e| format!("{e:?}")),
        None => Ok(()),
    }
}

fn closed_view() -> View {
    View {
        valid: false,
        mob: String::new(),
        radius: mod_api::VarInt(0),
        speed: mod_api::VarInt(0),
        cap: mod_api::VarInt(0),
        flags: mod_api::VarInt(0),
        nearby: mod_api::VarInt(0),
        elapsed: mod_api::VarInt(0),
        counts: Vec::new(),
        creative: false,
        message: String::new(),
        ok: false,
    }
}

fn serve(host: &mut dyn ServerHost, player: PlayerRef, pos: [i32; 3], action: i32) -> Option<View> {
    let keys = KEYS.get().copied()?;
    let level = player.level(&*host)?;
    if level.block(&*host, pos) != Some(keys.spawner_block) {
        return None;
    }
    let me = mod_api::EntityRef::from(player).position(&*host)?;
    let d2: f64 = (0..3).map(|i| (me[i] - (f64::from(pos[i]) + 0.5)).powi(2)).sum();
    if d2 > REACH * REACH {
        return None;
    }
    let be = host.block_entity(level, pos)?;
    let mut data = be.data(&*host).unwrap_or_default();
    let mut cfg = store::read(&data);
    let creative = player.is_creative(&*host).unwrap_or(false);
    let (mut message, mut ok) = (String::new(), false);

    let changed = if action == ACTION_TOGGLE && cfg.is_configured() {
        cfg.active = !cfg.active;
        message = if cfg.active { "Spawner reanudado".into() } else { "Spawner en pausa".into() };
        ok = true;
        true
    } else if let Some(u) = Upgrade::from_code(action) {
        let counts = inventory_counts(&*host, player);
        let have = |id: &str| if creative { u32::MAX } else { MATERIALS.iter().position(|m| *m == id).map_or(0, |i| counts[i]) };
        match cfg.apply_upgrade(u, &have) {
            Ok(applied) => {
                if !creative {
                    for (id, n) in applied.consume {
                        take_from_inventory(host, player, id, n);
                    }
                }
                message = screen::applied_text(u, &cfg);
                ok = true;
                true
            }
            Err(r) => {
                message = screen::refusal_text(&r, &material_name);
                false
            }
        }
    } else {
        false
    };
    let dim = player.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    if changed {
        store::write(&cfg, &mut data);
        let _ = be.replace_data(host, data);
        invalidate(&dim, pos);
        upgrade_effects(host, pos, action == ACTION_TOGGLE);
    }

    let counts = inventory_counts(&*host, player);
    let nearby = cfg.mob.as_deref().map_or(0, |mob| count_nearby(host, level, pos, mob, cfg.radius));
    let elapsed = timer_elapsed(&dim, pos);
    Some(View {
        valid: true,
        mob: cfg.mob.clone().unwrap_or_default(),
        radius: mod_api::VarInt(cfg.radius),
        speed: mod_api::VarInt(i32::from(cfg.speed_level)),
        cap: mod_api::VarInt(i32::from(cfg.cap_level)),
        flags: mod_api::VarInt(flags_of(&cfg)),
        nearby: mod_api::VarInt(nearby as i32),
        elapsed: mod_api::VarInt(elapsed as i32),
        counts: counts.iter().map(|n| mod_api::VarInt((*n).min(i32::MAX as u32) as i32)).collect(),
        creative,
        message,
        ok,
    })
}

/// Sonido y partículas al mejorar (o pausar) un spawner.
fn upgrade_effects(host: &mut dyn ServerHost, pos: [i32; 3], toggle: bool) {
    let Some(keys) = KEYS.get().copied() else { return };
    let Some(level) = host.level(host.dimension()) else { return };
    let c = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    if toggle {
        let _ = level.play_sound(host, "minecraft:block.lever.click", c, mod_api::SoundSource::Blocks, 0.6, 0.8);
        return;
    }
    let _ = level.play_sound(host, "minecraft:block.respawn_anchor.charge", c, mod_api::SoundSource::Blocks, 0.8, 1.3);
    let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(keys.enchant), None, c, [0.4, 0.5, 0.4], 0.6, 30);
    let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(keys.soul_flame), None, c, [0.3, 0.3, 0.3], 0.02, 8);
}

// ---------------------------------------------------------------------------------------------
// Inventario.

fn material_name(id: &str) -> String {
    let path = id.rsplit(':').next().unwrap_or(id).replace('_', " ");
    match path.as_str() {
        "amethyst shard" => "fragmento de amatista".into(),
        "feather" => "pluma".into(),
        "blaze powder" => "polvo de blaze".into(),
        "blaze rod" => "vara de blaze".into(),
        "magma cream" => "crema de magma".into(),
        "netherite scrap" => "chatarra de netherita".into(),
        "emerald" => "esmeralda".into(),
        "diamond" => "diamante".into(),
        "netherite ingot" => "lingote de netherita".into(),
        "packed ice" => "hielo compacto".into(),
        "honeycomb" => "panal".into(),
        "echo shard" => "fragmento de eco".into(),
        _ => path,
    }
}

/// Unidades de cada material de `MATERIALS` en el inventario, en una sola pasada.
fn inventory_counts(host: &dyn mod_api::Host, player: PlayerRef) -> [u32; MATERIALS.len()] {
    let mut out = [0u32; MATERIALS.len()];
    for (_, st) in player.inventory_slots(host).unwrap_or_default() {
        let id = st.item().id(host);
        if let Some(i) = MATERIALS.iter().position(|m| *m == id) {
            out[i] += st.count();
        }
    }
    out
}

/// Quita `n` unidades de `id` del inventario (mano incluida). Solo se llama tras comprobar que hay.
fn take_from_inventory(host: &mut dyn ServerHost, player: PlayerRef, id: &str, mut n: u32) {
    let slots = player.inventory_slots(&*host).unwrap_or_default();
    for (slot, st) in slots {
        if n == 0 {
            break;
        }
        if st.item().id(&*host) != id {
            continue;
        }
        let take = n.min(st.count());
        n -= take;
        let left = st.shrink(take);
        let _ = player.set_inventory_slot(host, slot, left);
    }
}

fn consume_held(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, n: u32) {
    let living = mod_api::LivingRef::new(mod_api::EntityRef::from(player));
    if let Some(stack) = living.hand_item(&*host, hand) {
        let _ = living.set_hand_item(host, hand, stack.shrink(n));
    }
}

fn notify(host: &mut dyn ServerHost, player: PlayerRef, msg: &str, ok: bool) {
    let color = if ok { "§a" } else { "§c" };
    let _ = player.action_bar(host, Text::literal(format!("{color}{msg}")));
}

// ---------------------------------------------------------------------------------------------
// Bloque: huevo y materiales en la mano.

#[mod_api::horizon_part]
impl BlockPart for Spawner {
    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let click = event.click;
        if click.side != mod_api::LogicalSide::Server {
            return Some(InteractionResult::Success);
        }
        let stack = click.stack?;
        let player = host.player(click.player)?;
        let level = player.level(&*host)?;
        let be = host.block_entity(level, click.pos)?;
        let item_id = stack.item().id(&*host);
        let mut data = be.data(&*host).unwrap_or_default();
        let mut cfg = store::read(&data);

        // Spawner Egg sobre spawner vacío.
        if let Some(mob_id) = mob_from_egg(&item_id) {
            if cfg.is_configured() {
                notify(host, player, "Este spawner ya tiene criatura y no puede cambiarla", false);
                return Some(InteractionResult::Fail);
            }
            let variant = egg_variant(&*host, stack);
            let key = variant.as_ref().map(|c| format!("{c:?}")).unwrap_or_default();
            let _ = cfg.set_mob(&mob_id, &key);
            store::write_variant(&mut data, variant);
            store::write(&cfg, &mut data);
            let _ = be.replace_data(host, data);
            invalidate(host.dimension(), click.pos);
            if !player.is_creative(&*host).unwrap_or(false) {
                consume_held(host, player, click.hand, 1);
            }
            upgrade_effects(host, click.pos, false);
            notify(host, player, &format!("Spawner configurado: {}", nice(&mob_id)), true);
            return Some(InteractionResult::SuccessServer);
        }

        let creative = player.is_creative(&*host).unwrap_or(false);
        let counts = inventory_counts(&*host, player);
        let have = |id: &str| if creative { u32::MAX } else { MATERIALS.iter().position(|m| *m == id).map_or(0, |i| counts[i]) };
        let before = cfg.clone();
        match cfg.apply_material(&item_id, &have) {
            Ok(applied) => {
                if !creative {
                    for (id, n) in applied.consume {
                        take_from_inventory(host, player, id, n);
                    }
                }
                store::write(&cfg, &mut data);
                let _ = be.replace_data(host, data);
                invalidate(host.dimension(), click.pos);
                upgrade_effects(host, click.pos, false);
                let text = Upgrade::ALL.iter().find(|u| cfg.level(**u) != before.level(**u)).map(|u| screen::applied_text(*u, &cfg));
                notify(host, player, &text.unwrap_or_else(|| "Mejora aplicada".into()), true);
                Some(InteractionResult::SuccessServer)
            }
            Err(rules::Refusal::NotAMaterial) => None,
            Err(refusal) => {
                notify(host, player, &screen::refusal_text(&refusal, &material_name), false);
                Some(InteractionResult::Fail)
            }
        }
    }
}

fn nice(id: &str) -> &str {
    id.rsplit(':').next().unwrap_or(id)
}

/// Datos de variante del huevo vanilla (`minecraft:entity_data`), si los trae.
fn egg_variant(host: &dyn mod_api::Host, stack: &mod_api::ItemStack) -> Option<mod_api::Compound> {
    let nbt = stack.to_nbt(host)?;
    match nbt.get(&"components".into())? {
        mod_api::Tag::Compound(c) => match c.get(&"minecraft:entity_data".into())? {
            mod_api::Tag::Compound(d) => Some(d.clone()),
            _ => None,
        },
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// Entidad de bloque: generación.

/// Estado en memoria de cada spawner activo. El temporizador vive aquí (no en el NBT) para
/// que el chunk no se marque como modificado en cada tick; recargar solo retrasa un ciclo.
struct Timer {
    elapsed: u32,
    seed: u64,
    /// Configuración leída del NBT; se relee cada `CFG_REFRESH` ticks o al cambiarla el mod.
    cfg: SpawnerConfig,
    cfg_age: u32,
    fresh: bool,
    variant: Option<mod_api::Compound>,
    /// Tipo de la criatura, aprendido al generar o contar (evita comparar ids de texto).
    kind: Option<EntityTypeKey>,
    /// Ya se pidió el ticket de carga de chunk.
    held: bool,
    /// Último tick en que se vio (para olvidar spawners descargados).
    seen: u64,
}

type TimerKey = (u64, [i32; 3]);
static TIMERS: LazyLock<Mutex<HashMap<TimerKey, Timer>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Ticks máximos con la configuración en caché (por si algo ajeno, como `/data`, la cambia).
const CFG_REFRESH: u32 = 40;

/// La configuración de este spawner ha cambiado: el próximo tick la relee.
fn invalidate(dim: &str, pos: [i32; 3]) {
    if let Ok(mut t) = TIMERS.lock() {
        if let Some(v) = t.get_mut(&(dim_hash(dim), pos)) {
            v.fresh = false;
        }
    }
}

static SERVER_TICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Hash FNV-1a del id de la dimensión: clave sin reservar memoria en cada tick.
fn dim_hash(dim: &str) -> u64 {
    dim.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

fn timer_elapsed(dim: &str, pos: [i32; 3]) -> u32 {
    TIMERS.lock().ok().and_then(|t| t.get(&(dim_hash(dim), pos)).map(|t| t.elapsed)).unwrap_or(0)
}

fn initial_seed(pos: [i32; 3]) -> u64 {
    0x1234_5678_9ABC_DEF1 ^ (pos[0] as u64).wrapping_mul(0x9E37_79B9) ^ (pos[2] as u64).rotate_left(17) ^ (pos[1] as u64) << 40
}

/// Criaturas del tipo `mob` en el radio del spawner.
fn count_nearby(host: &dyn mod_api::Host, level: mod_api::LevelRef, pos: [i32; 3], mob: &str, radius: i32) -> u32 {
    count_kind(host, level, pos, mob, radius, &mut None)
}

fn count_kind(host: &dyn mod_api::Host, level: mod_api::LevelRef, pos: [i32; 3], mob: &str, radius: i32, kind: &mut Option<EntityTypeKey>) -> u32 {
    let r = f64::from(radius);
    let c = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    let nearby = level.entities_in(host, [c[0] - r, c[1] - r, c[2] - r], [c[0] + r, c[1] + r, c[2] + r]).unwrap_or_default();
    let mut n = 0;
    for e in nearby {
        let Some(k) = e.kind(host) else { continue };
        match *kind {
            Some(known) if known == k => n += 1,
            Some(_) => {}
            None if k.id(host) == mob => {
                *kind = Some(k);
                n += 1;
            }
            None => {}
        }
    }
    n
}

#[mod_api::horizon_part]
impl BlockEntityPart for Spawner {
    /// Lo que ven los clientes del spawner: su configuración y la variante (vista previa).
    fn block_entity_update_tag(&self, event: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<mod_api::Compound> {
        let mut out = mod_api::Compound::new();
        store::write(&store::read(&event.entity.nbt), &mut out);
        store::write_variant(&mut out, store::read_variant(&event.entity.nbt));
        Some(out)
    }

    /// Sin esto el juego no hace tickear a la entidad de bloque.
    fn block_entity_ticks(&self, _: &dyn mod_api::Host, event: &mut mod_api::BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut mod_api::BlockEntityTickEvent<'_>) {
        *event.reply = mod_api::BlockEntityTickReply::Unchanged;
        let pos = event.pos;
        let key = (dim_hash(host.dimension()), pos);
        let now = SERVER_TICKS.load(std::sync::atomic::Ordering::Relaxed);

        // Camino rápido: avanzar el temporizador sin leer el NBT salvo que haya cambiado.
        let (fire, hold) = {
            let Ok(mut timers) = TIMERS.lock() else { return };
            let t = timers.entry(key).or_insert_with(|| Timer {
                elapsed: 0,
                seed: initial_seed(pos),
                cfg: SpawnerConfig::default(),
                cfg_age: 0,
                fresh: false,
                variant: None,
                kind: None,
                held: false,
                seen: now,
            });
            t.seen = now;
            t.cfg_age += 1;
            if !t.fresh || t.cfg_age >= CFG_REFRESH {
                let cfg = store::read(&event.entity.nbt);
                if cfg.mob != t.cfg.mob {
                    t.kind = None;
                }
                t.cfg = cfg;
                t.variant = store::read_variant(&event.entity.nbt);
                t.fresh = true;
                t.cfg_age = 0;
            }
            if !t.cfg.is_configured() {
                return;
            }
            let hold = t.cfg.chunk_load && !t.held;
            t.held |= hold;
            let fire = t.cfg.active && rules::step_timer(&mut t.elapsed, &t.cfg);
            (fire, hold)
        };
        if hold {
            hold_chunk(host, pos);
        }
        if fire {
            try_spawn(host, key);
        }
    }

    /// Dentro de la jaula gira el huevo de la criatura, como el spawner vanilla muestra la suya.
    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        client::draw_cage(host, event);
    }
}

/// Un intento de generación: como mucho una criatura y nunca por encima del máximo.
fn try_spawn(host: &mut dyn ServerHost, key: TimerKey) {
    let Some(keys) = KEYS.get().copied() else { return };
    let Some(level) = host.level(host.dimension()) else { return };
    let pos = key.1;
    let (cfg, variant, mut kind, mut seed) = {
        let Ok(timers) = TIMERS.lock() else { return };
        let Some(t) = timers.get(&key) else { return };
        (t.cfg.clone(), t.variant.clone(), t.kind, t.seed)
    };
    let Some(mob) = cfg.mob.as_deref() else { return };
    let current = count_kind(&*host, level, pos, mob, cfg.radius, &mut kind);
    if rules::has_room(current, &cfg) {
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let span = 2 * cfg.radius.min(4) as u64 + 1;
        let free = |q: [i32; 3]| level.block(&*host, q).is_some_and(|b| keys.air.contains(&b));
        for attempt in 0..8 {
            // Primero cerca del spawner (como el vanilla, a 4 bloques); luego en todo el radio.
            let s = if attempt < 4 { span } else { 2 * cfg.radius as u64 + 1 };
            let h = (s / 2) as i32;
            let dx = (next() % s) as i32 - h;
            let dz = (next() % s) as i32 - h;
            let dy = (next() % 3) as i32 - 1;
            let p = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
            if !free(p) || !free([p[0], p[1] + 1, p[2]]) {
                continue;
            }
            let below = level.block(&*host, [p[0], p[1] - 1, p[2]]);
            if below.is_none_or(|b| keys.air.contains(&b) || keys.liquids.contains(&b)) {
                continue;
            }
            let at = [f64::from(p[0]) + 0.5, f64::from(p[1]), f64::from(p[2]) + 0.5];
            if let Some(e) = level.spawn_mob(host, mob, at, mod_api::SpawnReason::Spawner) {
                if kind.is_none() {
                    kind = e.kind(&*host);
                }
                prepare(host, e, &cfg, variant.as_ref());
                // Humo y llamas del spawner vanilla en la criatura y en el bloque.
                let _ = level.level_event(host, 2004, pos, 0);
                let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(keys.soul_flame), None, [at[0], at[1] + 0.5, at[2]], [0.3, 0.5, 0.3], 0.01, 6);
            }
            break;
        }
    }
    if let Ok(mut timers) = TIMERS.lock() {
        if let Some(t) = timers.get_mut(&key) {
            t.seed = seed;
            t.kind = kind;
        }
    }
}

/// Carga el chunk del spawner con un ticket propio del bloque.
fn hold_chunk(host: &mut dyn ServerHost, pos: [i32; 3]) {
    let (Some(ctrl), Some(level)) = (CONTROLLER.get().copied(), host.level(host.dimension())) else { return };
    if let Some(chunk) = level.chunk_ref(&*host, [pos[0] >> 4, pos[2] >> 4]) {
        chunk.set_mod_forced(host, ctrl, mod_api::TicketOwner::Block(pos), true, false);
    }
}

/// Cada 5 s: suelta los chunks de spawners que ya no existen (rotos, explotados…) o que ya no
/// tienen la mejora, y olvida temporizadores de spawners que no han hecho tick en un rato.
fn housekeeping(host: &mut dyn ServerHost) {
    let now = SERVER_TICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    if now % 100 != 0 {
        return;
    }
    if let Ok(mut t) = TIMERS.lock() {
        t.retain(|_, v| now.saturating_sub(v.seen) < 200);
    }
    let (Some(ctrl), Some(keys)) = (CONTROLLER.get().copied(), KEYS.get().copied()) else { return };
    for dim in ["minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"] {
        let Some(level) = host.level(dim) else { continue };
        let held = level.mod_forced_chunks(&*host, ctrl).unwrap_or_default();
        for (owner, chunk, _) in held {
            let mod_api::TicketOwner::Block(pos) = owner else { continue };
            let alive = level.block(&*host, pos) == Some(keys.spawner_block)
                && host.block_entity(level, pos).and_then(|b| b.data(&*host)).is_some_and(|d| store::read(&d).chunk_load);
            if !alive {
                if let Some(c) = level.chunk_ref(&*host, chunk) {
                    c.set_mod_forced(host, ctrl, owner, false, false);
                }
                if let Ok(mut t) = TIMERS.lock() {
                    if let Some(v) = t.get_mut(&(dim_hash(dim), pos)) {
                        v.held = false;
                    }
                }
            }
        }
    }
}

fn prepare(host: &mut dyn ServerHost, e: mod_api::EntityRef, cfg: &SpawnerConfig, variant: Option<&mod_api::Compound>) {
    if let Some(v) = variant {
        let mut v = v.clone();
        v.remove(&"id".into());
        let _ = e.merge_nbt(host, v);
    }
    if cfg.freeze {
        if let Some(m) = host.mob(e) {
            let _ = m.set_no_ai(host, true);
        }
    }
    if cfg.peaceful {
        let _ = e.add_tag(host, PEACEFUL_TAG);
    }
}

// ---------------------------------------------------------------------------------------------
// Utilidades de objetos.

/// ¿Lleva `stack` el encantamiento `id`?
fn has_enchant(stack: &mod_api::ItemStack, id: &str) -> bool {
    stack.components().is_some_and(|c| patch_has_enchant(c.as_nbt(), id))
}

/// Se busca en el árbol de componentes para no depender del formato exacto.
pub fn patch_has_enchant(patch: &mod_api::Compound, id: &str) -> bool {
    fn walk(t: &mod_api::Tag, id: &str) -> bool {
        match t {
            mod_api::Tag::Compound(c) => c.iter().any(|(k, v)| k.to_string_lossy() == id || walk(v, id)),
            mod_api::Tag::List(l) => l.iter().any(|v| walk(v, id)),
            mod_api::Tag::String(s) => s.to_string_lossy() == id,
            _ => false,
        }
    }
    patch.iter().any(|(k, v)| k.to_string_lossy().contains("enchantments") && walk(v, id))
}

/// `minecraft:sheep_spawn_egg` -> `minecraft:sheep`.
pub fn mob_from_egg(item_id: &str) -> Option<String> {
    let mob = item_id.strip_suffix("_spawn_egg")?;
    Some(if mob.contains(':') { mob.to_owned() } else { format!("minecraft:{mob}") })
}

/// `minecraft:sheep` -> `minecraft:sheep_spawn_egg`.
pub fn egg_of(mob: &str) -> String {
    let (ns, path) = mob.split_once(':').unwrap_or(("minecraft", mob));
    format!("{ns}:{path}_spawn_egg")
}

/// Criatura del `SpawnData` de un spawner vanilla.
fn vanilla_mob(d: &mod_api::Compound) -> Option<String> {
    let mod_api::Tag::Compound(sd) = d.get(&"SpawnData".into())? else { return None };
    let mod_api::Tag::Compound(ent) = sd.get(&"entity".into())? else { return None };
    match ent.get(&"id".into())? {
        mod_api::Tag::String(s) => Some(s.to_string_lossy()),
        _ => None,
    }
}

/// Campos de la criatura que definen su variante (color, tipo, profesión…).
const VARIANT_KEYS: [&str; 9] =
    ["Color", "variant", "Variant", "CatType", "collar_color", "Type", "VillagerData", "Pattern", "DecorItem"];

fn variant_fields(nbt: &mod_api::Compound) -> (Vec<(String, String)>, mod_api::Compound) {
    let mut fields = Vec::new();
    let mut data = mod_api::Compound::new();
    for k in VARIANT_KEYS {
        if let Some(v) = nbt.get(&k.into()) {
            fields.push((k.to_owned(), format!("{v:?}")));
            data.insert(k.into(), v.clone());
        }
    }
    (fields, data)
}

const CUSTOM: &str = "minecraft:custom_data";
const STACK_KEY: &str = "AdvancedSpawner";

/// Configuración guardada en un objeto (Toque de Seda).
fn stack_config(host: &dyn mod_api::Host, stack: &mod_api::ItemStack) -> Option<mod_api::Compound> {
    let nbt = stack.to_nbt(host)?;
    let mod_api::Tag::Compound(c) = nbt.get(&"components".into())? else { return None };
    let mod_api::Tag::Compound(cd) = c.get(&CUSTOM.into())? else { return None };
    match cd.get(&STACK_KEY.into())? {
        mod_api::Tag::Compound(v) => Some(v.clone()),
        _ => None,
    }
}

fn spawner_stack(data: mod_api::Compound) -> Option<mod_api::ItemStack> {
    let mut stack = mod_api::ItemStack::of(KEYS.get()?.spawner_item);
    let inner = mod_api::Tag::compound([(STACK_KEY, mod_api::Tag::Compound(data))]);
    let patch = mod_api::Compound::from_iter([(CUSTOM.into(), inner)]);
    stack.apply_components(&patch).ok()?;
    Some(stack)
}

/// El objeto del spawner restaura su configuración al colocarse.
struct SpawnerItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for SpawnerItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let Some(saved) = stack_config(&*host, event.stack) else { return };
        let Some(player) = event.placer else { return };
        let Some(level) = player.level(&*host) else { return };
        let Some(be) = host.block_entity(level, event.pos) else { return };
        let mut data = be.data(&*host).unwrap_or_default();
        let cfg = store::read(&saved);
        store::write(&cfg, &mut data);
        store::write_variant(&mut data, store::read_variant(&saved));
        let _ = be.replace_data(host, data);
        invalidate(host.dimension(), event.pos);
    }
}

const PEACEFUL_TAG: &str = "advanced_spawners.peaceful";

/// ¿Es `pos` un spawner de este mod y la mano está libre para abrir la interfaz?
fn opens_screen(host: &dyn mod_api::Host, level: Option<mod_api::LevelRef>, click: &mod_api::BlockClick<'_>) -> bool {
    let Some(keys) = KEYS.get() else { return false };
    if click.hand != Hand::Main {
        return false;
    }
    let Some(level) = level else { return false };
    if level.block(host, click.pos) != Some(keys.spawner_block) {
        return false;
    }
    // Con huevo o material en la mano se aplica directamente; con otra cosa se abre la interfaz
    // (salvo agachado, para poder colocar bloques junto al spawner).
    let Some(stack) = click.stack.filter(|s| s.count() > 0) else { return true };
    let id = stack.item().id(host);
    if mob_from_egg(&id).is_some() || MATERIALS.contains(&id.as_str()) {
        return false;
    }
    let crouching = host.entity(click.player_entity_id as u32).and_then(|e| e.is_crouching(host)).unwrap_or(false);
    !crouching
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Clic derecho en el spawner con la mano libre: abre la interfaz.
    fn right_click_block(&self, host: HostSide, event: &mut mod_api::RightClickBlockEvent<'_>) -> mod_api::Flow {
        let opens = match &host {
            HostSide::Client(h) => opens_screen(&**h as &dyn mod_api::Host, h.level(h.dimension()), event.click),
            HostSide::Server(h) => {
                let level = h.player(event.click.player).and_then(|p| p.level(&**h));
                opens_screen(&**h as &dyn mod_api::Host, level, event.click)
            }
        };
        if !opens {
            return mod_api::Flow::Continue;
        }
        if let HostSide::Client(h) = host {
            client::open(h, event.click.pos);
        }
        *event.cancellation_result = InteractionResult::Success;
        mod_api::Flow::Cancel
    }

    fn client_tick_pre(&self, host: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientTickPreEvent) {
        client::tick(host);
    }

    fn screen_render_post(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
        client::render(host, event);
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> mod_api::Flow {
        client::click(host, event)
    }

    fn screen_key_pressed_pre(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> mod_api::Flow {
        client::key(host, event)
    }

    /// Información al mirar un spawner.
    fn gui_render_post(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
        client::hud(host, event);
    }

    /// Llamas de alma alrededor de los spawners configurados y activos.
    fn block_animate_tick(&self, host: &mut dyn mod_api::ClientHost, event: &mut mod_api::BlockAnimateTickEvent<'_>) {
        client::animate(host, event);
    }

    fn server_tick(&self, host: &mut dyn ServerHost, _: &mut mod_api::ServerTickEvent<'_>) {
        souls::sync(host);
        housekeeping(host);
    }

    fn server_stopped(&self, _: &mut dyn ServerHost, _: &mut mod_api::ServerStoppedEvent) {
        // Otro mundo en la misma partida no debe heredar contadores ni temporizadores.
        souls::reset();
        if let Ok(mut t) = TIMERS.lock() {
            t.clear();
        }
    }

    /// Extracción de almas: la criatura muerta con un arma encantada puede dar su Spawner Egg.
    fn living_death(&self, host: &mut dyn ServerHost, event: &mut mod_api::LivingDeathEvent<'_>) -> mod_api::Flow {
        let Some(weapon) = event.weapon else { return mod_api::Flow::Continue };
        if event.kind == "minecraft:player" || !has_enchant(weapon, "advanced_spawners:soul_extraction") {
            return mod_api::Flow::Continue;
        }
        let killer_is_player = host
            .entity(event.source.causing as u32)
            .and_then(|e| e.kind(&*host))
            .is_some_and(|k| k.id(&*host) == "minecraft:player");
        if !killer_is_player {
            return mod_api::Flow::Continue;
        }
        let Some(victim) = host.entity(event.entity) else { return mod_api::Flow::Continue };
        let nbt = victim.nbt(host).unwrap_or_default();
        let (fields, data) = variant_fields(&nbt);
        let key = rules::counter_key(event.kind, &fields);
        if !souls::roll(&key) {
            return mod_api::Flow::Continue;
        }
        let Ok(id) = mod_api::Identifier::parse(&egg_of(event.kind)) else { return mod_api::Flow::Continue };
        let Some(item) = host.item_key(&id) else { return mod_api::Flow::Continue };
        let mut egg = mod_api::ItemStack::of(item);
        let mut ed = data;
        ed.insert("id".into(), mod_api::Tag::String(event.kind.into()));
        let patch = mod_api::Compound::from_iter([("minecraft:entity_data".into(), mod_api::Tag::Compound(ed))]);
        let _ = egg.apply_components(&patch);
        if let (Some(pos), Some(level)) = (victim.position(&*host), host.level(host.dimension())) {
            let _ = level.spawn_item(host, pos[0], pos[1], pos[2], egg, 10);
            if let Some(keys) = KEYS.get().copied() {
                let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(keys.soul_flame), None, [pos[0], pos[1] + 0.6, pos[2]], [0.25, 0.4, 0.25], 0.03, 16);
            }
            let _ = level.play_sound(host, "minecraft:particle.soul_escape", pos, mod_api::SoundSource::Players, 1.0, 1.0);
        }
        mod_api::Flow::Continue
    }

    /// Toque de Seda: el spawner roto conserva toda su configuración. Sin él, suelta un fragmento.
    /// Un spawner vanilla roto con Toque de Seda da un spawner de su criatura; sin él, un fragmento.
    fn block_drops(&self, host: &dyn mod_api::LevelHost, event: &mut mod_api::BlockDropsEvent<'_>) -> mod_api::Flow {
        let block = host.state_block(event.state).unwrap_or_default();
        let ours = block == SPAWNER_ID;
        if !ours && block != "minecraft:spawner" {
            return mod_api::Flow::Continue;
        }
        let Some(keys) = KEYS.get().copied() else { return mod_api::Flow::Continue };
        let silk = event.tool.is_some_and(|t| has_enchant(t, "minecraft:silk_touch"));
        let at = [f64::from(event.pos.x) + 0.5, f64::from(event.pos.y) + 0.5, f64::from(event.pos.z) + 0.5];
        let data = event.block_entity.and_then(|e| host.block_entity_data(e));
        let stack = if silk {
            let mut cfg = data.as_ref().map(store::read).unwrap_or_default();
            let mut saved = mod_api::Compound::new();
            if !ours {
                if let Some(mob) = data.as_ref().and_then(vanilla_mob) {
                    let _ = cfg.set_mob(&mob, "");
                }
            } else if let Some(d) = &data {
                store::write_variant(&mut saved, store::read_variant(d));
            }
            store::write(&cfg, &mut saved);
            spawner_stack(saved)
        } else {
            mod_api::ItemStack::new(keys.fragment, 1)
        };
        // Se sustituye el loot propio del bloque (un fragmento) por lo calculado aquí.
        event.drops.retain(|d| d.stack.item() != keys.fragment);
        if let Some(stack) = stack {
            event.drops.push(mod_api::ItemDrop::new(stack, at, [0.0, 0.1, 0.0], 10));
        }
        mod_api::Flow::Continue
    }

    fn living_change_target(&self, host: &dyn mod_api::Host, event: &mut mod_api::LivingChangeTargetEvent<'_>) -> mod_api::Flow {
        // Lo barato primero: solo importa si el nuevo objetivo es un jugador.
        let Some(target) = *event.new_target else { return mod_api::Flow::Continue };
        if !target.entity().kind(host).is_some_and(|k| k.id(host) == "minecraft:player") {
            return mod_api::Flow::Continue;
        }
        if event.mob.entity().tags(host).is_some_and(|t| t.iter().any(|x| x == PEACEFUL_TAG)) {
            *event.new_target = None;
        }
        mod_api::Flow::Continue
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = CONTROLLER.set(r.register_ticket_controller("spawner_chunks", false));
        let ty = r.block_entity_type("spawner").blocks(&["spawner"]).build();
        // block_entity_part ya adjunta Spawner tambien como parte del bloque (BlockEntityPart incluye
        // BlockPart). Un block_part aparte lo adjunta dos veces y el juego se cierra al arrancar.
        r.block_entity_part(&ty, Spawner).expect("native block entity type");
        let item = r.item_key(SPAWNER_ID);
        let _ = KEYS.set(Keys {
            spawner_item: item,
            spawner_block: r.block_key(SPAWNER_ID),
            fragment: r.item_key("advanced_spawners:spawn_fragment"),
            air: [r.block_key("minecraft:air"), r.block_key("minecraft:cave_air"), r.block_key("minecraft:void_air")],
            liquids: [r.block_key("minecraft:water"), r.block_key("minecraft:lava")],
            soul_flame: r.particle_key("minecraft:soul_fire_flame"),
            enchant: r.particle_key("minecraft:enchant"),
        });
        client::register_keys(r, item);
        r.item_part(item, SpawnerItem);
        let mut payloads = r.payload_handlers();
        let mut view = payloads.registrar("1");
        view.play_to_server_typed::<Request>(mod_api::PayloadId(CH_REQUEST.into()), handle_request);
        let token = view.play_to_client_typed::<View>(mod_api::PayloadId(CH_VIEW.into()), |value, _| {
            client::receive(value);
            Ok(())
        });
        let _ = VIEW_TOKEN.set(token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{Compound, Tag};

    #[test]
    fn egg_ids_map_to_mobs() {
        assert_eq!(mob_from_egg("minecraft:sheep_spawn_egg").as_deref(), Some("minecraft:sheep"));
        assert_eq!(mob_from_egg("mymod:ghoul_spawn_egg").as_deref(), Some("mymod:ghoul"));
        assert_eq!(mob_from_egg("minecraft:diamond"), None);
        assert_eq!(egg_of("minecraft:sheep"), "minecraft:sheep_spawn_egg");
        assert_eq!(egg_of("zombie"), "minecraft:zombie_spawn_egg");
    }

    #[test]
    fn enchant_is_found_in_either_format() {
        let flat = Compound::from_iter([(
            "minecraft:enchantments".into(),
            Tag::compound([("advanced_spawners:soul_extraction", Tag::Int(1))]),
        )]);
        assert!(patch_has_enchant(&flat, "advanced_spawners:soul_extraction"));
        let nested = Compound::from_iter([(
            "minecraft:enchantments".into(),
            Tag::compound([("levels", Tag::compound([("minecraft:silk_touch", Tag::Int(1))]))]),
        )]);
        assert!(patch_has_enchant(&nested, "minecraft:silk_touch"));
        assert!(!patch_has_enchant(&nested, "advanced_spawners:soul_extraction"));
        assert!(!patch_has_enchant(&Compound::new(), "minecraft:silk_touch"));
    }

    #[test]
    fn variant_fields_keep_only_variant_data() {
        let nbt = Compound::from_iter([
            ("Color".into(), Tag::Byte(14)),
            ("Health".into(), Tag::Int(8)),
            ("Pos".into(), Tag::Int(1)),
        ]);
        let (fields, data) = variant_fields(&nbt);
        assert_eq!(fields.len(), 1);
        assert!(data.contains_key(&"Color".into()) && !data.contains_key(&"Health".into()));
    }

    #[test]
    fn vanilla_spawner_mob_is_read() {
        let ent = Tag::compound([("id", Tag::String("minecraft:zombie".into()))]);
        let sd = Tag::compound([("entity", ent)]);
        let data = Compound::from_iter([("SpawnData".into(), sd)]);
        assert_eq!(vanilla_mob(&data).as_deref(), Some("minecraft:zombie"));
        assert_eq!(vanilla_mob(&Compound::new()), None);
    }

    #[test]
    fn view_flags_roundtrip() {
        let mut c = SpawnerConfig::default();
        c.set_mob("minecraft:pig", "").unwrap();
        c.freeze = true;
        c.chunk_load = true;
        c.active = false;
        c.radius = 11;
        c.speed_level = 3;
        let mut v = closed_view();
        v.mob = "minecraft:pig".into();
        v.flags = mod_api::VarInt(flags_of(&c));
        v.radius = mod_api::VarInt(11);
        v.speed = mod_api::VarInt(3);
        let back = config_from_view(&v);
        assert_eq!((back.freeze, back.peaceful, back.chunk_load, back.active), (true, false, true, false));
        assert_eq!((back.radius, back.speed_level, back.mob.as_deref()), (11, 3, Some("minecraft:pig")));
    }

    #[test]
    fn dimension_hash_separates_dimensions() {
        assert_ne!(dim_hash("minecraft:overworld"), dim_hash("minecraft:the_nether"));
        assert_eq!(dim_hash("minecraft:overworld"), dim_hash("minecraft:overworld"));
    }

    #[test]
    fn material_names_are_spanish() {
        assert_eq!(material_name("minecraft:blaze_powder"), "polvo de blaze");
        assert_eq!(material_name("minecraft:unknown_thing"), "unknown thing");
    }
}
