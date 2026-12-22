//! Lado cliente: los clics con la varita, la previsualización fantasma, los contadores y el panel.
//!
//! El cliente solo previsualiza y pide; quien construye (y gasta el material) es el servidor.
use crate::config;
use crate::gui::{self, Counters, Texts};
use crate::net::{BUILD_CHANNEL, BuildRequest};
use crate::plan::{self, Params, Plan, Status};
use crate::server::WAND_ID;
use crate::shape::{Mode, Pos, Plane, Shape, target_of_click};
use crate::world::{GameWorld, plain_stack, usable_material};
use mod_api::{
    BlockKey, BlockState, ClientHost, CrosshairTarget, Flow, Hand, HostBlockStates,
    InteractionKey, InteractionAttempt, InteractionKeyMappingTriggeredEvent, RenderLevelStage,
    RenderLevelStageEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenRenderPostEvent, SoundPlay, StateConstraint, WorldDepth, WorldLine, WorldQuad,
};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

pub const MOD_ID: &str = crate::MOD_ID;

/// Ids de las teclas del mod y su tecla por defecto.
pub const KEYS: [(&str, &str, &str); 4] = [
    ("panel", "building_wand.key.panel", "key.keyboard.v"),
    ("confirm", "building_wand.key.confirm", "key.keyboard.enter"),
    ("cancel", "building_wand.key.cancel", "key.keyboard.x"),
    ("mode", "building_wand.key.mode", "key.keyboard.r"),
];

/// Cuadrados fantasma que se dibujan como mucho por frame.
const QUAD_BUDGET: usize = 3000;
/// Marcas de «ocupado» que se dibujan como mucho.
const CROSS_BUDGET: usize = 160;
/// Cada cuántos ticks se refresca el inventario y el plan aunque nada se mueva.
const REFRESH_TICKS: u64 = 5;
/// Ticks sin la varita en la mano tras los que se olvida la selección.
const FORGET_TICKS: u64 = 400;
/// Ticks que se queda un aviso en pantalla.
const FLASH_TICKS: u64 = 70;

/// Un material del inventario.
#[derive(Clone)]
struct Material {
    id: String,
    name: String,
    count: u32,
    block: BlockKey,
}

#[derive(Clone, PartialEq)]
struct Signature {
    shape: Option<Shape>,
    replace: bool,
    material: Option<String>,
    available: Option<u32>,
    limits: config::Limits,
    eye: [i64; 3],
    tick: u64,
}

struct State {
    tick: u64,
    mode: Mode,
    a: Option<Pos>,
    b: Option<Pos>,
    plane: Plane,
    replace: bool,
    material: Option<String>,
    materials: Vec<Material>,
    materials_tick: u64,
    last_held: u64,
    cache: Option<(Signature, Option<Plan>)>,
    /// Color medio de cada cara (abajo, arriba, norte, sur, oeste, este) de un estado.
    colors: HashMap<(BlockState, [i32; 3]), [[u8; 3]; 6]>,
    sprites_version: u64,
    flash: Option<(String, u64)>,
    gui_size: [f32; 2],
    gui_close: bool,
    texts: Option<Texts>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tick: 0,
            mode: Mode::default(),
            a: None,
            b: None,
            plane: Plane::default(),
            replace: false,
            material: None,
            materials: Vec::new(),
            materials_tick: 0,
            last_held: 0,
            cache: None,
            colors: HashMap::new(),
            sprites_version: 0,
            flash: None,
            gui_size: [0.0; 2],
            gui_close: false,
            texts: None,
        }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(State::default))
}

// ------------------------------------------------------------------------------------------ utilidades

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).filter(|s| s != key).unwrap_or_else(|| key.to_owned())
}

/// Un texto del idioma donde `{0}`, `{1}`... son los argumentos.
fn trf(host: &dyn ClientHost, key: &str, args: &[String]) -> String {
    let mut text = tr(host, key);
    for (i, a) in args.iter().enumerate() {
        text = text.replace(&format!("{{{i}}}"), a);
    }
    text
}

fn block_name(host: &dyn ClientHost, id: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    host.translate(&format!("block.{ns}.{path}"))
        .filter(|s| !s.starts_with("block."))
        .unwrap_or_else(|| path.replace('_', " "))
}

fn click_sound(host: &dyn ClientHost) {
    let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
}

fn flash(host: &dyn ClientHost, key: &str, args: &[String]) {
    let text = trf(host, key, args);
    state(|s| s.flash = Some((text, s.tick + FLASH_TICKS)));
}

fn holding_wand(host: &dyn ClientHost) -> bool {
    [Hand::Main, Hand::Off].into_iter().any(|hand| {
        host.local_held_stack(hand)
            .is_some_and(|s| s.item().id(host) == WAND_ID)
    })
}

fn hand_holds_wand(host: &dyn ClientHost, hand: Hand) -> bool {
    host.local_held_stack(hand)
        .is_some_and(|s| s.item().id(host) == WAND_ID)
}

fn eye(host: &dyn ClientHost) -> Option<[f64; 3]> {
    host.local_player()?.entity().eye_position(host)
}

fn creative(host: &dyn ClientHost) -> bool {
    host.local_player()
        .and_then(|p| p.is_creative(host))
        .unwrap_or(false)
}

fn clear_selection() {
    state(|s| {
        s.a = None;
        s.b = None;
        s.cache = None;
    });
}

// ------------------------------------------------------------------------------------------ materiales

/// Los bloques del inventario que sirven de material, juntando las pilas del mismo.
fn read_materials(host: &dyn ClientHost) -> Vec<Material> {
    let Some(player) = host.local_player() else {
        return Vec::new();
    };
    let mut list: Vec<Material> = Vec::new();
    let mut skipped: HashSet<String> = HashSet::new();
    // `inventory_slots` es solo del servidor; en el cliente se lee `inventory` (el inventario local).
    for stack in player.inventory(host).unwrap_or_default() {
        if !plain_stack(&stack) {
            continue;
        }
        let item = stack.item();
        let id = item.id(host);
        if let Some(m) = list.iter_mut().find(|m| m.id == id) {
            m.count += stack.count();
            continue;
        }
        if skipped.contains(&id) {
            continue;
        }
        let Some(block) = host.item_block(item) else {
            skipped.insert(id);
            continue;
        };
        let block_id = block.id(host);
        if !usable_material(&block_id) {
            skipped.insert(id);
            continue;
        }
        list.push(Material {
            name: block_name(host, &block_id),
            id,
            count: stack.count(),
            block,
        });
    }
    list
}

/// Refresca la lista y mantiene un material elegido válido.
fn refresh_materials(host: &dyn ClientHost) {
    let list = read_materials(host);
    // Al empezar, el bloque que se lleva en la mano libre.
    let held = [Hand::Off, Hand::Main].into_iter().find_map(|hand| {
        let id = host.local_held_stack(hand)?.item().id(host);
        list.iter().any(|m| m.id == id).then_some(id)
    });
    state(|s| {
        let keep = s
            .material
            .as_ref()
            .is_some_and(|id| list.iter().any(|m| &m.id == id));
        if !keep {
            s.material = held.or_else(|| list.first().map(|m| m.id.clone()));
        }
        s.materials = list;
        s.materials_tick = s.tick;
    });
}

fn selected_material() -> Option<Material> {
    state(|s| {
        let id = s.material.as_ref()?;
        s.materials.iter().find(|m| &m.id == id).cloned()
    })
}

fn step_material(delta: i32) {
    state(|s| {
        if s.materials.is_empty() {
            return;
        }
        let n = s.materials.len() as i32;
        let at = s
            .material
            .as_ref()
            .and_then(|id| s.materials.iter().position(|m| &m.id == id))
            .unwrap_or(0) as i32;
        let next = (at + delta).rem_euclid(n) as usize;
        s.material = Some(s.materials[next].id.clone());
        s.cache = None;
    });
}

// ------------------------------------------------------------------------------------------ el plan

fn current_shape() -> Option<Shape> {
    state(|s| Some(Shape::new(s.mode, s.a?, s.b?, s.plane)))
}

/// El plan de la selección actual (con caché).
fn current_plan(host: &dyn ClientHost) -> Option<Plan> {
    let shape = current_shape()?;
    let eye = eye(host)?;
    let creative = creative(host);
    let material = selected_material();
    let limits = config::limits();
    let available = if creative {
        None
    } else {
        Some(material.as_ref().map_or(0, |m| m.count))
    };
    let (replace, tick) = state(|s| (s.replace, s.tick / REFRESH_TICKS));
    let sig = Signature {
        shape: Some(shape),
        replace,
        material: material.as_ref().map(|m| m.id.clone()),
        available,
        limits,
        eye: eye.map(|v| (v * 2.0).round() as i64),
        tick,
    };
    if let Some(cached) = state(|s| {
        s.cache
            .as_ref()
            .filter(|(old, _)| *old == sig)
            .map(|(_, plan)| plan.clone())
    }) {
        return cached;
    }
    let level = host.local_player()?.level(host)?;
    let target = material
        .as_ref()
        .map(|m| m.block)
        .or_else(|| host.block_key("minecraft:air"))?;
    let world = GameWorld {
        host,
        level,
        target,
        check_block_entities: false,
    };
    let plan = plan::compute(
        &world,
        &Params {
            shape,
            replace,
            limits,
            eye,
            available,
        },
    );
    state(|s| s.cache = Some((sig, Some(plan.clone()))));
    Some(plan)
}

// ------------------------------------------------------------------------------------------ acciones

fn set_point(host: &dyn ClientHost) {
    let Some(CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target() else {
        return;
    };
    let replace = state(|s| s.replace);
    let point = target_of_click([pos.x, pos.y, pos.z], hit.face, replace);
    let Some(eye) = eye(host) else { return };
    if !plan::in_range(eye, point, config::limits().max_distance) {
        flash(host, "building_wand.msg.out_of_range", &[]);
        return;
    }
    let yaw = host
        .local_player()
        .and_then(|p| p.entity().rotation(host))
        .map_or(0.0, |r| r[0]);
    let second = state(|s| {
        if s.a.is_some() && s.b.is_none() {
            s.b = Some(point);
            s.plane = Plane::from_yaw(yaw);
            true
        } else {
            s.a = Some(point);
            s.b = None;
            false
        }
    });
    state(|s| s.cache = None);
    click_sound(host);
    flash(host, if second { "building_wand.msg.second" } else { "building_wand.msg.first" }, &[]);
}

fn cancel(host: &dyn ClientHost) {
    let had = state(|s| s.a.is_some());
    clear_selection();
    if had {
        click_sound(host);
        flash(host, "building_wand.msg.cancelled", &[]);
    }
}

/// Pide al servidor que construya lo previsualizado.
fn confirm(host: &dyn ClientHost) {
    let Some(shape) = current_shape() else {
        flash(host, "building_wand.msg.select_first", &[]);
        return;
    };
    let Some(material) = selected_material() else {
        flash(host, "building_wand.msg.no_material", &[]);
        return;
    };
    let plan = current_plan(host);
    if plan.as_ref().is_none_or(|p| p.placeable_count() == 0) {
        flash(host, "building_wand.msg.nothing", &[]);
        return;
    }
    let replace = state(|s| s.replace) && config::limits().allow_replace;
    let request = BuildRequest::new(&shape, &material.id, replace);
    let Ok(bytes) = mod_api::encode_payload(&request, 512) else {
        return;
    };
    if host
        .queue_payload_to_server(&mod_api::PayloadId(BUILD_CHANNEL.into()), mod_api::PayloadBytes(bytes))
        .is_ok()
    {
        click_sound(host);
        clear_selection();
        state(|s| s.materials_tick = 0);
    }
}

fn open_gui(host: &mut dyn ClientHost) {
    refresh_materials(host);
    let texts = load_texts(host);
    if host.mod_screen_open(MOD_ID) {
        state(|s| {
            s.texts = Some(texts);
            s.gui_close = false;
        });
    }
}

fn cycle_mode(host: &dyn ClientHost) {
    state(|s| {
        s.mode = s.mode.next();
        s.cache = None;
    });
    click_sound(host);
}

fn set_mode(mode: Mode) {
    state(|s| {
        if s.mode != mode {
            s.mode = mode;
            s.cache = None;
        }
    });
}

// ------------------------------------------------------------------------------------------ hooks

/// Cada tick: teclas, inventario y olvido de la selección.
pub fn tick(host: &mut dyn ClientHost) {
    let now = state(|s| {
        s.tick += 1;
        s.tick
    });
    if state(|s| std::mem::take(&mut s.gui_close)) {
        host.mod_screen_close(MOD_ID);
    }
    if !host.playing() {
        return;
    }
    let pressed: Vec<&str> = KEYS
        .iter()
        .map(|(id, _, _)| *id)
        .filter(|id| host.consume_click(MOD_ID, id))
        .collect();
    let holding = holding_wand(host);
    if holding {
        state(|s| s.last_held = now);
        if state(|s| now.saturating_sub(s.materials_tick) >= REFRESH_TICKS || s.materials.is_empty()) {
            refresh_materials(host);
        }
        for id in pressed {
            match id {
                "panel" => open_gui(host),
                "confirm" => confirm(host),
                "cancel" => cancel(host),
                "mode" => cycle_mode(host),
                _ => {}
            }
        }
    } else if state(|s| s.a.is_some() && now.saturating_sub(s.last_held) > FORGET_TICKS) {
        clear_selection();
    }
}

/// El uso y el ataque con la varita: clic derecho fija puntos o abre el panel; clic izquierdo cancela.
pub fn interaction(host: &mut dyn ClientHost, event: &mut InteractionKeyMappingTriggeredEvent) -> Flow {
    if event.attempt != InteractionAttempt::Press || host.mod_screen().is_some() {
        return Flow::Continue;
    }
    match event.key {
        InteractionKey::Use if hand_holds_wand(host, event.hand) => {
            match host.crosshair_target() {
                Some(CrosshairTarget::Block { .. }) => set_point(host),
                _ => open_gui(host),
            }
            event.swing_hand = false;
            Flow::Cancel
        }
        InteractionKey::Attack if hand_holds_wand(host, Hand::Main) && state(|s| s.a.is_some()) => {
            cancel(host);
            event.swing_hand = false;
            Flow::Cancel
        }
        _ => Flow::Continue,
    }
}

// ------------------------------------------------------------------------------------------ el dibujo

/// Las seis caras de un bloque: (normal, ejes de las esquinas).
fn face_corners(pos: Pos, side: usize, push: f64) -> [[f64; 3]; 4] {
    let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
    let (axis, hi) = match side {
        0 => (1, false),
        1 => (1, true),
        2 => (2, false),
        3 => (2, true),
        4 => (0, false),
        _ => (0, true),
    };
    let (u, v) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let plane = p[axis] + if hi { 1.0 + push } else { -push };
    let corner = |du: f64, dv: f64| {
        let mut c = [0.0; 3];
        c[axis] = plane;
        c[u] = p[u] + du;
        c[v] = p[v] + dv;
        c
    };
    [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)]
}

const NORMALS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

fn faces_camera(pos: Pos, side: usize, camera: [f64; 3]) -> bool {
    let n = NORMALS[side];
    let axis = n.iter().position(|v| *v != 0).unwrap_or(1);
    let at = f64::from(pos[axis]) + if n[axis] > 0 { 1.0 } else { 0.0 };
    if n[axis] > 0 { camera[axis] > at } else { camera[axis] < at }
}

fn box_lines(pos: Pos, color: u32, width: f32, grow: f64) -> Vec<WorldLine> {
    let lo = [
        f64::from(pos[0]) - grow,
        f64::from(pos[1]) - grow,
        f64::from(pos[2]) - grow,
    ];
    let hi = [lo[0] + 1.0 + 2.0 * grow, lo[1] + 1.0 + 2.0 * grow, lo[2] + 1.0 + 2.0 * grow];
    let c = |x: usize, y: usize, z: usize| {
        [
            if x == 0 { lo[0] } else { hi[0] },
            if y == 0 { lo[1] } else { hi[1] },
            if z == 0 { lo[2] } else { hi[2] },
        ]
    };
    let mut out = Vec::new();
    for (a, b) in [
        ((0, 0, 0), (1, 0, 0)),
        ((0, 0, 1), (1, 0, 1)),
        ((0, 1, 0), (1, 1, 0)),
        ((0, 1, 1), (1, 1, 1)),
        ((0, 0, 0), (0, 1, 0)),
        ((1, 0, 0), (1, 1, 0)),
        ((0, 0, 1), (0, 1, 1)),
        ((1, 0, 1), (1, 1, 1)),
        ((0, 0, 0), (0, 0, 1)),
        ((1, 0, 0), (1, 0, 1)),
        ((0, 1, 0), (0, 1, 1)),
        ((1, 1, 0), (1, 1, 1)),
    ] {
        out.push(WorldLine::new(
            c(a.0, a.1, a.2),
            c(b.0, b.1, b.2),
            color,
            width,
            WorldDepth::ThroughWalls,
        ));
    }
    out
}

/// Una equis sobre el bloque: «aquí no se puede construir».
fn cross_lines(pos: Pos, camera: [f64; 3], color: u32) -> Vec<WorldLine> {
    let centre = [
        f64::from(pos[0]) + 0.5,
        f64::from(pos[1]) + 0.5,
        f64::from(pos[2]) + 0.5,
    ];
    let d = [camera[0] - centre[0], camera[1] - centre[1], camera[2] - centre[2]];
    let axis = (0..3)
        .max_by(|a, c| d[*a].abs().total_cmp(&d[*c].abs()))
        .unwrap_or(1);
    let plane = centre[axis] + if d[axis] >= 0.0 { 0.505 } else { -0.505 };
    let (u, v) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let pt = |du: f64, dv: f64| {
        let mut p = [0.0; 3];
        p[axis] = plane;
        p[u] = centre[u] + du;
        p[v] = centre[v] + dv;
        p
    };
    vec![
        WorldLine::new(pt(-0.35, -0.35), pt(0.35, 0.35), color, 2.0, WorldDepth::ThroughWalls),
        WorldLine::new(pt(-0.35, 0.35), pt(0.35, -0.35), color, 2.0, WorldDepth::ThroughWalls),
    ]
}

/// El color medio de cada cara del bloque (con su tinte de bioma).
fn face_colors(host: &dyn ClientHost, block: BlockKey, pos: Pos) -> [[u8; 3]; 6] {
    let version = host.block_sprites_version();
    let Ok(st) = BlockState::of(&host.block_states(), block, &[] as &[StateConstraint]) else {
        return [[170; 3]; 6];
    };
    // Los bloques con tinte dependen del sitio; los demás, no.
    let cached = state(|s| {
        if s.sprites_version != version {
            s.sprites_version = version;
            s.colors.clear();
        }
        s.colors.get(&(st, pos)).copied().or_else(|| s.colors.get(&(st, [0; 3])).copied())
    });
    if let Some(c) = cached {
        return c;
    }
    let mut colors = [[170u8; 3]; 6];
    let mut tinted = false;
    if let Some(sprites) = host.block_sprites(&[st]).into_iter().next().flatten() {
        // El orden de `Direction`: abajo, arriba, norte, sur, oeste, este.
        for (i, faces) in sprites.sides.iter().enumerate() {
            let Some(face) = faces.first() else { continue };
            let Some(pixels) = host
                .sprite_pixels(&[face.sprite])
                .ok()
                .and_then(|mut v| v.pop().flatten())
            else {
                continue;
            };
            let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
            for px in pixels.as_chunks::<4>().0 {
                if px[3] > 8 {
                    r += u64::from(px[0]);
                    g += u64::from(px[1]);
                    b += u64::from(px[2]);
                    n += 1;
                }
            }
            if n == 0 {
                continue;
            }
            let mut c = [(r / n) as u8, (g / n) as u8, (b / n) as u8];
            if face.tint_index >= 0 {
                tinted = true;
                if let Some(t) = host.block_tint_color(st, face.tint_index, pos) {
                    let m = [(t >> 16) & 0xFF, (t >> 8) & 0xFF, t & 0xFF];
                    for k in 0..3 {
                        c[k] = ((u32::from(c[k]) * m[k]) / 255) as u8;
                    }
                }
            }
            colors[i] = c;
        }
    }
    state(|s| {
        s.colors.insert((st, if tinted { pos } else { [0; 3] }), colors);
    });
    colors
}

fn argb(rgb: [u8; 3], alpha: u32, reddish: bool) -> u32 {
    let [mut r, mut g, mut b] = rgb;
    if reddish {
        r = (f32::from(r) * 0.4 + 255.0 * 0.6) as u8;
        g = (f32::from(g) * 0.3) as u8;
        b = (f32::from(b) * 0.3) as u8;
    }
    (alpha << 24) | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

pub fn render(host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
    if event.stage != RenderLevelStage::AfterLevel || !host.playing() || !holding_wand(host) {
        return;
    }
    let (a, b) = state(|s| (s.a, s.b));
    let camera = event.view.camera;
    let mut lines: Vec<WorldLine> = Vec::new();
    let mut quads: Vec<WorldQuad> = Vec::new();

    if let Some(a) = a {
        lines.extend(box_lines(a, 0xFF_FF_D0_40, 2.5, 0.01));
    }
    if let Some(b) = b {
        lines.extend(box_lines(b, 0xFF_40_E0_FF, 2.5, 0.01));
    }

    if let Some(plan) = current_plan(host) {
        let material = selected_material();
        let planned: HashSet<Pos> = plan
            .entries
            .iter()
            .filter(|e| matches!(e.status, Status::Ok | Status::NoMaterial))
            .map(|e| e.pos)
            .collect();
        let mut crosses = 0;
        for e in &plan.entries {
            match e.status {
                Status::Ok | Status::NoMaterial => {
                    let reddish = e.status == Status::NoMaterial;
                    let colors = material
                        .as_ref()
                        .map_or([[170u8; 3]; 6], |m| face_colors(host, m.block, e.pos));
                    for side in 0..6 {
                        let n = NORMALS[side];
                        let next = [e.pos[0] + n[0], e.pos[1] + n[1], e.pos[2] + n[2]];
                        if planned.contains(&next) || !faces_camera(e.pos, side, camera) {
                            continue;
                        }
                        if quads.len() >= QUAD_BUDGET {
                            break;
                        }
                        let alpha = if reddish { 0xA0 } else { 0x88 };
                        quads.push(WorldQuad::new(
                            face_corners(e.pos, side, 0.002),
                            argb(colors[side], alpha, reddish),
                            WorldDepth::Tested,
                        ));
                    }
                    let (color, width) = if reddish {
                        (0xE0_FF_50_50, 2.0)
                    } else if e.replaces {
                        (0xE0_FF_B0_40, 2.0)
                    } else {
                        (0x90_FF_FF_FF, 1.0)
                    };
                    if plan.valid <= 64 || reddish {
                        lines.extend(box_lines(e.pos, color, width, 0.003));
                    }
                }
                Status::Occupied if crosses < CROSS_BUDGET => {
                    crosses += 1;
                    lines.extend(cross_lines(e.pos, camera, 0xF0_FF_30_30));
                }
                _ => {}
            }
        }
    }
    if !quads.is_empty() {
        let _ = event.draw.quads(&quads);
    }
    if !lines.is_empty() {
        let _ = event.draw.lines(&lines);
    }
}

// ------------------------------------------------------------------------------------------ el HUD

fn key_label(host: &dyn ClientHost, id: &str) -> String {
    host.mod_input_glyph(MOD_ID, id)
        .map_or_else(|| "?".to_owned(), |g| g.label().to_owned())
}

pub fn hud(host: &dyn ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
    if event.gui_hidden || host.mod_screen().is_some() || !host.playing() || !holding_wand(host) {
        return;
    }
    let (mode, a, b, replace, tick, flash) =
        state(|s| (s.mode, s.a, s.b, s.replace, s.tick, s.flash.clone()));
    let material = selected_material();
    let mut lines: Vec<(String, u32)> = Vec::new();
    let mat = material
        .as_ref()
        .map_or_else(|| tr(host, "building_wand.gui.no_material"), |m| format!("{} ×{}", m.name, m.count));
    lines.push((
        format!(
            "§f{} §7· §f{}{}",
            tr(host, &format!("building_wand.mode.{}", mode.key())),
            mat,
            if replace { format!(" §7· §6{}", tr(host, "building_wand.gui.replace")) } else { String::new() }
        ),
        0xFF_FF_FF_FF,
    ));
    match (a, b) {
        (None, _) => lines.push((format!("§7{}", tr(host, "building_wand.hud.pick_first")), 0)),
        (Some(_), None) => lines.push((format!("§7{}", tr(host, "building_wand.hud.pick_second")), 0)),
        (Some(_), Some(_)) => {
            if let Some(plan) = current_plan(host) {
                let avail = plan
                    .available
                    .map_or_else(|| tr(host, "building_wand.gui.creative"), |n| n.to_string());
                let missing_color = if plan.missing > 0 { "§c" } else { "§7" };
                lines.push((
                    format!(
                        "§7{}: §f{} §7· {}: §f{} §7· {}: {}{} §7· {}: §f{}/{}",
                        tr(host, "building_wand.gui.needed"),
                        plan.valid,
                        tr(host, "building_wand.gui.available"),
                        avail,
                        tr(host, "building_wand.gui.missing"),
                        missing_color,
                        plan.missing,
                        tr(host, "building_wand.gui.valid"),
                        plan.valid,
                        plan.total,
                    ),
                    0,
                ));
                let mut notes = Vec::new();
                if plan.omitted > 0 {
                    notes.push(trf(host, "building_wand.hud.omitted", &[plan.omitted.to_string()]));
                }
                if plan.out_of_range > 0 {
                    notes.push(trf(host, "building_wand.hud.out_of_range", &[plan.out_of_range.to_string()]));
                }
                if plan.occupied > 0 {
                    notes.push(trf(host, "building_wand.hud.occupied", &[plan.occupied.to_string()]));
                }
                if plan.too_big {
                    notes.push(tr(host, "building_wand.msg.too_big"));
                }
                if !notes.is_empty() {
                    lines.push((format!("§6{}", notes.join(" · ")), 0));
                }
            }
            lines.push((
                format!(
                    "§a[{}] §7{} §a[{}] §7{} §a[{}] §7{}",
                    key_label(host, "confirm"),
                    tr(host, "building_wand.gui.confirm"),
                    key_label(host, "cancel"),
                    tr(host, "building_wand.gui.cancel"),
                    key_label(host, "panel"),
                    tr(host, "building_wand.hud.panel"),
                ),
                0,
            ));
        }
    }
    if let Some((text, until)) = flash
        && tick < until
    {
        lines.push((format!("§e{text}"), 0));
    }

    let d = &mut *event.batch;
    let size = d.size();
    let width = lines
        .iter()
        .map(|(l, _)| d.text_width(l))
        .fold(0.0f32, f32::max)
        + 12.0;
    let height = lines.len() as f32 * 11.0 + 6.0;
    let x = ((size[0] - width) / 2.0).floor();
    let y = size[1] - 62.0 - height;
    d.fill([x, y, width, height], 0xA0_0B_0D_14);
    d.fill([x, y, 2.0, height], 0xFF_5F_D3_8D);
    for (i, (line, _)) in lines.iter().enumerate() {
        d.text(line, [x + 7.0, y + 4.0 + i as f32 * 11.0], 0xFF_FF_FF_FF, true);
    }
}

// ------------------------------------------------------------------------------------------ el panel

pub fn load_texts(host: &dyn ClientHost) -> Texts {
    let t = |k: &str| tr(host, &format!("building_wand.gui.{k}"));
    Texts {
        title: t("title"),
        mode: t("mode"),
        modes: Mode::ALL.map(|m| tr(host, &format!("building_wand.mode.{}", m.key()))),
        material: t("material"),
        dims: t("dims"),
        no_selection: t("no_selection"),
        replace: t("replace"),
        yes: t("yes"),
        no: t("no"),
        needed: t("needed"),
        available: t("available"),
        missing: t("missing"),
        valid: t("valid"),
        confirm: t("confirm"),
        cancel: t("cancel"),
        no_material: t("no_material"),
        creative: t("creative"),
        close: t("close"),
        replace_off: t("replace_off"),
    }
}

fn axis_label(axis: usize) -> &'static str {
    ["X", "Y", "Z"][axis.min(2)]
}

fn view(host: &dyn ClientHost) -> gui::View {
    let (mode, replace, texts) = state(|s| (s.mode, s.replace, s.texts.clone().unwrap_or_default()));
    let shape = current_shape();
    let plan = shape.and_then(|_| current_plan(host));
    let dims = shape
        .map(|s| {
            s.axes()
                .into_iter()
                .zip(s.dims())
                .map(|(axis, n)| (axis_label(axis).to_owned(), n))
                .collect()
        })
        .unwrap_or_default();
    let material = selected_material().map(|m| format!("{} ×{}", m.name, m.count));
    let counters = plan.as_ref().map(|p| Counters {
        needed: p.valid,
        available: p.available,
        missing: p.missing,
        valid: p.valid,
        total: p.total,
    });
    let allowed = config::limits().allow_replace;
    gui::View {
        texts,
        mode: Mode::ALL.iter().position(|m| *m == mode).unwrap_or(0),
        material,
        dims,
        replace: replace && allowed,
        replace_allowed: allowed,
        can_confirm: plan.as_ref().is_some_and(|p| p.placeable_count() > 0),
        counters,
        can_cancel: shape.is_some() || state(|s| s.a.is_some()),
    }
}

pub fn render_screen(host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let size = event.draw.size();
    state(|s| s.gui_size = size);
    let v = view(host);
    gui::render(event.draw, size, event.screen.mouse, &v);
}

pub fn click(host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if event.button != 0 {
        return Flow::Cancel;
    }
    let v = view(host);
    let l = gui::layout(state(|s| s.gui_size), v.dims.len());
    match gui::hit(&l, event.screen.mouse) {
        gui::Hit::None => return Flow::Cancel,
        gui::Hit::Close => state(|s| s.gui_close = true),
        gui::Hit::Mode(i) => set_mode(Mode::ALL[i.min(3)]),
        gui::Hit::Material(delta) => step_material(delta),
        gui::Hit::Dim { axis, delta } => {
            state(|s| {
                if let (Some(a), Some(b)) = (s.a, s.b) {
                    let max = config::limits().max_blocks.max(1);
                    let shape = Shape::new(s.mode, a, b, s.plane).resized(axis, delta, max);
                    s.b = Some(shape.b);
                    s.cache = None;
                }
            });
        }
        gui::Hit::Replace => {
            if config::limits().allow_replace {
                state(|s| {
                    s.replace = !s.replace;
                    s.cache = None;
                });
            }
        }
        gui::Hit::Confirm => {
            if v.can_confirm {
                confirm(host);
                state(|s| s.gui_close = true);
            }
        }
        gui::Hit::Cancel => {
            cancel(host);
            state(|s| s.gui_close = true);
        }
    }
    click_sound(host);
    Flow::Cancel
}

/// Las teclas del mod también valen dentro del panel: la de abrir lo cierra y Intro confirma.
pub fn key(host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) || event.repeat {
        return Flow::Continue;
    }
    let matches = |id: &str| {
        host.mod_key(MOD_ID, id)
            .is_some_and(|(saved, _)| key_matches(event.key, &saved))
    };
    if matches("panel") {
        state(|s| s.gui_close = true);
        return Flow::Cancel;
    }
    if matches("mode") {
        cycle_mode(host);
        return Flow::Cancel;
    }
    if matches("confirm") {
        confirm(host);
        state(|s| s.gui_close = true);
        return Flow::Cancel;
    }
    Flow::Continue
}

/// ¿Es `event_key` (`key.keyboard.v` o `v`) la tecla guardada `saved`?
pub fn key_matches(event_key: &str, saved: &str) -> bool {
    fn norm(k: &str) -> String {
        k.trim().trim_start_matches("key.keyboard.").to_ascii_lowercase()
    }
    let (a, b) = (norm(event_key), norm(saved));
    !a.is_empty() && a == b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_match_in_both_spellings() {
        assert!(key_matches("v", "key.keyboard.v"));
        assert!(key_matches("key.keyboard.enter", "ENTER"));
        assert!(!key_matches("x", "key.keyboard.v"));
        assert!(!key_matches("", ""));
    }

    #[test]
    fn faces_face_outwards() {
        // Una cara arriba a la altura y+1 y una cara de abajo a la altura y.
        let top = face_corners([2, 5, 3], 1, 0.0);
        assert!(top.iter().all(|c| (c[1] - 6.0).abs() < 1e-9));
        let bottom = face_corners([2, 5, 3], 0, 0.0);
        assert!(bottom.iter().all(|c| (c[1] - 5.0).abs() < 1e-9));
        let east = face_corners([2, 5, 3], 5, 0.5);
        assert!(east.iter().all(|c| (c[0] - 3.5).abs() < 1e-9));
        // Cada cara cubre un cuadrado de lado 1.
        for side in 0..6 {
            let q = face_corners([0, 0, 0], side, 0.0);
            let mut xs: Vec<f64> = q.iter().map(|c| c[0]).collect();
            xs.dedup();
            assert_eq!(q.len(), 4);
        }
    }

    #[test]
    fn only_the_camera_side_faces_are_drawn() {
        let cam = [0.5, 10.5, 0.5];
        assert!(faces_camera([0, 0, 0], 1, cam), "se ve la de arriba");
        assert!(!faces_camera([0, 0, 0], 0, cam), "no la de abajo");
        assert!(faces_camera([0, 0, 0], 5, [5.0, 0.5, 0.5]));
        assert!(!faces_camera([0, 0, 0], 4, [5.0, 0.5, 0.5]));
    }

    #[test]
    fn reddish_colours_are_redder() {
        let normal = argb([100, 100, 100], 0x88, false);
        let red = argb([100, 100, 100], 0x88, true);
        assert!(((red >> 16) & 0xFF) > ((normal >> 16) & 0xFF));
        assert!((red & 0xFF) < (normal & 0xFF));
    }

    #[test]
    fn keys_have_unique_ids_and_default_keys() {
        let mut ids: Vec<&str> = KEYS.iter().map(|k| k.0).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), KEYS.len());
        let mut keys: Vec<&str> = KEYS.iter().map(|k| k.2).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), KEYS.len());
    }
}
