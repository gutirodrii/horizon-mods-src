//! Lado cliente: estado de la interfaz, entrada (teclas, ratón, texto), respuesta del servidor y
//! señalización en el mundo. El cliente nunca lee contenedores: pide una instantánea al servidor.
use crate::guide::{self, Target};
use crate::model::{clamp_radius, Snapshot, SnapshotMsg, RADIUS_DEFAULT};
use crate::search::{self, ItemInfo, Query, Row};
use crate::ui::{self, Hit, Model, Status, View};
use crate::{CH_REQUEST, KEY_OPEN, MOD_ID};
use mod_api::{ClientHost, Flow, ItemKey, ItemStack};
use std::collections::HashMap;
use std::sync::Mutex;

/// Ticks entre actualizaciones mientras la interfaz está abierta (2 s: moderado).
const REFRESH_TICKS: u32 = 40;
/// Ticks sin respuesta tras los que se da el servidor por ausente.
const TIMEOUT_TICKS: u32 = 100;
/// Píxeles de lista que mueve una muesca de la rueda.
const SCROLL_STEP: f32 = 22.0;
/// Caracteres máximos de la búsqueda.
const QUERY_MAX: usize = 64;

struct State {
    snapshot: Option<Snapshot>,
    /// Datos de búsqueda de cada objeto de `snapshot.items`, en el mismo orden.
    infos: Vec<ItemInfo>,
    icons: Vec<Option<ItemKey>>,
    /// El snapshot trae objetos aún sin resolver.
    infos_stale: bool,
    cache: HashMap<String, (ItemInfo, Option<ItemKey>)>,
    kind_icons: [Option<ItemKey>; 4],
    kind_icons_ready: bool,

    query: String,
    parsed: Query,
    view: View,
    scroll: f32,
    rows: Vec<Row>,
    results: usize,
    rows_dirty: bool,
    /// Posición del contenedor elegido.
    selected: Option<[i32; 3]>,
    guide: Option<Target>,

    status: Status,
    /// Ticks esperando respuesta (0 si no se espera ninguna).
    waiting: u32,
    refresh_in: u32,
    want_request: bool,
    close: bool,
    clock: u32,
    size: [f32; 2],
    /// Dónde estaba el jugador cuando se ordenaron las filas.
    sorted_from: [f64; 3],
    /// Llegó una instantánea nueva: hay que comprobar si el contenedor elegido sigue ahí.
    check_vanished: bool,
}

impl State {
    fn new() -> State {
        State {
            snapshot: None,
            infos: Vec::new(),
            icons: Vec::new(),
            infos_stale: false,
            cache: HashMap::new(),
            kind_icons: [None; 4],
            kind_icons_ready: false,
            query: String::new(),
            parsed: Query::default(),
            view: View::ByItem,
            scroll: 0.0,
            rows: Vec::new(),
            results: 0,
            rows_dirty: true,
            selected: None,
            guide: None,
            status: Status::Loading,
            waiting: 0,
            refresh_in: 0,
            want_request: false,
            close: false,
            clock: 0,
            size: [427.0, 240.0],
            sorted_from: [0.0; 3],
            check_vanished: false,
        }
    }

    fn set_query(&mut self, q: String) {
        self.parsed = Query::parse(&q);
        self.query = q;
        self.rows_dirty = true;
        self.scroll = 0.0;
    }

    /// Recalcula las filas (y cuántos resultados hay) con la posición actual del jugador.
    fn rebuild_rows(&mut self, me: [f64; 3]) {
        self.rows_dirty = false;
        self.sorted_from = me;
        let Some(snap) = &self.snapshot else {
            self.rows.clear();
            self.results = 0;
            return;
        };
        let hits = search::search(snap, &self.infos, &self.parsed);
        self.results = hits.len();
        self.rows = match self.view {
            View::ByItem => search::rows_by_item(snap, &self.infos, &hits, me),
            View::ByContainer => search::rows_by_container(snap, &self.infos, &hits, me),
        };
    }

    /// El jugador cancela: sin búsqueda, sin elección y sin señal.
    fn cancel(&mut self) {
        self.set_query(String::new());
        self.selected = None;
        self.guide = None;
    }

    fn select(&mut self, container: usize) {
        let Some(c) = self.snapshot.as_ref().and_then(|s| s.containers.get(container)) else { return };
        let pos = c.pos;
        if self.selected != Some(pos) {
            // Elegir otro resultado apaga la señal del anterior.
            if self.guide.as_ref().is_some_and(|g| g.container.pos != pos) {
                self.guide = None;
            }
            self.selected = Some(pos);
        }
    }

    fn toggle_guide(&mut self, dimension: &str) {
        let Some(pos) = self.selected else { return };
        if self.guide.as_ref().is_some_and(|g| g.container.pos == pos) {
            self.guide = None;
            return;
        }
        let container = self.snapshot.as_ref().and_then(|s| s.containers.iter().find(|c| c.pos == pos)).cloned();
        let Some(container) = container else { return };
        self.guide = Some(Target { dimension: dimension.to_owned(), container });
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Nunca se mantiene el cerrojo durante una llamada al juego: una llamada puede disparar otro hook del mod.
fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::new))
}

fn click_sound(host: &dyn ClientHost) {
    let _ = host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.button.click"), 0);
}

/// Posición de los pies y giro horizontal del jugador local.
fn local_pose(host: &dyn ClientHost) -> Option<([f64; 3], f32)> {
    let player = host.local_player()?;
    let entity = mod_api::EntityRef::from(player);
    let pos = entity.position(host)?;
    let yaw = entity.rotation(host).map_or(0.0, |r| r[0]);
    Some((pos, yaw))
}

// ---------------------------------------------------------------------------------------------
// Petición y respuesta.

fn send_request(host: &dyn ClientHost) {
    let radius = host.setting_f64("radius").map_or(RADIUS_DEFAULT, |r| r.round() as i32);
    let msg = crate::model::RequestMsg { radius: mod_api::VarInt(clamp_radius(radius)) };
    if let Ok(bytes) = mod_api::encode_payload(&msg, 64) {
        let _ = host.queue_payload_to_server(&mod_api::PayloadId(CH_REQUEST.into()), mod_api::PayloadBytes(bytes));
    }
}

/// Respuesta del servidor.
pub(crate) fn receive(msg: SnapshotMsg) {
    let Some(snapshot) = Snapshot::from_wire(&msg) else { return };
    with(|u| {
        u.waiting = 0;
        u.status = Status::Ready;
        u.snapshot = Some(snapshot);
        u.infos_stale = true;
        u.rows_dirty = true;
        u.check_vanished = true;
    });
}

/// ¿El servidor habría visto un contenedor en `pos`? Dentro del radio escaneado (con holgura) y sin
/// recorte de la lista, que un contenedor falte significa que ya no existe (o que está vacío de candado).
fn was_in_view(snap: &Snapshot, pos: [i32; 3], me: [f64; 3]) -> bool {
    if snap.truncated {
        return false;
    }
    let c = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    let d = ((c[0] - me[0]).powi(2) + (c[1] - me[1]).powi(2) + (c[2] - me[2]).powi(2)).sqrt();
    d <= f64::from(snap.radius) - 3.0
}

impl State {
    /// Quita la elección y la señal de un contenedor que el servidor ya no ve donde debería
    /// (se rompió o lo cerraron con candado). Solo se decide con los que estaban a la vista.
    fn drop_vanished(&mut self, me: [f64; 3]) {
        self.check_vanished = false;
        let Some(snap) = &self.snapshot else { return };
        let gone = |pos: [i32; 3]| !snap.containers.iter().any(|c| c.pos == pos) && was_in_view(snap, pos, me);
        if self.selected.is_some_and(gone) {
            self.selected = None;
        }
        if self.guide.as_ref().is_some_and(|g| g.dimension == snap.dimension && gone(g.container.pos)) {
            self.guide = None;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Datos de los objetos: nombre, icono, tags. Se resuelven fuera del cerrojo.

fn resolve_item(host: &dyn ClientHost, id: &str) -> (ItemInfo, Option<ItemKey>) {
    let key = mod_api::Identifier::parse(id).ok().and_then(|i| host.item_key(&i));
    let name = key
        .and_then(|k| ItemStack::of(k).display_name_plain(host))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| ItemInfo::fallback_name(id));
    let tags: Vec<String> = key
        .and_then(|k| host.tags().item_tags(k))
        .map(|list| list.into_iter().filter_map(|t| host.tags().name(t)).map(|n| n.to_string()).collect())
        .unwrap_or_default();
    let is_block = key.is_some_and(|k| host.item_block(k).is_some());
    (ItemInfo::new(id, &name, &tags, is_block), key)
}

fn resolve_pending(host: &dyn ClientHost) {
    let missing: Vec<String> = with(|u| {
        if !u.infos_stale {
            return Vec::new();
        }
        let ids = u.snapshot.as_ref().map(|s| s.items.clone()).unwrap_or_default();
        ids.into_iter().filter(|id| !u.cache.contains_key(id)).collect()
    });
    let resolved: Vec<(String, (ItemInfo, Option<ItemKey>))> = missing.into_iter().map(|id| (id.clone(), resolve_item(host, &id))).collect();
    let need_kinds = !with(|u| u.kind_icons_ready);
    let kinds = need_kinds.then(|| {
        ["minecraft:chest", "minecraft:trapped_chest", "minecraft:barrel", "minecraft:shulker_box"]
            .map(|id| mod_api::Identifier::parse(id).ok().and_then(|i| host.item_key(&i)))
    });
    with(|u| {
        for (id, v) in resolved {
            u.cache.insert(id, v);
        }
        if let Some(k) = kinds {
            u.kind_icons = k;
            u.kind_icons_ready = true;
        }
        if u.infos_stale {
            let ids = u.snapshot.as_ref().map(|s| s.items.clone()).unwrap_or_default();
            u.infos = ids.iter().map(|id| u.cache.get(id).map(|c| c.0.clone()).unwrap_or_default()).collect();
            u.icons = ids.iter().map(|id| u.cache.get(id).and_then(|c| c.1)).collect();
            u.infos_stale = false;
            u.rows_dirty = true;
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Apertura y tick.

pub(crate) fn open(host: &mut dyn ClientHost) {
    if !host.mod_screen_open(MOD_ID) {
        return;
    }
    with(|u| {
        u.close = false;
        u.want_request = true;
        u.refresh_in = REFRESH_TICKS;
        u.waiting = 1;
        u.status = if u.snapshot.is_some() { Status::Ready } else { Status::Loading };
        u.rows_dirty = true;
        u.scroll = 0.0;
    });
}

pub(crate) fn tick(host: &mut dyn ClientHost) {
    // La tecla: abre la interfaz (solo se cuenta con el juego en marcha y sin pantallas).
    if host.mod_screen().is_none() && host.consume_click(MOD_ID, KEY_OPEN) && host.playing() {
        open(host);
    }
    let open = host.mod_screen() == Some(MOD_ID);
    let (request, close) = with(|u| {
        u.clock = u.clock.wrapping_add(1);
        if !open {
            u.waiting = 0;
            return (false, false);
        }
        let mut request = std::mem::take(&mut u.want_request);
        if u.refresh_in == 0 {
            u.refresh_in = REFRESH_TICKS;
            request = true;
        } else {
            u.refresh_in -= 1;
        }
        if u.waiting > 0 {
            u.waiting = u.waiting.saturating_add(1);
            if u.waiting > TIMEOUT_TICKS && u.snapshot.is_none() {
                u.status = Status::Unavailable;
            }
        }
        if request && u.waiting == 0 {
            u.waiting = 1;
        }
        (request, std::mem::take(&mut u.close))
    });
    if close {
        host.mod_screen_close(MOD_ID);
        return;
    }
    if request {
        send_request(&*host);
    }
    resolve_pending(&*host);
    if with(|u| u.check_vanished) {
        let me = local_pose(&*host).map(|p| p.0);
        with(|u| match me {
            Some(me) => u.drop_vanished(me),
            None => u.check_vanished = false,
        });
    }
}

/// Otro mundo o dimensión: lo escaneado, lo elegido y la señal ya no valen.
pub(crate) fn level_changed() {
    with(|u| {
        u.snapshot = None;
        u.infos.clear();
        u.icons.clear();
        u.rows.clear();
        u.results = 0;
        u.selected = None;
        u.guide = None;
        u.status = Status::Loading;
        u.waiting = 0;
        u.rows_dirty = true;
    });
}

// ---------------------------------------------------------------------------------------------
// Pantalla.

pub(crate) fn render(host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let size = event.draw.size();
    let mouse = event.screen.mouse;
    let me = local_pose(host).map_or([0.0; 3], |p| p.0);
    with(|u| {
        u.size = size;
        // Las filas se reordenan al cambiar los datos, la búsqueda o la vista, y si el jugador se
        // ha alejado mucho de donde se ordenaron.
        let moved = (0..3).map(|i| (u.sorted_from[i] - me[i]).abs()).fold(0.0, f64::max) > 8.0;
        if u.rows_dirty || moved {
            u.rebuild_rows(me);
        }
        let list_h = ui::layout(size).list[3];
        u.scroll = ui::clamp_scroll(u.scroll, &u.rows, list_h);
        let model = Model {
            status: u.status,
            snapshot: u.snapshot.as_ref(),
            infos: &u.infos,
            icons: &u.icons,
            kind_icons: &u.kind_icons,
            rows: &u.rows,
            results: u.results,
            scroll: u.scroll,
            query: &u.query,
            caret_on: (u.clock / 10) % 2 == 0,
            view: u.view,
            selected: u.selected,
            guiding: u.guide.as_ref().is_some_and(|g| Some(g.container.pos) == u.selected),
            me,
            clock: u.clock as f32,
        };
        ui::render(event.draw, size, mouse, &model);
    });
}

pub(crate) fn click(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if event.button != 0 {
        return Flow::Cancel;
    }
    let mouse = event.screen.mouse;
    let dimension = host.dimension();
    let sound = with(|u| {
        let layout = ui::layout(u.size);
        match ui::hit(&layout, &u.rows, u.scroll, mouse) {
            Hit::Close => {
                u.close = true;
                true
            }
            Hit::Refresh => {
                u.want_request = true;
                u.refresh_in = REFRESH_TICKS;
                true
            }
            Hit::ClearQuery => {
                u.set_query(String::new());
                true
            }
            Hit::Tab(view) => {
                if u.view != view {
                    u.view = view;
                    u.rows_dirty = true;
                    u.scroll = 0.0;
                }
                true
            }
            Hit::Row(i) => match u.rows.get(i) {
                Some(Row::Entry(h)) => {
                    let container = h.container;
                    u.select(container);
                    true
                }
                Some(Row::ContainerHeader { container, .. }) => {
                    let container = *container;
                    u.select(container);
                    true
                }
                _ => false,
            },
            Hit::Locate => {
                u.toggle_guide(dimension);
                true
            }
            Hit::Cancel => {
                u.cancel();
                true
            }
            Hit::Search | Hit::List | Hit::None => false,
        }
    });
    if sound {
        click_sound(host);
    }
    Flow::Cancel
}

pub(crate) fn scroll(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    let dy = event.scroll[1] as f32;
    with(|u| {
        let list_h = ui::layout(u.size).list[3];
        u.scroll = ui::clamp_scroll(u.scroll - dy * SCROLL_STEP, &u.rows, list_h);
    });
    Flow::Cancel
}

pub(crate) fn key(host: &dyn ClientHost, event: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    let ctrl = event.modifiers & 2 != 0;
    // Solo se cancelan las teclas que el buscador usa: Escape y cualquier otra siguen su camino
    // normal (Escape cierra la pantalla y la señal sigue activa).
    match event.key {
        "key.keyboard.backspace" => with(|u| {
            let mut q = u.query.clone();
            if ctrl {
                q.clear();
            } else {
                q.pop();
            }
            u.set_query(q);
        }),
        "key.keyboard.delete" => with(|u| u.set_query(String::new())),
        "key.keyboard.enter" | "key.keyboard.keypad.enter" | "key.keyboard.f5" => with(|u| u.want_request = true),
        "key.keyboard.v" if ctrl => {
            if let Some(text) = host.clipboard_text() {
                with(|u| {
                    let mut q = u.query.clone();
                    q.extend(text.chars().filter(|c| !c.is_control()));
                    q.truncate(q.char_indices().nth(QUERY_MAX).map_or(q.len(), |(i, _)| i));
                    u.set_query(q);
                });
            }
        }
        "key.keyboard.page.up" | "key.keyboard.page_up" => with(|u| scroll_by(u, -6.0 * SCROLL_STEP)),
        "key.keyboard.page.down" | "key.keyboard.page_down" => with(|u| scroll_by(u, 6.0 * SCROLL_STEP)),
        "key.keyboard.up" => with(|u| scroll_by(u, -SCROLL_STEP)),
        "key.keyboard.down" => with(|u| scroll_by(u, SCROLL_STEP)),
        "key.keyboard.home" => with(|u| u.scroll = 0.0),
        "key.keyboard.end" => with(|u| scroll_by(u, f32::MAX / 4.0)),
        _ => return Flow::Continue,
    }
    Flow::Cancel
}

fn scroll_by(u: &mut State, delta: f32) {
    let list_h = ui::layout(u.size).list[3];
    u.scroll = ui::clamp_scroll(u.scroll + delta, &u.rows, list_h);
}

pub(crate) fn typed(host: &dyn ClientHost, event: &mut mod_api::ScreenCharTypedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    let c = event.c;
    if !c.is_control() && event.modifiers & 2 == 0 {
        with(|u| {
            if u.query.chars().count() < QUERY_MAX {
                let mut q = u.query.clone();
                q.push(c);
                u.set_query(q);
            }
        });
    }
    Flow::Cancel
}

// ---------------------------------------------------------------------------------------------
// Señal: indicador en pantalla y contorno en el mundo.

/// La señal activa, solo si es de la dimensión en la que está el jugador.
fn active_guide(u: &State, dimension: &str) -> Option<Target> {
    u.guide.clone().filter(|g| g.dimension == dimension)
}

pub(crate) fn hud(host: &dyn ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
    if event.gui_hidden || host.mod_screen().is_some() {
        return;
    }
    let dimension = host.dimension();
    let Some((target, clock)) = with(|u| active_guide(u, dimension).map(|t| (t, u.clock))) else { return };
    let Some((me, yaw)) = local_pose(host) else { return };
    // El reloj se reduce a un ciclo de la pulsación: un f32 grande perdería la fracción.
    guide::draw_hud(&mut *event.batch, &target, me, yaw, (clock % guide::PULSE_PERIOD) as f32);
}

pub(crate) fn world(host: &dyn ClientHost, event: &mut mod_api::RenderLevelStageEvent<'_>) {
    if event.stage != mod_api::RenderLevelStage::AfterLevel {
        return;
    }
    let dimension = host.dimension();
    let Some(target) = with(|u| active_guide(u, dimension)) else { return };
    let t = event.view.game_time.rem_euclid(i64::from(guide::PULSE_PERIOD)) as f32 + event.view.partial_tick;
    let glow = guide::pulse(t);
    let b = target.container.bounds();
    // Dos pasadas: una tenue que atraviesa los bloques y otra más fuerte donde se ve de verdad.
    let mut lines = Vec::with_capacity(24);
    for (from, to) in guide::box_edges(b, 0.01) {
        lines.push(mod_api::WorldLine::new(from, to, guide::amber(0.35 * glow), 1.5, mod_api::WorldDepth::ThroughWalls));
        lines.push(mod_api::WorldLine::new(from, to, guide::amber(glow), 1.0 + 1.5 * glow, mod_api::WorldDepth::Tested));
    }
    let _ = event.draw.lines(&lines);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Container, ContainerKind, Line};

    fn container(pos: [i32; 3]) -> Container {
        Container { kind: ContainerKind::Chest, pos, pos2: None, lines: vec![Line { item: 0, direct: 4, nested: 0 }] }
    }

    fn state_with(containers: Vec<Container>) -> State {
        let mut u = State::new();
        u.snapshot = Some(Snapshot {
            dimension: "minecraft:overworld".into(),
            radius: 32,
            truncated: false,
            items: vec!["minecraft:diamond".into()],
            containers,
        });
        u.infos = vec![ItemInfo::new("minecraft:diamond", "Diamante", &[], false)];
        u
    }

    #[test]
    fn selecting_another_result_turns_the_signal_off() {
        let mut u = state_with(vec![container([0, 64, 0]), container([5, 64, 0])]);
        u.select(0);
        u.toggle_guide("minecraft:overworld");
        assert_eq!(u.guide.as_ref().map(|g| g.container.pos), Some([0, 64, 0]));
        // Volver a elegir el mismo no la apaga.
        u.select(0);
        assert!(u.guide.is_some());
        u.select(1);
        assert!(u.guide.is_none(), "otro resultado apaga la señal");
        assert_eq!(u.selected, Some([5, 64, 0]));
    }

    #[test]
    fn locate_toggles_the_signal_for_the_selected_container() {
        let mut u = state_with(vec![container([0, 64, 0])]);
        u.toggle_guide("minecraft:overworld");
        assert!(u.guide.is_none(), "sin elección no hay señal");
        u.select(0);
        u.toggle_guide("minecraft:the_nether");
        assert_eq!(u.guide.as_ref().map(|g| g.dimension.as_str()), Some("minecraft:the_nether"));
        u.toggle_guide("minecraft:the_nether");
        assert!(u.guide.is_none());
    }

    #[test]
    fn cancel_clears_search_selection_and_signal() {
        let mut u = state_with(vec![container([0, 64, 0])]);
        u.set_query("diamante".into());
        u.select(0);
        u.toggle_guide("minecraft:overworld");
        u.cancel();
        assert!(u.query.is_empty() && u.parsed.is_empty());
        assert_eq!((u.selected, u.guide.is_some()), (None, false));
        assert!(u.rows_dirty);
    }

    #[test]
    fn rows_follow_the_query_and_the_view() {
        let mut u = state_with(vec![container([0, 64, 0]), container([5, 64, 0])]);
        u.rebuild_rows([0.5, 64.5, 0.5]);
        assert_eq!(u.results, 2);
        assert!(matches!(u.rows[0], Row::ItemHeader { total: 8, containers: 2, .. }));
        u.view = View::ByContainer;
        u.rebuild_rows([0.5, 64.5, 0.5]);
        assert!(matches!(u.rows[0], Row::ContainerHeader { container: 0, total: 4 }));
        u.set_query("espada".into());
        u.rebuild_rows([0.5, 64.5, 0.5]);
        assert_eq!((u.results, u.rows.len()), (0, 0));
        assert!(!u.rows_dirty);
    }

    #[test]
    fn a_vanished_container_is_dropped_only_when_it_was_in_view() {
        let me = [0.5, 64.5, 0.5];
        // El cofre elegido ya no está en la instantánea y estaba cerca: se ha roto.
        let mut u = state_with(vec![container([0, 64, 0]), container([5, 64, 0])]);
        u.select(1);
        u.toggle_guide("minecraft:overworld");
        u.snapshot.as_mut().unwrap().containers.remove(1);
        u.drop_vanished(me);
        assert_eq!((u.selected, u.guide.is_some()), (None, false));

        // Lejos (cerca del borde del radio), que falte no prueba nada.
        let mut u = state_with(vec![container([0, 64, 0]), container([31, 64, 0])]);
        u.select(1);
        u.toggle_guide("minecraft:overworld");
        u.snapshot.as_mut().unwrap().containers.remove(1);
        u.drop_vanished(me);
        assert!(u.guide.is_some() && u.selected.is_some());

        // Una lista recortada tampoco prueba nada.
        let mut u = state_with(vec![container([0, 64, 0]), container([5, 64, 0])]);
        u.select(1);
        u.snapshot.as_mut().unwrap().containers.remove(1);
        u.snapshot.as_mut().unwrap().truncated = true;
        u.drop_vanished(me);
        assert!(u.selected.is_some());
    }

    #[test]
    fn a_signal_from_another_dimension_is_not_active() {
        let mut u = state_with(vec![container([0, 64, 0])]);
        u.select(0);
        u.toggle_guide("minecraft:the_nether");
        assert!(active_guide(&u, "minecraft:the_nether").is_some());
        assert!(active_guide(&u, "minecraft:overworld").is_none(), "resultados independientes por dimensión");
    }
}
