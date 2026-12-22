//! Lado cliente: lee el mundo, calcula la colocación con el motor de reglas y dibuja el bloque
//! fantasma (celdas de color con las texturas originales) y su contorno.
use crate::geom::Dir;
use crate::ghost::{self, FaceIn, Mesh, Texture};
use crate::gui;
use crate::net::{Entry, MANUAL, Manual, ORIENTATION, PartMsg};
use crate::placement::{
    self, BlockInfo, Click, Defs, Level, Plan, Props, Reason, boxes_overlap, side_is_sturdy,
};
use mod_api::{
    BlockKey, BlockState, ClientHost, CrosshairTarget, DrawError, Flow, Hand, HostBlockStates,
    LevelRef, RenderLevelStage, RenderLevelStageEvent, ScreenKeyPressedPreEvent,
    ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenRenderPostEvent, SettingValue, SoundPlay, StateConstraint,
    WorldDepth, WorldLine, WorldQuad, WorldText,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub const MOD_ID: &str = "block_preview";

/// Celdas que se dibujan como mucho por frame: el vista admite 4096 cuadrados y lo demás son líneas.
const CELL_BUDGET: usize = 2400;
/// Cada cuántos ticks se vuelve a calcular aunque nada se haya movido (por si cambian los vecinos).
const REFRESH_TICKS: u64 = 4;

// ------------------------------------------------------------------------------------------- estado

/// Lo que se recuerda de un bloque del mundo para no preguntarlo cada vez.
#[derive(Default)]
struct Caches {
    keys: HashMap<String, Option<BlockKey>>,
    ids: HashMap<BlockKey, String>,
    /// Propiedades de cada bloque y sus valores legales, en el orden de la definición.
    definitions: HashMap<BlockKey, Vec<(String, Vec<String>)>>,
    states: HashMap<BlockState, BlockInfo>,
    defaults: HashMap<String, Option<Props>>,
}

/// Una malla ya hecha y de qué depende.
struct CachedMesh {
    mesh: Option<Arc<Mesh>>,
}

#[derive(Default)]
struct State {
    tick: u64,
    caches: Caches,
    /// Texturas por (array, capa) del sprite; se vacían cuando cambian los sprites.
    textures: HashMap<(u32, u32), Option<Arc<Texture>>>,
    meshes: HashMap<(BlockState, [i32; 3]), CachedMesh>,
    tinted: HashMap<BlockState, bool>,
    sprites_version: u64,
    /// Celdas que se permiten por frame (baja si el juego rechaza el dibujo).
    cell_budget: usize,
    /// Giro manual: bloque al que pertenece y propiedades fijadas.
    manual_block: String,
    overrides: Props,
    /// Último plan calculado y la firma de lo que lo produjo.
    shown: Option<Shown>,
    signature: Option<Signature>,
    /// Último aviso mandado al servidor y cuándo.
    sent: Option<(Manual, u64)>,
    gui: Gui,
}

/// El plan con los estados ya resueltos.
#[derive(Clone)]
struct Shown {
    plan: Plan,
    states: Vec<Option<BlockState>>,
}

#[derive(Clone, PartialEq)]
struct Signature {
    clicked: [i32; 3],
    face: Dir,
    hit: [i64; 3],
    yaw: i64,
    pitch: i64,
    sneaking: bool,
    block: String,
    overrides: Props,
    tick: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(|| State {
        cell_budget: CELL_BUDGET,
        ..State::default()
    }))
}

// ------------------------------------------------------------------------------- el mundo y sus bloques

/// Lee el mundo y las definiciones de bloques del juego para el motor de reglas.
struct Resolver<'a> {
    host: &'a dyn ClientHost,
    level: LevelRef,
    min_y: i32,
    max_y: i32,
    caches: &'a RefCell<Caches>,
}

impl<'a> Resolver<'a> {
    fn new(host: &'a dyn ClientHost, level: LevelRef, caches: &'a RefCell<Caches>) -> Self {
        let (min_y, height) = level
            .dimension_shape(host)
            .map_or((-64, 384), |s| (s.min_y, s.height));
        Self {
            host,
            level,
            min_y,
            max_y: min_y + height,
            caches,
        }
    }

    fn key(&self, id: &str) -> Option<BlockKey> {
        if let Some(k) = self.caches.borrow().keys.get(id) {
            return *k;
        }
        let key = self.host.block_key(id);
        self.caches.borrow_mut().keys.insert(id.to_owned(), key);
        key
    }

    fn id_of(&self, key: BlockKey) -> String {
        if let Some(id) = self.caches.borrow().ids.get(&key) {
            return id.clone();
        }
        let id = key.id(self.host);
        self.caches.borrow_mut().ids.insert(key, id.clone());
        id
    }

    fn definition(&self, key: BlockKey) -> Vec<(String, Vec<String>)> {
        if let Some(d) = self.caches.borrow().definitions.get(&key) {
            return d.clone();
        }
        let def: Vec<(String, Vec<String>)> = self
            .host
            .block_states()
            .definition(key)
            .unwrap_or_default()
            .into_iter()
            .map(|p| (p.name, p.values))
            .collect();
        self.caches
            .borrow_mut()
            .definitions
            .insert(key, def.clone());
        def
    }

    fn info(&self, state: BlockState) -> BlockInfo {
        if let Some(b) = self.caches.borrow().states.get(&state) {
            return b.clone();
        }
        let key = state.block();
        let meta = self.host.block_states();
        let mut props = Props::new();
        for (name, _) in self.definition(key) {
            if let Ok(Some(v)) = state.property(&meta, &name) {
                props.insert(name, v.to_owned());
            }
        }
        let info = BlockInfo {
            id: self.id_of(key),
            props,
        };
        self.caches.borrow_mut().states.insert(state, info.clone());
        info
    }

    fn state_of(&self, info: &BlockInfo) -> Option<BlockState> {
        let key = self.key(&info.id)?;
        let constraints: Vec<StateConstraint> = info
            .props
            .iter()
            .map(|(k, v)| StateConstraint::new(k.clone(), v.clone()))
            .collect();
        let meta = self.host.block_states();
        BlockState::of(&meta, key, &constraints).ok()
    }
}

impl Level for Resolver<'_> {
    fn block(&self, pos: [i32; 3]) -> Option<BlockInfo> {
        self.level.block_state(self.host, pos).map(|s| self.info(s))
    }

    fn replaceable(&self, block: &BlockInfo) -> bool {
        self.state_of(block)
            .and_then(|s| self.host.block_states().replaceable(s))
            .unwrap_or(block.is_air())
    }

    fn face_sturdy(&self, pos: [i32; 3], side: Dir) -> Option<bool> {
        self.level.block_state(self.host, pos)?;
        Some(side_is_sturdy(&self.host.block_collision(pos), side))
    }

    fn in_bounds(&self, pos: [i32; 3]) -> bool {
        (self.min_y..self.max_y).contains(&pos[1])
    }
}

impl Defs for Resolver<'_> {
    fn defaults(&self, id: &str) -> Option<Props> {
        if let Some(d) = self.caches.borrow().defaults.get(id) {
            return d.clone();
        }
        let found = self.key(id).and_then(|key| {
            let meta = self.host.block_states();
            let state = BlockState::of(&meta, key, &[]).ok()?;
            Some(self.info(state).props)
        });
        self.caches
            .borrow_mut()
            .defaults
            .insert(id.to_owned(), found.clone());
        found
    }

    fn values(&self, id: &str, prop: &str) -> Vec<String> {
        self.key(id)
            .map(|k| self.definition(k))
            .and_then(|d| d.into_iter().find(|(n, _)| n == prop))
            .map(|(_, v)| v)
            .unwrap_or_default()
    }
}

// ------------------------------------------------------------------------------------- ajustes y teclas

fn flag(host: &dyn ClientHost, key: &str) -> bool {
    host.setting_bool(key).unwrap_or(true)
}

pub fn opacity(host: &dyn ClientHost) -> f32 {
    (host.setting_f64("opacity").unwrap_or(45.0) / 100.0).clamp(0.05, 0.95) as f32
}

fn set_flag(host: &dyn ClientHost, key: &str, value: bool) {
    store_setting(host, key, SettingValue::Toggle(value));
}

fn store_setting(host: &dyn ClientHost, key: &str, value: SettingValue) {
    if let Some(spec) = crate::settings().into_iter().find(|s| s.key == key)
        && let Some(text) = spec.store(value)
    {
        host.set_setting(MOD_ID, key, &text);
    }
}

/// Un texto del idioma, o `None` si el idioma no lo tiene.
fn tr(host: &dyn ClientHost, key: &str) -> Option<String> {
    host.translate(key).filter(|s| s != key)
}

fn value_label(host: &dyn ClientHost, name: &str, value: &str) -> String {
    tr(host, &format!("block_preview.value.{name}.{value}")).unwrap_or_else(|| value.to_owned())
}

fn block_name(host: &dyn ClientHost, id: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    tr(host, &format!("block.{ns}.{path}")).unwrap_or_else(|| path.replace('_', " "))
}

fn flag_or(host: &dyn ClientHost, key: &str, default: bool) -> bool {
    host.setting_bool(key).unwrap_or(default)
}

/// Cada tick: abre la pantalla con la tecla del mod y, en modo manual, avisa al servidor.
pub fn tick(host: &mut dyn ClientHost) {
    let now = state(|s| {
        s.tick += 1;
        s.tick
    });
    if state(|s| std::mem::take(&mut s.gui.close)) {
        host.mod_screen_close(MOD_ID);
    }
    if host.mod_screen() == Some(MOD_ID) {
        return;
    }
    state(|s| {
        s.gui.target = None;
        s.gui.dragging = false;
    });
    if !host.playing() {
        return;
    }
    if host.consume_click(MOD_ID, "menu") {
        open_gui(host);
    }
    if flag(host, "enabled") && flag_or(host, "manual", false) {
        announce(host, now);
    } else {
        state(|s| s.sent = None);
    }
}

// ----------------------------------------------------------------------------------------- la pantalla

/// Lo que se apuntaba al abrir la pantalla: sobre eso se elige la orientación.
struct Target {
    /// El bloque de la mano (a quien pertenecen las propiedades fijadas).
    block: String,
    name: String,
    exact: bool,
    rows: Vec<TargetRow>,
    /// La orientación de ese momento, para que al pasar a manual no salte.
    seed: Props,
}

struct TargetRow {
    prop: &'static str,
    values: Vec<String>,
    label: String,
    options: Vec<String>,
}

#[derive(Default)]
struct Gui {
    target: Option<Target>,
    texts: Option<gui::Texts>,
    size: [f32; 2],
    close: bool,
    dragging: bool,
}

fn target_of(host: &dyn ClientHost, shown: &Shown) -> Option<Target> {
    let first = shown.plan.parts.first()?;
    let rows = [shown.plan.primary.as_ref(), shown.plan.secondary.as_ref()]
        .into_iter()
        .flatten()
        .filter(|c| !c.values.is_empty())
        .map(|c| TargetRow {
            prop: c.name,
            values: c.values.clone(),
            label: tr(host, &format!("block_preview.gui.prop.{}", c.name))
                .unwrap_or_else(|| c.name.to_owned()),
            options: c
                .values
                .iter()
                .map(|v| value_label(host, c.name, v))
                .collect(),
        })
        .collect();
    let block = held_block(host).unwrap_or_else(|| first.block.id.clone());
    Some(Target {
        name: block_name(host, &block),
        block,
        exact: shown.plan.exact,
        rows,
        seed: seed_of(Some(shown)),
    })
}

fn open_gui(host: &mut dyn ClientHost) {
    let target = compute(host, true).and_then(|shown| target_of(host, &shown));
    let texts = gui::Texts::load(|k, fallback| tr(host, k).unwrap_or_else(|| fallback.to_owned()));
    if host.mod_screen_open(MOD_ID) {
        state(|s| {
            s.gui.target = target;
            s.gui.texts = Some(texts);
            s.gui.close = false;
            s.gui.dragging = false;
        });
    }
}

/// Lo que la pantalla muestra ahora.
fn view(host: &dyn ClientHost) -> gui::View {
    let manual = flag_or(host, "manual", false);
    state(|s| {
        let (block, rows) = match &s.gui.target {
            Some(t) => {
                let mine = manual && s.manual_block == t.block;
                let rows = t
                    .rows
                    .iter()
                    .map(|r| {
                        let current = s
                            .overrides
                            .get(r.prop)
                            .filter(|_| mine)
                            .or_else(|| t.seed.get(r.prop));
                        gui::RowView {
                            label: r.label.clone(),
                            options: r.options.clone(),
                            selected: current.and_then(|c| r.values.iter().position(|v| v == c)),
                        }
                    })
                    .collect();
                (
                    Some(gui::BlockView {
                        name: t.name.clone(),
                        approx: !t.exact,
                    }),
                    rows,
                )
            }
            None => (None, Vec::new()),
        };
        gui::View {
            enabled: flag(host, "enabled"),
            outline: flag(host, "outline"),
            manual,
            opacity: host.setting_f64("opacity").unwrap_or(45.0),
            block,
            rows,
            texts: s.gui.texts.clone().unwrap_or_default(),
        }
    })
}

fn click_sound(host: &dyn ClientHost) {
    let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
}

fn set_opacity(host: &dyn ClientHost, pct: f64) {
    if host.setting_f64("opacity") != Some(pct) {
        store_setting(host, "opacity", SettingValue::Range(pct));
    }
}

fn set_auto(host: &dyn ClientHost) {
    set_flag(host, "manual", false);
    state(|s| {
        s.overrides.clear();
        s.signature = None;
    });
}

fn set_manual(host: &dyn ClientHost) {
    set_flag(host, "manual", true);
    state(|s| s.signature = None);
}

/// Fija `prop = value` en el bloque apuntado: pasa a manual, con lo que se veía como punto de partida.
fn choose(host: &dyn ClientHost, row: usize, option: usize) {
    let picked = state(|s| {
        let t = s.gui.target.as_ref()?;
        let r = t.rows.get(row)?;
        Some((
            r.prop,
            r.values.get(option)?.clone(),
            t.block.clone(),
            t.seed.clone(),
        ))
    });
    let Some((prop, value, block, seed)) = picked else {
        return;
    };
    if !flag_or(host, "manual", false) {
        set_flag(host, "manual", true);
    }
    state(|s| {
        if s.manual_block != block {
            s.manual_block = block;
            s.overrides.clear();
        }
        for (k, v) in seed {
            s.overrides.entry(k).or_insert(v);
        }
        s.overrides.insert(prop.to_owned(), value);
        s.signature = None;
    });
}

fn layout_now(v: &gui::View) -> gui::Layout {
    gui::layout(state(|s| s.gui.size), &v.option_counts())
}

pub fn render_screen(host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let size = event.draw.size();
    state(|s| s.gui.size = size);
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
    let hit = gui::hit(&layout_now(&v), event.screen.mouse);
    match hit {
        gui::Hit::None => return Flow::Cancel,
        gui::Hit::Close => state(|s| s.gui.close = true),
        gui::Hit::Enabled => set_flag(host, "enabled", !v.enabled),
        gui::Hit::Outline => set_flag(host, "outline", !v.outline),
        gui::Hit::Auto => set_auto(host),
        gui::Hit::Manual => set_manual(host),
        gui::Hit::Slider(pct) => {
            state(|s| s.gui.dragging = true);
            set_opacity(host, pct);
        }
        gui::Hit::Choose { row, option } => choose(host, row, option),
        gui::Hit::Step { row, delta } => {
            let Some(r) = v.rows.get(row) else {
                return Flow::Cancel;
            };
            if let Some(option) = gui::step_index(r.options.len(), r.selected, delta) {
                choose(host, row, option);
            }
        }
    }
    click_sound(host);
    Flow::Cancel
}

pub fn drag(host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if event.button == 0 && state(|s| s.gui.dragging) {
        let v = view(host);
        set_opacity(
            host,
            gui::slider_pct(&layout_now(&v), event.screen.mouse[0]),
        );
    }
    Flow::Cancel
}

pub fn release(host: &dyn ClientHost, _: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    state(|s| s.gui.dragging = false);
    Flow::Cancel
}

/// La misma tecla que abre la pantalla la cierra (Escape ya lo hace el juego).
pub fn key(host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if !event.repeat
        && host
            .mod_key(MOD_ID, "menu")
            .is_some_and(|(saved, _)| gui::key_matches(event.key, &saved))
    {
        state(|s| s.gui.close = true);
        return Flow::Cancel;
    }
    Flow::Continue
}

/// En modo manual el servidor tiene que saber cómo se ve el bloque para respetarlo al colocarlo.
fn announce(host: &mut dyn ClientHost, now: u64) {
    let Some(token) = MANUAL.get() else { return };
    let shown = state(|s| s.shown.clone());
    let Some(shown) = shown else {
        state(|s| s.sent = None);
        return;
    };
    if !shown.plan.valid || state(|s| s.overrides.is_empty()) {
        return;
    }
    let msg = Manual {
        parts: shown
            .plan
            .parts
            .iter()
            .map(|p| PartMsg {
                x: p.pos[0],
                y: p.pos[1],
                z: p.pos[2],
                block: p.block.id.clone(),
                props: p
                    .block
                    .props
                    .iter()
                    .filter(|(k, _)| ORIENTATION.contains(&k.as_str()))
                    .map(|(k, v)| Entry {
                        name: k.clone(),
                        value: v.clone(),
                    })
                    .collect(),
            })
            .collect(),
    };
    let due = state(|s| match &s.sent {
        Some((last, at)) => *last != msg || now.saturating_sub(*at) >= 10,
        None => true,
    });
    if due && token.send(host, &msg).is_ok() {
        state(|s| s.sent = Some((msg, now)));
    }
}

// ------------------------------------------------------------------------------------------ el cálculo

/// El bloque que se colocaría con el clic derecho: el de la mano principal o, si no, el de la otra.
fn held_block(host: &dyn ClientHost) -> Option<String> {
    for hand in [Hand::Main, Hand::Off] {
        let Some(stack) = host.local_held_stack(hand) else {
            continue;
        };
        let Some(block) = host.item_block(stack.item()) else {
            continue;
        };
        let id = block.id(host);
        if !matches!(
            id.as_str(),
            "minecraft:air" | "minecraft:water" | "minecraft:lava"
        ) {
            return Some(id);
        }
    }
    None
}

fn round(v: f64, scale: f64) -> i64 {
    (v * scale).round() as i64
}

/// Calcula (o reutiliza) cómo se colocaría el bloque que se tiene en la mano donde se apunta.
/// `force` ignora lo guardado.
fn compute(host: &dyn ClientHost, force: bool) -> Option<Shown> {
    let Some(CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target() else {
        return None;
    };
    let block = held_block(host)?;
    let player = host.local_player()?;
    let entity = player.entity();
    let [yaw, pitch] = entity.rotation(host)?;
    let face = Dir::from_normal(hit.face)?;
    let sneaking = host
        .mapping("key.sneak")
        .ok()
        .flatten()
        .is_some_and(|m| m.down);
    let manual = flag_or(host, "manual", false);
    let (tick, overrides) = state(|s| {
        if s.manual_block != block {
            s.manual_block = block.clone();
            s.overrides.clear();
        }
        (
            s.tick,
            if manual {
                s.overrides.clone()
            } else {
                Props::new()
            },
        )
    });
    let clicked = [pos.x, pos.y, pos.z];
    let signature = Signature {
        clicked,
        face,
        hit: [
            round(hit.point[0], 64.0),
            round(hit.point[1], 64.0),
            round(hit.point[2], 64.0),
        ],
        yaw: round(f64::from(yaw), 2.0),
        pitch: round(f64::from(pitch), 2.0),
        sneaking,
        block: block.clone(),
        overrides: overrides.clone(),
        tick: tick / REFRESH_TICKS,
    };
    if !force
        && let Some(cached) = state(|s| {
            (s.signature.as_ref() == Some(&signature))
                .then(|| s.shown.clone())
                .flatten()
        })
    {
        return Some(cached);
    }
    let level = player.level(host)?;
    let caches = RefCell::new(state(|s| std::mem::take(&mut s.caches)));
    let resolver = Resolver::new(host, level, &caches);
    let click = Click {
        clicked,
        face,
        hit: hit.point,
        yaw,
        pitch,
        sneaking,
    };
    let plan = placement::compute(&resolver, &resolver, &block, &click, &overrides);
    let shown = plan.map(|plan| {
        let states = plan
            .parts
            .iter()
            .map(|p| resolver.state_of(&p.block))
            .collect();
        Shown { plan, states }
    });
    let caches = caches.into_inner();
    // Al pasar a manual (o cambiar de bloque en manual) la orientación se congela tal como se ve:
    // desde ahí solo cambia con las teclas de rotar y voltear.
    let seed = if manual && overrides.is_empty() {
        seed_of(shown.as_ref())
    } else {
        Props::new()
    };
    state(|s| {
        s.caches = caches;
        s.signature = Some(signature);
        s.shown = shown.clone();
        if !seed.is_empty() && s.manual_block == block {
            s.overrides = seed;
        }
    });
    shown
}

/// Las propiedades que se pueden girar, con el valor que tiene ahora el bloque principal.
fn seed_of(shown: Option<&Shown>) -> Props {
    let Some(shown) = shown else {
        return Props::new();
    };
    let Some(first) = shown.plan.parts.first() else {
        return Props::new();
    };
    [shown.plan.primary.as_ref(), shown.plan.secondary.as_ref()]
        .into_iter()
        .flatten()
        .filter_map(|c| {
            first
                .block
                .prop(c.name)
                .map(|v| (c.name.to_owned(), v.to_owned()))
        })
        .collect()
}

// -------------------------------------------------------------------------------------------- las mallas

fn texture_of(host: &dyn ClientHost, sprite: mod_api::SpriteRef) -> Option<Arc<Texture>> {
    let key = (sprite.array, sprite.layer);
    if let Some(t) = state(|s| s.textures.get(&key).cloned()) {
        return t;
    }
    let tex = host
        .sprite_pixels(&[sprite])
        .ok()
        .and_then(|mut v| v.pop().flatten())
        .and_then(Texture::new)
        .map(Arc::new);
    state(|s| s.textures.insert(key, tex.clone()));
    tex
}

/// La malla de un estado de bloque (con el tinte del bioma de `pos`), usando las texturas originales.
fn mesh_for(
    host: &dyn ClientHost,
    block_state: BlockState,
    pos: [i32; 3],
    budget: usize,
) -> Option<Arc<Mesh>> {
    let version = host.block_sprites_version();
    state(|s| {
        if s.sprites_version != version {
            s.sprites_version = version;
            s.textures.clear();
            s.meshes.clear();
            s.tinted.clear();
        }
        if s.meshes.len() > 512 {
            s.meshes.clear();
        }
    });
    let key_pos = if state(|s| s.tinted.get(&block_state).copied().unwrap_or(true)) {
        pos
    } else {
        [0, 0, 0]
    };
    if let Some(m) = state(|s| {
        s.meshes
            .get(&(block_state, key_pos))
            .map(|c| c.mesh.clone())
    }) {
        return m;
    }
    let sprites = host
        .block_sprites(&[block_state])
        .into_iter()
        .next()
        .flatten();
    let mesh = sprites.and_then(|sprites| build_mesh(host, block_state, pos, &sprites, budget));
    let tinted = mesh.as_ref().is_some_and(|(_, t)| *t);
    state(|s| {
        s.tinted.insert(block_state, tinted);
    });
    let key_pos = if tinted { pos } else { [0, 0, 0] };
    let mesh = mesh.map(|(m, _)| Arc::new(m));
    state(|s| {
        s.meshes
            .insert((block_state, key_pos), CachedMesh { mesh: mesh.clone() })
    });
    mesh
}

fn build_mesh(
    host: &dyn ClientHost,
    block_state: BlockState,
    pos: [i32; 3],
    sprites: &mod_api::BlockSprites,
    budget: usize,
) -> Option<(Mesh, bool)> {
    let mut tinted = false;
    let mut faces: Vec<(Dir, &mod_api::FaceSprite, Arc<Texture>, u32)> = Vec::new();
    for (i, side) in mod_api::Direction::ALL.iter().enumerate() {
        let dir = Dir::from_normal(side.normal())?;
        for face in &sprites.sides[i] {
            let tex = texture_of(host, face.sprite)
                .unwrap_or_else(|| Arc::new(Texture::solid([200, 200, 200])));
            let tint = if face.tint_index >= 0 {
                tinted = true;
                host.block_tint_color(block_state, face.tint_index, pos)
                    .map_or(0xFF_FFFF, |c| c & 0xFF_FFFF)
            } else {
                0xFF_FFFF
            };
            faces.push((dir, face, tex, tint));
        }
    }
    let inputs: Vec<FaceIn> = faces
        .iter()
        .map(|(side, f, tex, tint)| FaceIn {
            side: *side,
            rect: f.rect,
            inset: f.inset,
            uv: f.uv,
            texture: tex,
            tint: *tint,
            cutout: f.sprite.cutout || f.translucent,
        })
        .collect();
    if let Some(mesh) = ghost::build(&inputs, budget) {
        return Some((mesh, tinted));
    }
    // Sin caras planas (una flor): dos planos cruzados con la textura de partículas.
    let particle = sprites.particle?;
    let tex = texture_of(host, particle)?;
    Some((ghost::cross_fallback(&tex, 0xFF_FFFF, 8), tinted))
}

// -------------------------------------------------------------------------------------------- el dibujo

fn argb(rgba: [u8; 4], opacity: f32, invalid: bool) -> u32 {
    let [mut r, mut g, mut b, a] = rgba;
    if invalid {
        r = (f32::from(r) * 0.45 + 255.0 * 0.55) as u8;
        g = (f32::from(g) * 0.4) as u8;
        b = (f32::from(b) * 0.4) as u8;
    }
    let alpha = (f32::from(a) * opacity).round().clamp(1.0, 255.0) as u32;
    (alpha << 24) | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

/// ¿Se ve la cara desde la cámara? (una cara solo se dibuja si mira hacia ella).
fn faces_camera(side: Dir, plane: f32, origin: [i32; 3], camera: [f64; 3]) -> bool {
    let n = side.normal();
    let axis = n.iter().position(|v| *v != 0).unwrap_or(1);
    let at = f64::from(origin[axis]) + f64::from(plane);
    if n[axis] > 0 {
        camera[axis] > at
    } else {
        camera[axis] < at
    }
}

fn world_box(origin: [i32; 3], b: [f32; 6]) -> [f64; 6] {
    [
        f64::from(origin[0]) + f64::from(b[0]),
        f64::from(origin[1]) + f64::from(b[1]),
        f64::from(origin[2]) + f64::from(b[2]),
        f64::from(origin[0]) + f64::from(b[3]),
        f64::from(origin[1]) + f64::from(b[4]),
        f64::from(origin[2]) + f64::from(b[5]),
    ]
}

/// Las doce aristas de una caja; con `dashed` se parten en trazos.
fn box_lines(b: [f64; 6], color: u32, width: f32, dashed: bool) -> Vec<WorldLine> {
    let c = |x: usize, y: usize, z: usize| [b[x], b[y], b[z]];
    let corners = [
        c(0, 1, 2),
        c(3, 1, 2),
        c(3, 1, 5),
        c(0, 1, 5),
        c(0, 4, 2),
        c(3, 4, 2),
        c(3, 4, 5),
        c(0, 4, 5),
    ];
    const EDGES: [(usize, usize); 12] = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let mut lines = Vec::new();
    for (from, to) in EDGES {
        let (a, z) = (corners[from], corners[to]);
        if dashed {
            const DASHES: usize = 4;
            for i in 0..DASHES {
                let (t0, t1) = (
                    (2 * i) as f64 / (2 * DASHES) as f64,
                    (2 * i + 1) as f64 / (2 * DASHES) as f64,
                );
                let p = |t: f64| {
                    [
                        a[0] + (z[0] - a[0]) * t,
                        a[1] + (z[1] - a[1]) * t,
                        a[2] + (z[2] - a[2]) * t,
                    ]
                };
                lines.push(WorldLine::new(
                    p(t0),
                    p(t1),
                    color,
                    width,
                    WorldDepth::Tested,
                ));
            }
        } else {
            lines.push(WorldLine::new(a, z, color, width, WorldDepth::Tested));
        }
    }
    lines
}

/// Una equis en la cara de la caja que mira a la cámara: «aquí no se puede».
fn cross_lines(b: [f64; 6], camera: [f64; 3], color: u32) -> Vec<WorldLine> {
    let centre = [
        (b[0] + b[3]) / 2.0,
        (b[1] + b[4]) / 2.0,
        (b[2] + b[5]) / 2.0,
    ];
    let d = [
        camera[0] - centre[0],
        camera[1] - centre[1],
        camera[2] - centre[2],
    ];
    let axis = (0..3)
        .max_by(|a, c| d[*a].abs().total_cmp(&d[*c].abs()))
        .unwrap_or(1);
    let plane = if d[axis] >= 0.0 {
        b[axis + 3] + 0.01
    } else {
        b[axis] - 0.01
    };
    let (a, c) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let inset = 0.12;
    let pt = |pa: f64, pc: f64| {
        let mut p = [0.0; 3];
        p[axis] = plane;
        p[a] = pa;
        p[c] = pc;
        p
    };
    let (a0, a1, c0, c1) = (
        b[a] + inset,
        b[a + 3] - inset,
        b[c] + inset,
        b[c + 3] - inset,
    );
    vec![
        WorldLine::new(pt(a0, c0), pt(a1, c1), color, 2.5, WorldDepth::ThroughWalls),
        WorldLine::new(pt(a0, c1), pt(a1, c0), color, 2.5, WorldDepth::ThroughWalls),
    ]
}

fn player_box(host: &dyn ClientHost) -> Option<[f64; 6]> {
    let player = host.local_player()?;
    let at = player.entity().position(host)?;
    let sneaking = host
        .mapping("key.sneak")
        .ok()
        .flatten()
        .is_some_and(|m| m.down);
    let height = if sneaking { 1.5 } else { 1.8 };
    Some([
        at[0] - 0.3,
        at[1],
        at[2] - 0.3,
        at[0] + 0.3,
        at[1] + height,
        at[2] + 0.3,
    ])
}

pub fn render(host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
    if event.stage != RenderLevelStage::AfterLevel || !host.playing() || !flag(host, "enabled") {
        return;
    }
    let Some(mut shown) = compute(host, false) else {
        // Sin nada que previsualizar no queda un plan viejo que se avise al servidor.
        if host.mod_screen().is_none() {
            state(|s| s.shown = None);
        }
        return;
    };
    let camera = event.view.camera;
    let budget = state(|s| s.cell_budget).max(64) / shown.plan.parts.len().max(1);

    let mut meshes: Vec<Option<Arc<Mesh>>> = Vec::new();
    for (part, st) in shown.plan.parts.iter().zip(&shown.states) {
        meshes.push(st.and_then(|s| mesh_for(host, s, part.pos, budget)));
    }
    // Un jugador dentro del hueco impide colocar un bloque con colisión.
    if shown.plan.valid
        && shown.plan.solid
        && let Some(body) = player_box(host)
        && shown.plan.parts.iter().zip(&meshes).any(|(p, m)| {
            m.as_ref()
                .is_some_and(|m| boxes_overlap(body, world_box(p.pos, m.bounds)))
        })
    {
        shown.plan.valid = false;
        shown.plan.reason = Some(Reason::PlayerInWay);
    }

    let invalid = !shown.plan.valid;
    let opacity = opacity(host);
    let mut quads: Vec<WorldQuad> = Vec::new();
    let mut lines: Vec<WorldLine> = Vec::new();
    let mut text: Option<WorldText> = None;

    for (part, mesh) in shown.plan.parts.iter().zip(&meshes) {
        let Some(mesh) = mesh else { continue };
        let origin = [
            f64::from(part.pos[0]),
            f64::from(part.pos[1]),
            f64::from(part.pos[2]),
        ];
        for face in &mesh.faces {
            if !mesh.fallback && !faces_camera(face.side, face.plane, part.pos, camera) {
                continue;
            }
            for cell in &face.cells {
                if quads.len() >= state(|s| s.cell_budget) {
                    break;
                }
                // Un pelo hacia fuera, para que no parpadee contra las caras del bloque contiguo.
                let push = if mesh.fallback {
                    [0.0; 3]
                } else {
                    face.side.normal().map(|n| f64::from(n) * 0.0015)
                };
                let corners = cell.corners.map(|p| {
                    [
                        origin[0] + f64::from(p[0]) + push[0],
                        origin[1] + f64::from(p[1]) + push[1],
                        origin[2] + f64::from(p[2]) + push[2],
                    ]
                });
                quads.push(WorldQuad::new(
                    corners,
                    argb(cell.rgba, opacity, invalid),
                    WorldDepth::Tested,
                ));
            }
        }
        let b = world_box(part.pos, mesh.bounds);
        if flag(host, "outline") {
            let color = if invalid {
                0xE0FF_3030
            } else if !shown.plan.exact {
                0xE0FF_C040
            } else {
                0xB0FF_FFFF
            };
            lines.extend(box_lines(
                b,
                color,
                if invalid { 2.0 } else { 1.5 },
                !shown.plan.exact && !invalid,
            ));
        }
        if invalid {
            lines.extend(cross_lines(b, camera, 0xF0FF_3030));
        }
        if !shown.plan.exact && text.is_none() {
            text = Some(
                WorldText::new(
                    [(b[0] + b[3]) / 2.0, b[4] + 0.35, (b[2] + b[5]) / 2.0],
                    "≈",
                    0xE0FF_C040,
                    WorldDepth::ThroughWalls,
                )
                .scale(0.8),
            );
        }
    }

    if !quads.is_empty()
        && let Err(error) = event.draw.quads(&quads)
    {
        reduce_budget(&error);
    }
    if !lines.is_empty() {
        let _ = event.draw.lines(&lines);
    }
    if let Some(t) = text {
        let _ = event.draw.text(&t);
    }
}

/// El juego rechazó el lote por falta de sitio: la próxima vez se piden menos celdas.
fn reduce_budget(_error: &DrawError) {
    state(|s| {
        s.cell_budget = (s.cell_budget / 2).max(64);
        s.meshes.clear();
    });
}
