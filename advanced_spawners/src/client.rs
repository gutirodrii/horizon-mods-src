//! Lado cliente: interfaz propia, HUD al mirar un spawner, partículas y el huevo que gira
//! dentro de la jaula. Nada de esto toca el estado del servidor: las acciones viajan como
//! peticiones (`Request`) y el servidor responde con el estado (`View`).
use crate::rules::{SpawnerConfig, MATERIALS};
use crate::screen::{self, ClientKeys, Hit, Row};
use crate::{config_from_view, egg_of, store, Request, View, CH_REQUEST, KEYS, MOD_ID};
use mod_api::{ClientHost, Flow, GuiEntity, ItemKey, Registrar, Text};
use std::sync::{Mutex, OnceLock};

/// Ticks entre sincronizaciones mientras la interfaz está abierta.
const SYNC_EVERY: u32 = 10;
/// Ticks que dura un aviso en la interfaz.
const MESSAGE_TICKS: u32 = 70;
/// Fotogramas entre recuentos de criaturas del HUD.
const HUD_RECOUNT: u32 = 15;

static CLIENT_KEYS: OnceLock<ClientKeys> = OnceLock::new();

pub(crate) fn register_keys(r: &mut dyn Registrar, spawner: ItemKey) {
    let materials = MATERIALS.map(|m| r.item_key(m));
    let icons = Row::ALL.map(|row| r.item_key(row.icon()));
    let eggs = ["minecraft:sheep_spawn_egg", "minecraft:zombie_spawn_egg", "minecraft:cow_spawn_egg", "minecraft:skeleton_spawn_egg"]
        .map(|e| r.item_key(e));
    let _ = CLIENT_KEYS.set(ClientKeys { spawner, materials, icons, eggs });
}

/// Datos de una criatura ya resueltos (nombre traducido, entidad de la vista previa, huevo).
struct MobInfo {
    mob: String,
    name: String,
    entity: GuiEntity,
    egg: Option<ItemKey>,
}

#[derive(Default)]
struct Ui {
    pos: Option<[i32; 3]>,
    cfg: SpawnerConfig,
    have: [u32; MATERIALS.len()],
    creative: bool,
    nearby: u32,
    elapsed: u32,
    /// Ticks desde la última respuesta, para que la barra avance entre sincronizaciones.
    since: u32,
    synced: bool,
    sync_in: u32,
    message: Option<(String, bool, u32)>,
    clock: u32,
    close: bool,
    size: [f32; 2],
    mob: Option<MobInfo>,
    names: Vec<String>,
    hud: Option<Hud>,
}

/// Lo que el HUD recuerda del spawner mirado, para no recontar criaturas cada fotograma.
struct Hud {
    pos: [i32; 3],
    frames: u32,
    nearby: u32,
    cfg: SpawnerConfig,
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);

fn with_ui<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut g = UI.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Ui::default))
}

fn send(host: &dyn ClientHost, action: i32, pos: [i32; 3]) {
    let req = Request {
        action: mod_api::VarInt(action),
        x: mod_api::VarInt(pos[0]),
        y: mod_api::VarInt(pos[1]),
        z: mod_api::VarInt(pos[2]),
    };
    if let Ok(bytes) = mod_api::encode_payload(&req, 64) {
        let _ = host.queue_payload_to_server(&mod_api::PayloadId(CH_REQUEST.into()), mod_api::PayloadBytes(bytes));
    }
}

fn click_sound(host: &dyn ClientHost) {
    let _ = host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.button.click"), 0);
}

pub(crate) fn open(host: &mut dyn ClientHost, pos: [i32; 3]) {
    if !host.mod_screen_open(MOD_ID) {
        return;
    }
    with_ui(|u| {
        u.pos = Some(pos);
        u.synced = false;
        u.sync_in = 0;
        u.message = None;
        u.close = false;
        u.cfg = SpawnerConfig::default();
    });
    send(host, 0, pos);
}

/// Respuesta del servidor.
pub(crate) fn receive(v: View) {
    with_ui(|u| {
        if !v.valid {
            u.close = true;
            return;
        }
        u.cfg = config_from_view(&v);
        for (slot, n) in u.have.iter_mut().zip(v.counts.iter().map(|n| n.0.max(0) as u32).chain(std::iter::repeat(0))) {
            *slot = n;
        }
        u.creative = v.creative;
        u.nearby = v.nearby.0.max(0) as u32;
        u.elapsed = v.elapsed.0.max(0) as u32;
        u.since = 0;
        u.synced = true;
        if !v.message.is_empty() {
            u.message = Some((v.message, v.ok, MESSAGE_TICKS));
        }
    });
}

pub(crate) fn tick(host: &mut dyn ClientHost) {
    let open = host.mod_screen() == Some(MOD_ID);
    let (sync, close) = with_ui(|u| {
        u.clock = u.clock.wrapping_add(1);
        if !open {
            u.pos = None;
            return (None, false);
        }
        u.since = u.since.saturating_add(1);
        if let Some(m) = &mut u.message {
            m.2 = m.2.saturating_sub(1);
            if m.2 == 0 {
                u.message = None;
            }
        }
        let close = std::mem::take(&mut u.close);
        let sync = match (u.pos, u.sync_in) {
            (Some(p), 0) => {
                u.sync_in = SYNC_EVERY;
                Some(p)
            }
            _ => {
                u.sync_in -= 1;
                None
            }
        };
        (sync, close)
    });
    if close {
        host.mod_screen_close(MOD_ID);
        return;
    }
    if let Some(p) = sync {
        send(host, 0, p);
    }
}

/// Nombre traducido de una clave de idioma; `None` si el idioma no la tiene.
fn translate(host: &dyn ClientHost, key: &str) -> Option<String> {
    host.text_string(&Text::translate(key, vec![])).ok().filter(|s| s != key)
}

fn item_name(host: &dyn ClientHost, id: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    translate(host, &format!("item.{ns}.{path}"))
        .or_else(|| translate(host, &format!("block.{ns}.{path}")))
        .unwrap_or_else(|| path.replace('_', " "))
}

fn mob_info(host: &dyn ClientHost, mob: &str, pos: Option<[i32; 3]>) -> MobInfo {
    let (ns, path) = mob.split_once(':').unwrap_or(("minecraft", mob));
    let name = translate(host, &format!("entity.{ns}.{path}")).unwrap_or_else(|| path.replace('_', " "));
    // La variante viene en la copia de la entidad de bloque del cliente.
    let data = pos
        .and_then(|p| host.level(host.dimension()).and_then(|l| host.block_entity(l, p)).and_then(|b| b.data(host)))
        .and_then(|d| store::read_variant(&d))
        .map(|mut v| {
            v.remove(&"id".into());
            v
        })
        .unwrap_or_default();
    let egg = mod_api::Identifier::parse(&egg_of(mob)).ok().and_then(|id| host.item_key(&id));
    MobInfo { mob: mob.to_owned(), name, entity: GuiEntity::Kind { kind: mob.to_owned(), data }, egg }
}

pub(crate) fn render(host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let Some(keys) = CLIENT_KEYS.get() else { return };
    let size = event.draw.size();
    let mouse = event.screen.mouse;
    let partial = event.screen.partial_tick;
    with_ui(|u| {
        u.size = size;
        if u.names.is_empty() {
            u.names = MATERIALS.iter().map(|m| item_name(host, m)).collect();
        }
        let mob = u.cfg.mob.clone();
        if let Some(mob) = &mob {
            if u.mob.as_ref().is_none_or(|m| m.mob != *mob) {
                u.mob = Some(mob_info(host, mob, u.pos));
            }
        }
        let interval = u.cfg.interval_ticks().max(1);
        let progress = if u.synced && u.cfg.active {
            (((u.elapsed + u.since) % interval) as f32 + partial) / interval as f32
        } else {
            0.0
        };
        let names = &u.names;
        let material_name = |i: usize| names.get(i).cloned().unwrap_or_default();
        let info = u.mob.as_ref().filter(|m| Some(&m.mob) == mob.as_ref());
        let model = screen::Model {
            cfg: &u.cfg,
            mob_name: info.map_or("", |m| m.name.as_str()),
            have: u.have,
            creative: u.creative,
            nearby: u.nearby,
            progress,
            message: u.message.as_ref().map(|(t, ok, left)| (t.as_str(), *ok, *left as f32 / MESSAGE_TICKS as f32)),
            keys,
            entity: info.map(|m| &m.entity),
            egg: info.and_then(|m| m.egg),
            clock: u.clock as f32 + partial,
            material_name: &material_name,
        };
        screen::render(event.draw, size, mouse, &model);
    });
}

pub(crate) fn click(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if event.button != 0 {
        return Flow::Cancel;
    }
    let (hit, pos, configured) = with_ui(|u| (screen::hit(&screen::layout(u.size), event.screen.mouse), u.pos, u.cfg.is_configured()));
    let Some(pos) = pos else { return Flow::Cancel };
    match hit {
        Hit::Close => {
            click_sound(host);
            with_ui(|u| u.close = true);
        }
        Hit::Toggle if configured => {
            click_sound(host);
            send(host, crate::ACTION_TOGGLE, pos);
        }
        Hit::Button(u) if configured => {
            click_sound(host);
            send(host, u.code(), pos);
        }
        _ => {}
    }
    Flow::Cancel
}

/// La tecla de inventario cierra la interfaz, como en cualquier contenedor.
pub(crate) fn key(host: &dyn ClientHost, event: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if matches!(event.key, "key.keyboard.e" | "e" | "E") {
        with_ui(|u| u.close = true);
        return Flow::Cancel;
    }
    Flow::Continue
}

// ---------------------------------------------------------------------------------------------
// HUD al mirar un spawner.

pub(crate) fn hud(host: &dyn ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
    if event.gui_hidden || host.mod_screen().is_some() {
        return;
    }
    let (Some(keys), Some(ck)) = (KEYS.get(), CLIENT_KEYS.get()) else { return };
    let Some(mod_api::CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else {
        with_ui(|u| u.hud = None);
        return;
    };
    let pos = [pos.x, pos.y, pos.z];
    let Some(level) = host.level(host.dimension()) else { return };
    if level.block(host, pos) != Some(keys.spawner_block) {
        with_ui(|u| u.hud = None);
        return;
    }
    with_ui(|u| {
        // Releer la configuración y recontar solo cada pocos fotogramas.
        let stale = u.hud.as_ref().is_none_or(|h| h.pos != pos || h.frames >= HUD_RECOUNT);
        if stale {
            let cfg = host.block_entity(level, pos).and_then(|b| b.data(host)).map(|d| store::read(&d)).unwrap_or_default();
            let nearby = cfg.mob.as_deref().map_or(0, |m| crate::count_nearby(host, level, pos, m, cfg.radius));
            u.hud = Some(Hud { pos, frames: 0, nearby, cfg });
        }
        let Some(h) = u.hud.as_mut() else { return };
        h.frames += 1;
        let cfg = h.cfg.clone();
        let nearby = h.nearby;
        if let Some(mob) = &cfg.mob {
            if u.mob.as_ref().is_none_or(|m| m.mob != *mob) {
                u.mob = Some(mob_info(host, mob, Some(pos)));
            }
        }
        let d = &mut *event.batch;
        let size = d.size();
        let x = (size[0] / 2.0 + 14.0).floor();
        let y = (size[1] / 2.0 - 16.0).floor();
        let info = u.mob.as_ref().filter(|m| Some(&m.mob) == cfg.mob.as_ref());
        let (title, line) = match info {
            Some(m) if cfg.is_configured() => {
                let state = if !cfg.active {
                    "§7En pausa".to_owned()
                } else if nearby >= cfg.max_entities() {
                    format!("§6{nearby}/{} · al límite", cfg.max_entities())
                } else {
                    format!("§a{nearby}/{}§7 · cada {} s", cfg.max_entities(), cfg.interval_secs())
                };
                (m.name.clone(), state)
            }
            _ => ("Spawner vacío".to_owned(), "§7Usa un Spawner Egg".to_owned()),
        };
        let hint = "§8Clic derecho: abrir";
        let w = [d.text_width(&title), d.text_width(&line), d.text_width(hint)].into_iter().fold(0.0f32, f32::max) + 28.0;
        d.fill([x, y, w, 34.0], 0xB0_0B_0D_14);
        d.fill([x, y, 2.0, 34.0], 0xFF_4F_D8_E8);
        let icon = info.and_then(|m| m.egg).unwrap_or(ck.spawner);
        d.item(icon, [x + 6.0, y + 9.0], 16.0);
        d.text(&title, [x + 26.0, y + 3.0], 0xFF_E8_EE_F5, true);
        d.text(&line, [x + 26.0, y + 13.0], 0xFF_FF_FF_FF, true);
        d.text(hint, [x + 26.0, y + 23.0], 0xFF_FF_FF_FF, false);
    });
}

// ---------------------------------------------------------------------------------------------
// Mundo: partículas y la jaula.

pub(crate) fn animate(host: &mut dyn ClientHost, event: &mut mod_api::BlockAnimateTickEvent<'_>) {
    use mod_api::RandomSource;
    let Some(keys) = KEYS.get().copied() else { return };
    if event.state.block() != keys.spawner_block {
        return;
    }
    let Some(level) = host.level(host.dimension()) else { return };
    let cfg = host.block_entity(level, event.pos).and_then(|b| b.data(&*host)).map(|d| store::read(&d)).unwrap_or_default();
    if !cfg.is_configured() || !cfg.active {
        return;
    }
    let r = &mut *event.random;
    let [x, y, z] = event.pos.map(f64::from);
    for _ in 0..2 {
        let at = [x + 0.2 + r.next_double() * 0.6, y + 0.2 + r.next_double() * 0.6, z + 0.2 + r.next_double() * 0.6];
        let _ = host.add_particle(&mod_api::ParticleOptions::simple(keys.soul_flame), at, [0.0, 0.01, 0.0]);
    }
}

/// Dentro de la jaula gira el huevo de la criatura, más rápido cuanto más nivel de velocidad.
pub(crate) fn draw_cage(host: &dyn ClientHost, event: &mut mod_api::BlockEntitySubmitEvent<'_>) {
    let cfg = store::read(&event.entity.nbt);
    let d = &mut *event.draw;
    if let Some(mob) = cfg.mob.as_deref() {
        let egg = mod_api::Identifier::parse(&egg_of(mob)).ok().and_then(|id| host.item_key(&id));
        if let Some(egg) = egg {
            d.set_light(0x00F0_00F0);
            d.push();
            if cfg.active {
                d.spin([0.0, 1.0, 0.0], [0.5, 0.5, 0.5], 3.0 + f32::from(cfg.speed_level) * 1.5, 0.0);
            }
            d.translate([0.5, 0.45, 0.5]);
            d.scale([0.6, 0.6, 0.6]);
            let _ = d.item(&mod_api::ItemStack::of(egg), mod_api::ItemDisplayContext::Fixed, None, 0);
            d.still();
            d.pop();
        }
    }
    d.keep();
}
