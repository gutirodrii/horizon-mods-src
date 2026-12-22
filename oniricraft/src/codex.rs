//! El Códice Onírico: la pantalla propia del mod. El Registro de anomalías (cada especie con su
//! ficha, o su silueta y una pista si aún no la has visto), el progreso del soñador, las últimas
//! noches con su mapa y una guía con los próximos objetivos.
use std::collections::HashMap;
use std::sync::Mutex;

use mod_api::{ClientHost, DrawContext, Flow, GuiEntity, GuiEntityLook, GuiEntityView, ItemKey, Tag, Text};

use crate::anomaly::{self, Category, Id, Rarity, Spec, Species};
use crate::journal::{self, Ending, Entry};
use crate::state::PlayerState;
use crate::ui::{self, SMALL};
use crate::{client, config, level, lucidity, MOD_ID};

/// Id de la tecla que abre el Códice.
pub const KEY: &str = "codice";
pub const KEY_LABEL: &str = "key.oniricraft.codice";
pub const KEY_DEFAULT: &str = "key.keyboard.j";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Registro,
    Progreso,
    Noches,
    Guia,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Registro, Tab::Progreso, Tab::Noches, Tab::Guia];

    fn name(self) -> &'static str {
        match self {
            Tab::Registro => "Registro",
            Tab::Progreso => "Progreso",
            Tab::Noches => "Noches",
            Tab::Guia => "Guía",
        }
    }
}

struct Ui {
    state: PlayerState,
    tab: Tab,
    /// Categoría que se ve en el Registro (`None`: todas).
    filter: Option<Category>,
    selected: Option<Id>,
    /// Filas del Registro ya pasadas.
    scroll: usize,
    /// Noche elegida, contando desde la última (0).
    night: usize,
    night_scroll: usize,
    size: [f32; 2],
    clock: u32,
    close: bool,
    icons: HashMap<&'static str, Option<ItemKey>>,
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);

fn with_ui<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut g = UI.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(|| Ui {
        state: PlayerState::default(),
        tab: Tab::Registro,
        filter: None,
        selected: None,
        scroll: 0,
        night: 0,
        night_scroll: 0,
        size: [427.0, 240.0],
        clock: 0,
        close: false,
        icons: HashMap::new(),
    }))
}

/// El servidor manda el Registro, el nivel y el diario.
pub fn receive(lines: Vec<String>) {
    with_ui(|u| {
        u.state = PlayerState::from_lines(lines.iter().map(String::as_str));
        u.night = u.night.min(u.state.journal.len().saturating_sub(1));
    });
}

pub fn open(host: &mut dyn ClientHost) -> bool {
    if host.mod_screen() == Some(MOD_ID) || !host.mod_screen_open(MOD_ID) {
        return false;
    }
    with_ui(|u| u.close = false);
    let _ = host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:item.book.page_turn"), 0);
    true
}

pub fn tick(host: &mut dyn ClientHost) {
    if host.consume_click(MOD_ID, KEY) {
        open(host);
    }
    let open = host.mod_screen() == Some(MOD_ID);
    let close = with_ui(|u| {
        u.clock = u.clock.wrapping_add(1);
        std::mem::take(&mut u.close) && open
    });
    if close {
        host.mod_screen_close(MOD_ID);
    }
}

// ───────────────────────────── disposición ─────────────────────────────

/// Lado de una casilla del Registro y su paso.
const CELL: f32 = 22.0;
const PITCH: f32 = 24.0;
/// Alto de una fila de la lista de noches.
const NIGHT_ROW: f32 = 17.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub panel: [f32; 4],
    pub close: [f32; 4],
    pub tabs: [[f32; 4]; 4],
    pub body: [f32; 4],
}

pub fn layout(size: [f32; 2]) -> Layout {
    let w = (size[0] - 16.0).clamp(250.0, 440.0);
    let h = (size[1] - 12.0).clamp(170.0, 256.0);
    let x = ((size[0] - w) / 2.0).round();
    let y = ((size[1] - h) / 2.0).round();
    let tab_w = ((w - 16.0 - 6.0) / 4.0).floor();
    let mut tabs = [[0.0; 4]; 4];
    for (i, t) in tabs.iter_mut().enumerate() {
        *t = [x + 8.0 + i as f32 * (tab_w + 2.0), y + 26.0, tab_w, 15.0];
    }
    Layout { panel: [x, y, w, h], close: [x + w - 17.0, y + 6.0, 11.0, 11.0], tabs, body: [x + 8.0, y + 46.0, w - 16.0, h - 54.0] }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegistryLayout {
    /// Todas y las cuatro categorías.
    pub chips: [[f32; 4]; 5],
    pub grid: [f32; 4],
    pub cols: usize,
    pub rows: usize,
    pub detail: [f32; 4],
}

pub fn registry_layout(body: [f32; 4]) -> RegistryLayout {
    let detail_w = (body[2] * 0.36).clamp(104.0, 150.0).round();
    let left_w = body[2] - detail_w - 6.0;
    let chip_w = ((left_w - 8.0) / 5.0).floor();
    let mut chips = [[0.0; 4]; 5];
    for (i, c) in chips.iter_mut().enumerate() {
        *c = [body[0] + i as f32 * (chip_w + 2.0), body[1], chip_w, 20.0];
    }
    let grid = [body[0], body[1] + 25.0, left_w - 6.0, body[3] - 25.0];
    let cols = (((grid[2] + PITCH - CELL) / PITCH).floor() as usize).max(1);
    let rows = (((grid[3] + PITCH - CELL) / PITCH).floor() as usize).max(1);
    RegistryLayout { chips, grid, cols, rows, detail: [body[0] + left_w + 6.0, body[1], detail_w, body[3]] }
}

/// Las especies que se ven con el filtro puesto, en el orden del Registro.
pub fn listed(filter: Option<Category>) -> Vec<&'static Species> {
    anomaly::catalog().iter().filter(|s| filter.is_none_or(|c| s.category == c)).collect()
}

/// Número de una especie en el Registro (desde 1).
pub fn number(id: Id) -> usize {
    anomaly::catalog().iter().position(|s| s.id == id).map_or(0, |i| i + 1)
}

pub fn max_scroll(count: usize, cols: usize, rows: usize) -> usize {
    count.div_ceil(cols.max(1)).saturating_sub(rows)
}

/// Rectángulo de la casilla `index` con `scroll` filas pasadas (`None`: fuera de la vista).
pub fn cell_rect(l: &RegistryLayout, index: usize, scroll: usize) -> Option<[f32; 4]> {
    let row = (index / l.cols).checked_sub(scroll)?;
    (row < l.rows).then(|| [l.grid[0] + (index % l.cols) as f32 * PITCH, l.grid[1] + row as f32 * PITCH, CELL, CELL])
}

/// Índice de la casilla bajo el ratón.
pub fn cell_at(l: &RegistryLayout, mouse: [f32; 2], scroll: usize, count: usize) -> Option<usize> {
    let (dx, dy) = (mouse[0] - l.grid[0], mouse[1] - l.grid[1]);
    if dx < 0.0 || dy < 0.0 {
        return None;
    }
    let (col, row) = ((dx / PITCH) as usize, (dy / PITCH) as usize);
    if col >= l.cols || row >= l.rows || dx - col as f32 * PITCH >= CELL || dy - row as f32 * PITCH >= CELL {
        return None;
    }
    let index = (row + scroll) * l.cols + col;
    (index < count).then_some(index)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NightsLayout {
    pub list: [f32; 4],
    pub rows: usize,
    pub detail: [f32; 4],
}

pub fn nights_layout(body: [f32; 4]) -> NightsLayout {
    let list_w = (body[2] * 0.36).clamp(100.0, 150.0).round();
    NightsLayout {
        list: [body[0], body[1], list_w, body[3]],
        rows: ((body[3] / NIGHT_ROW).floor() as usize).max(1),
        detail: [body[0] + list_w + 8.0, body[1], body[2] - list_w - 8.0, body[3]],
    }
}

// ───────────────────────────── objetivos ─────────────────────────────

/// Un objetivo de la guía: qué hay que hacer, lo conseguido y la meta.
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    pub text: String,
    pub have: u32,
    pub need: u32,
}

impl Goal {
    pub fn done(&self) -> bool {
        self.have >= self.need
    }
}

/// Los objetivos del soñador, de los primeros pasos a completar el Registro.
pub fn goals(s: &PlayerState) -> Vec<Goal> {
    let goal = |text: &str, have: u32, need: u32| Goal { text: text.to_owned(), have: have.min(need), need };
    let categories = Category::ALL.iter().filter(|c| s.found_in(**c) > 0).count() as u32;
    let epic = s.registry.keys().filter_map(|id| anomaly::species(*id)).any(|sp| sp.rarity == Rarity::Epic);
    let species = s.registry.len() as u32;
    let total = anomaly::catalog().len() as u32;
    vec![
        goal("Sueña por primera vez", s.nights, 1),
        goal("Detecta tu primera anomalía", s.total_detected, 1),
        goal("Registra una de cada categoría", categories, 4),
        goal("Consigue una Noche Perfecta", s.perfect, 1),
        goal("Alcanza el nivel 5 (Sonámbulo)", s.level(), 5),
        goal("Registra 25 especies", species, 25),
        goal("Encuentra una Legendaria", u32::from(epic), 1),
        goal("Alcanza el nivel 10 (Soñador)", s.level(), 10),
        goal("Registra 75 especies", species, 75),
        goal("Completa el Registro", species, total),
    ]
}

// ───────────────────────────── dibujo ─────────────────────────────

const INK: u32 = 0xFFE8DCFF;
const DIM: u32 = 0xFFA898C8;
const FAINT: u32 = 0xFF6A5A9C;
const GOLD: u32 = 0xFFFFE08A;
const GREEN: u32 = 0xFF8AF0A0;
const LINE: u32 = 0xFF3A2E66;

fn icon(u: &mut Ui, host: &dyn ClientHost, id: &'static str) -> Option<ItemKey> {
    *u.icons.entry(id).or_insert_with(|| client::item_key(host, id))
}

fn stack_data(slot: &str, item: &str) -> mod_api::Compound {
    let stack = Tag::compound([("id", Tag::String(item.into())), ("count", Tag::Int(1))]);
    match Tag::compound([("equipment", Tag::compound([(slot, stack)]))]) {
        Tag::Compound(c) => c,
        _ => mod_api::Compound::new(),
    }
}

/// Alto y ancho aproximados de un mob, en bloques, para encajarlo en su recuadro.
fn mob_size(mob: &str) -> (f32, f32) {
    match mob {
        "minecraft:chicken" | "minecraft:cat" => (0.7, 0.5),
        "minecraft:rabbit" | "minecraft:frog" => (0.5, 0.5),
        "minecraft:pig" => (0.9, 0.9),
        "minecraft:wolf" => (0.85, 0.7),
        "minecraft:sheep" => (1.3, 0.9),
        "minecraft:cow" => (1.4, 0.9),
        "minecraft:horse" => (1.6, 1.4),
        "minecraft:spider" => (0.9, 1.4),
        "minecraft:iron_golem" => (2.7, 1.4),
        _ => (1.95, 0.7),
    }
}

/// La criatura de una especie para dibujarla, y los píxeles por bloque con los que cabe en `rect`.
fn creature(spec: Spec, rect: [f32; 4]) -> Option<(GuiEntity, f32)> {
    let mob = spec.mob()?;
    let data = match spec {
        Spec::Armed { item, .. } => stack_data("mainhand", item),
        Spec::Hat { item, .. } => stack_data("head", item),
        _ => mod_api::Compound::new(),
    };
    let (h, w) = mob_size(mob);
    let fit = (rect[3] * 0.72 / h).min(rect[2] * 0.6 / w);
    // Las de tamaño imposible se ven pequeñas o enormes en su recuadro.
    let factor = match spec {
        Spec::Sized { scale, .. } if scale < 1.0 => 0.5,
        Spec::Sized { .. } => 1.3,
        _ => 1.0,
    };
    Some((GuiEntity::Kind { kind: mob.to_owned(), data }, fit * factor))
}

/// Estrellas que titilan sobre el fondo del panel.
fn stars(draw: &mut dyn DrawContext, r: [f32; 4], clock: f32) {
    for i in 0..46u32 {
        let h = crate::rng::mix(u64::from(i), 0x51AB);
        let x = r[0] + 3.0 + (h % 1000) as f32 / 1000.0 * (r[2] - 6.0);
        let y = r[1] + 3.0 + ((h >> 12) % 1000) as f32 / 1000.0 * (r[3] - 6.0);
        let a = 0.15 + 0.45 * ui::pulse(clock + ((h >> 24) % 97) as f32, 50.0 + ((h >> 32) % 60) as f32);
        draw.fill([x.round(), y.round(), 1.0, 1.0], ui::fade(0xFFCFC0FF, a));
    }
}

fn header(draw: &mut dyn DrawContext, text: &str, x: f32, y: f32, w: f32) -> f32 {
    ui::text(draw, text, x, y, SMALL, FAINT, false);
    draw.fill([x, y + 8.0, w, 1.0], LINE);
    y + 12.0
}

pub fn render(host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let size = event.draw.size();
    let mouse = event.screen.mouse;
    let partial = event.screen.partial_tick;
    with_ui(|u| {
        u.size = size;
        draw_screen(host, event.draw, u, mouse, partial);
    });
}

fn draw_screen(host: &dyn ClientHost, draw: &mut dyn DrawContext, u: &mut Ui, mouse: [f32; 2], partial: f32) {
    let l = layout(u.size);
    let clock = u.clock as f32 + partial;
    let [px, py, pw, ph] = l.panel;
    draw.fill([0.0, 0.0, u.size[0], u.size[1]], 0xB4060310);
    draw.fill_gradient(l.panel, 0xF81C1338, 0xF80A0716);
    stars(draw, l.panel, clock);
    ui::outline(draw, l.panel, 0xFF7A6AB8);
    ui::outline(draw, [px + 1.0, py + 1.0, pw - 2.0, ph - 2.0], 0xFF2A2050);
    for (cx, cy) in [(px, py), (px + pw - 3.0, py), (px, py + ph - 3.0), (px + pw - 3.0, py + ph - 3.0)] {
        draw.fill([cx, cy, 3.0, 3.0], 0xFFE8C860);
    }

    // Cabecera: título, nivel y cerrar.
    let lvl = u.state.level();
    let (into, needed) = level::progress(u.state.xp);
    let fraction = needed.map_or(1.0, |n| into as f32 / n.max(1) as f32);
    client::moon(draw, [px + 16.0, py + 13.0], 7.0, fraction);
    ui::text(draw, "CÓDICE ONÍRICO", px + 28.0, py + 8.0, 1.25, INK, true);
    let badge = format!("Nv {lvl} · {}", level::rank(lvl));
    let right = l.close[0] - 6.0;
    ui::right(draw, &badge, right, py + 6.0, 1.0, GOLD, true);
    let bw = ui::width(draw, &badge, 1.0).max(60.0);
    ui::bar(draw, [right - bw, py + 17.0, bw, 4.0], fraction, 0xFF120C22, 0xFF9A7AF0);
    let hover_close = ui::inside(l.close, mouse);
    draw.fill(l.close, if hover_close { 0xFFB03050 } else { 0xFF3A2E66 });
    ui::centered(draw, "x", l.close[0] + l.close[2] / 2.0, l.close[1] + 1.0, 1.0, 0xFFFFFFFF, false);

    for (tab, r) in Tab::ALL.iter().zip(l.tabs) {
        let active = *tab == u.tab;
        let hover = ui::inside(r, mouse);
        draw.fill_gradient(r, if active { 0xFF5A4AA0 } else if hover { 0xFF34285E } else { 0xFF221A40 }, if active { 0xFF3A2E72 } else { 0xFF181230 });
        if active {
            draw.fill([r[0], r[1] + r[3] - 2.0, r[2], 2.0], 0xFFE8C860);
        }
        ui::centered(draw, tab.name(), r[0] + r[2] / 2.0, r[1] + 4.0, 1.0, if active { 0xFFFFFFFF } else { DIM }, active);
    }
    draw.fill([px + 8.0, l.tabs[0][1] + 15.0, pw - 16.0, 1.0], LINE);

    let _ = draw.push_clip(l.body);
    let tip = match u.tab {
        Tab::Registro => draw_registry(host, draw, u, l.body, mouse, clock),
        Tab::Progreso => draw_progress(draw, u, l.body, mouse, clock),
        Tab::Noches => draw_nights(draw, u, l.body, mouse),
        Tab::Guia => draw_guide(draw, u, l.body, clock),
    };
    let _ = draw.pop_clip();
    if let Some(lines) = tip {
        let lines: Vec<Text> = lines.into_iter().map(|(t, color)| {
            let mut text = Text::literal(&t);
            text.style.color = Some(color.into());
            text
        }).collect();
        let _ = draw.gui_tooltip(&lines, mouse);
    }
}

type Tip = Option<Vec<(String, &'static str)>>;

fn rarity_word(r: Rarity) -> &'static str {
    match r {
        Rarity::Common => "white",
        Rarity::Rare => "aqua",
        Rarity::Epic => "gold",
    }
}

fn draw_registry(host: &dyn ClientHost, draw: &mut dyn DrawContext, u: &mut Ui, body: [f32; 4], mouse: [f32; 2], clock: f32) -> Tip {
    let l = registry_layout(body);
    let mut tip = None;
    // Categorías con lo que llevas de cada una.
    let total_found = u.state.registry.len();
    for (i, r) in l.chips.iter().enumerate() {
        let category = i.checked_sub(1).map(|c| Category::ALL[c]);
        let (name, have, all, color) = match category {
            None => ("Todas", total_found, anomaly::catalog().len(), 0xFFE8DCFF),
            Some(c) => (c.name(), u.state.found_in(c) as usize, anomaly::count_in(c), c.color()),
        };
        let active = u.filter == category;
        let hover = ui::inside(*r, mouse);
        draw.fill(*r, if active { 0xFF3A2E72 } else if hover { 0xFF2A2050 } else { 0xFF181230 });
        ui::outline(draw, *r, if active { color } else { LINE });
        let scale = SMALL.min((r[2] - 4.0) / draw.text_width(name).max(1.0));
        ui::centered(draw, name, r[0] + r[2] / 2.0, r[1] + 3.0, scale, if active { 0xFFFFFFFF } else { color }, false);
        ui::centered(draw, &format!("{have}/{all}"), r[0] + r[2] / 2.0, r[1] + 11.0, SMALL, DIM, false);
        draw.fill([r[0] + 1.0, r[1] + r[3] - 2.0, (r[2] - 2.0) * (have as f32 / all.max(1) as f32), 1.0], color);
    }

    let species = listed(u.filter);
    u.scroll = u.scroll.min(max_scroll(species.len(), l.cols, l.rows));
    let hovered = cell_at(&l, mouse, u.scroll, species.len());
    for (i, sp) in species.iter().enumerate() {
        let Some(r) = cell_rect(&l, i, u.scroll) else { continue };
        let seen = u.state.registry.get(&sp.id).copied().unwrap_or(0);
        let known = seen > 0;
        let selected = u.selected == Some(sp.id);
        let hover = hovered == Some(i);
        draw.fill_gradient(r, if known { 0xFF2A1F4E } else { 0xFF15102A }, if known { 0xFF1A1334 } else { 0xFF0E0A1C });
        let border = if selected {
            ui::mix(0xFFFFFFFF, GOLD, ui::pulse(clock, 24.0))
        } else if hover {
            0xFFB8A8F0
        } else if known {
            ui::fade(sp.rarity.color(), 0.75)
        } else {
            0xFF2A2248
        };
        ui::outline(draw, r, border);
        if known {
            if let Some(key) = icon(u, host, sp.icon) {
                draw.item(key, [r[0] + 3.0, r[1] + 3.0], 16.0);
            }
            if sp.rarity == Rarity::Epic {
                draw.fill([r[0] + r[2] - 4.0, r[1] + 2.0, 2.0, 2.0], ui::fade(GOLD, 0.4 + 0.6 * ui::pulse(clock + i as f32 * 7.0, 30.0)));
            }
        } else {
            ui::centered(draw, "?", r[0] + r[2] / 2.0, r[1] + 7.0, 1.0, 0xFF4A3E78, false);
        }
        if hover {
            tip = Some(if known {
                vec![(sp.name.clone(), rarity_word(sp.rarity)), (format!("Nº {:03} · {}", number(sp.id), sp.category.singular()), "gray")]
            } else {
                vec![("???".to_owned(), "gray"), (format!("Nº {:03} · {}", number(sp.id), sp.category.singular()), "dark_gray")]
            });
        }
    }
    // Barra de desplazamiento.
    let max = max_scroll(species.len(), l.cols, l.rows);
    if max > 0 {
        let track = [l.grid[0] + l.grid[2] + 1.0, l.grid[1], 3.0, l.rows as f32 * PITCH - 2.0];
        draw.fill(track, 0xFF181230);
        let thumb = (track[3] * l.rows as f32 / (max + l.rows) as f32).max(8.0);
        draw.fill([track[0], track[1] + (track[3] - thumb) * u.scroll as f32 / max as f32, 3.0, thumb], 0xFF7A6AB8);
    }

    let shown = u.selected.and_then(anomaly::species).or_else(|| hovered.map(|i| species[i]));
    draw_card(host, draw, u, l.detail, shown, clock);
    tip
}

/// La ficha de una especie: su retrato, su nombre y cómo se detecta; o su silueta y una pista.
fn draw_card(host: &dyn ClientHost, draw: &mut dyn DrawContext, u: &mut Ui, r: [f32; 4], sp: Option<&'static Species>, clock: f32) {
    draw.fill(r, 0x70080612);
    ui::outline(draw, r, LINE);
    let (x, w) = (r[0] + 6.0, r[2] - 12.0);
    let Some(sp) = sp else {
        let y = ui::paragraph(draw, "Elige una casilla para ver su ficha.", x, r[1] + 8.0, w, 1.0, DIM);
        let y = ui::paragraph(draw, "Las casillas con «?» son anomalías que aún no has detectado: su ficha te da una pista.", x, y + 6.0, w, SMALL, FAINT);
        let mut y = y + 8.0;
        for rarity in [Rarity::Common, Rarity::Rare, Rarity::Epic] {
            draw.fill([x, y + 1.0, 5.0, 5.0], rarity.color());
            ui::text(draw, &format!("{} · {} XP", rarity.name(), rarity.xp()), x + 9.0, y, SMALL, DIM, false);
            y += 9.0;
        }
        return;
    };
    let seen = u.state.registry.get(&sp.id).copied().unwrap_or(0);
    let known = seen > 0;
    ui::text(draw, &format!("Nº {:03}", number(sp.id)), x, r[1] + 5.0, SMALL, FAINT, false);
    ui::right(draw, sp.category.singular(), r[0] + r[2] - 6.0, r[1] + 5.0, SMALL, sp.category.color(), false);

    // El retrato.
    let box_h = (r[3] * 0.36).clamp(44.0, 70.0).round();
    let frame = [x, r[1] + 15.0, w, box_h];
    draw.fill_gradient(frame, 0xFF241A48, 0xFF0C0818);
    ui::outline(draw, frame, if known { sp.rarity.color() } else { 0xFF2A2248 });
    let center = [frame[0] + frame[2] / 2.0, frame[1] + frame[3] / 2.0];
    if known {
        let mut drawn = false;
        if let Some((entity, size)) = creature(sp.spec, frame) {
            let view = GuiEntityView::new(
                [frame[0] + 1.0, frame[1] + 1.0, frame[0] + frame[2] - 1.0, frame[1] + frame[3] - 1.0],
                size,
                0.0625,
                GuiEntityLook::Turned { yaw: (clock * 2.0) % 360.0, pitch: 0.0 },
            );
            drawn = draw.entity(&entity, view).is_ok();
        }
        if !drawn {
            // Un halo y el objeto, que flota despacio.
            ui::disc(draw, center, box_h * 0.34, ui::fade(sp.rarity.color(), 0.10 + 0.06 * ui::pulse(clock, 40.0)));
            if let Some(key) = icon(u, host, sp.icon) {
                let s = (box_h * 0.62).round();
                let bob = (clock / 14.0).sin() * 2.0;
                draw.item(key, [(center[0] - s / 2.0).round(), (center[1] - s / 2.0 + bob).round()], s);
            }
        }
    } else {
        ui::centered(draw, "?", center[0], center[1] - 14.0, 3.5, ui::mix(0xFF3A2E66, 0xFF7A6AB8, ui::pulse(clock, 50.0)), false);
    }

    let mut y = frame[1] + box_h + 5.0;
    if known {
        y = ui::paragraph(draw, &sp.name, x, y, w, 1.0, sp.rarity.color());
        ui::text(draw, sp.rarity.name(), x, y + 1.0, SMALL, sp.rarity.color(), false);
        let times = if seen == 1 { "Vista 1 vez".to_owned() } else { format!("Vista {seen} veces") };
        ui::right(draw, &times, r[0] + r[2] - 6.0, y + 1.0, SMALL, DIM, false);
        y += 11.0;
        draw.fill([x, y, w, 1.0], LINE);
        y = ui::paragraph(draw, sp.spec.hint(), x, y + 4.0, w, SMALL, INK);
        y = ui::paragraph(draw, sp.spec.how(), x, y + 3.0, w, SMALL, DIM);
        ui::text(draw, &format!("+{} XP · {} fragm.", sp.rarity.xp(), sp.rarity.fragments()), x, y + 3.0, SMALL, GREEN, false);
    } else {
        y = ui::paragraph(draw, "???", x, y, w, 1.0, FAINT);
        ui::text(draw, &format!("{} · sin registrar", sp.rarity.name()), x, y + 1.0, SMALL, ui::fade(sp.rarity.color(), 0.7), false);
        y += 11.0;
        draw.fill([x, y, w, 1.0], LINE);
        ui::text(draw, "PISTA", x, y + 4.0, SMALL, GOLD, false);
        y = ui::paragraph(draw, sp.spec.hint(), x, y + 13.0, w, SMALL, INK);
        y = ui::paragraph(draw, sp.spec.how(), x, y + 3.0, w, SMALL, DIM);
        ui::text(draw, &format!("+{} XP la primera vez", sp.rarity.xp() * level::NEW_SPECIES_FACTOR), x, y + 3.0, SMALL, GREEN, false);
    }
}

fn stat(draw: &mut dyn DrawContext, label: &str, value: &str, x: f32, y: f32, w: f32) -> f32 {
    ui::text(draw, label, x, y, SMALL, DIM, false);
    ui::right(draw, value, x + w, y, SMALL, INK, false);
    y + 9.0
}

fn draw_progress(draw: &mut dyn DrawContext, u: &mut Ui, body: [f32; 4], mouse: [f32; 2], clock: f32) -> Tip {
    let s = &u.state;
    let lvl = s.level();
    let (into, needed) = level::progress(s.xp);
    let fraction = needed.map_or(1.0, |n| into as f32 / n.max(1) as f32);
    let left_w = (body[2] * 0.46).round();
    let (x, mut y) = (body[0], body[1]);

    // El emblema: la luna se llena con la experiencia del nivel.
    let c = [x + 24.0, y + 24.0];
    ui::disc(draw, c, 23.0 + ui::pulse(clock, 60.0), 0x30B8A0FF);
    client::moon(draw, c, 20.0, fraction);
    let number = lvl.to_string();
    ui::centered(draw, &number, c[0] + 1.0, c[1] - 8.0, 2.0, 0xFF2A1D4A, false);
    ui::text(draw, level::rank(lvl), x + 52.0, y + 4.0, 1.25, GOLD, true);
    ui::text(draw, &format!("Nivel de Soñador {lvl} de {}", level::MAX_LEVEL), x + 52.0, y + 17.0, SMALL, DIM, false);
    ui::bar(draw, [x + 52.0, y + 27.0, left_w - 58.0, 7.0], fraction, 0xFF120C22, 0xFF9A7AF0);
    let xp = match needed {
        Some(n) => format!("{into} / {n} XP"),
        None => format!("{} XP · nivel máximo", s.xp),
    };
    ui::text(draw, &xp, x + 52.0, y + 37.0, SMALL, INK, false);
    y += 54.0;

    let w = left_w - 6.0;
    y = header(draw, "TU HISTORIA", x, y, w);
    let stats = s.stats();
    y = stat(draw, "Noches soñadas", &stats.nights.to_string(), x, y, w);
    y = stat(draw, "Anomalías detectadas", &stats.total_detected.to_string(), x, y, w);
    y = stat(draw, "Noches perfectas", &stats.perfect.to_string(), x, y, w);
    y = stat(draw, "Mejor lucidez", &format!("{} · {}", stats.best_lucidity, lucidity::name(stats.best_lucidity)), x, y, w);
    y = stat(draw, "Anomalías por sueño", &format!("{} o más", level::anomaly_count(lvl, 0)), x, y, w);
    let tier = ["madera y cuero", "piedra y malla", "hierro", "diamante"][level::gear_tier(lvl).min(3)];
    y = stat(draw, "Equipo del sueño", tier, x, y, w);
    y += 3.0;
    y = header(draw, "EL REGISTRO", x, y, w);
    for category in Category::ALL {
        let (have, all) = (s.found_in(category), anomaly::count_in(category) as u32);
        ui::text(draw, category.name(), x, y, SMALL, category.color(), false);
        ui::right(draw, &format!("{have}/{all}"), x + w, y, SMALL, INK, false);
        ui::bar(draw, [x + 52.0, y + 1.0, w - 52.0 - 34.0, 5.0], have as f32 / all.max(1) as f32, 0xFF120C22, category.color());
        y += 9.0;
    }

    // A la derecha: lo que da cada nivel y los títulos.
    let rx = body[0] + left_w + 6.0;
    let rw = body[2] - left_w - 6.0;
    let mut y = header(draw, "RECOMPENSAS DE NIVEL", rx, body[1], rw);
    for (at, text) in level::PERKS {
        let reached = lvl >= at;
        draw.fill([rx, y + 1.0, 5.0, 5.0], if reached { GREEN } else { 0xFF2A2248 });
        ui::text(draw, &format!("Nv {at}"), rx + 9.0, y, SMALL, if reached { GREEN } else { FAINT }, false);
        ui::text(draw, text, rx + 34.0, y, SMALL, if reached { INK } else { DIM }, false);
        y += 9.0;
    }
    y += 3.0;
    y = header(draw, "TÍTULOS", rx, y, rw);
    let mut tip = None;
    let progress = journal::title_progress(&stats);
    for (i, (name, how)) in journal::TITLES.iter().enumerate() {
        let (have, goal) = progress[i];
        let earned = s.titles & (1 << i) != 0 || have >= goal;
        let row = [rx, y - 1.0, rw, 10.0];
        if ui::inside(row, mouse) {
            draw.fill(row, 0x40FFFFFF);
            tip = Some(vec![((*name).to_owned(), if earned { "gold" } else { "white" }), ((*how).to_owned(), "gray")]);
        }
        ui::diamond(draw, [rx + 3.0, y + 3.5], 3.0, if earned { GOLD } else { 0xFF2A2248 });
        ui::text(draw, name, rx + 9.0, y, SMALL, if earned { GOLD } else { DIM }, false);
        if earned {
            ui::right(draw, "conseguido", rx + rw, y, SMALL, GOLD, false);
        } else {
            ui::right(draw, &format!("{}/{goal}", have.min(goal)), rx + rw, y, SMALL, FAINT, false);
        }
        y += 10.0;
    }
    tip
}

/// La noche `index` contando desde la última.
fn night_at(journal: &[Entry], index: usize) -> Option<&Entry> {
    journal.len().checked_sub(index + 1).and_then(|i| journal.get(i))
}

fn ending_color(e: &Entry) -> u32 {
    match e.ending {
        Ending::Amanecer if e.goal > 0 && e.detected.len() as u32 >= e.goal => GOLD,
        Ending::Amanecer => 0xFF8AC8FF,
        Ending::Muerte => 0xFFFF6A6A,
        Ending::Interrumpido => FAINT,
    }
}

fn map_color(c: char) -> u32 {
    match c {
        'H' => 0xFFFF5A7A,
        'X' => GOLD,
        '#' => 0xFF4A7A52,
        '^' => 0xFF8A8AA0,
        '~' => 0xFF3A6AD8,
        _ => 0xFF120C22,
    }
}

fn draw_nights(draw: &mut dyn DrawContext, u: &mut Ui, body: [f32; 4], mouse: [f32; 2]) -> Tip {
    let l = nights_layout(body);
    let journal = &u.state.journal;
    if journal.is_empty() {
        ui::centered(draw, "Aún no has soñado ninguna noche.", body[0] + body[2] / 2.0, body[1] + 30.0, 1.0, DIM, false);
        ui::centered(draw, "Duerme en una cama: el sueño hará el resto.", body[0] + body[2] / 2.0, body[1] + 44.0, SMALL, FAINT, false);
        return None;
    }
    u.night = u.night.min(journal.len() - 1);
    u.night_scroll = u.night_scroll.min(journal.len().saturating_sub(l.rows));
    for row in 0..l.rows {
        let index = row + u.night_scroll;
        let Some(e) = night_at(journal, index) else { break };
        let r = [l.list[0], l.list[1] + row as f32 * NIGHT_ROW, l.list[2], NIGHT_ROW - 2.0];
        let selected = index == u.night;
        draw.fill(r, if selected { 0xFF3A2E72 } else if ui::inside(r, mouse) { 0xFF2A2050 } else { 0xFF181230 });
        draw.fill([r[0], r[1], 2.0, r[3]], ending_color(e));
        ui::text(draw, &format!("Noche {}", e.night), r[0] + 6.0, r[1] + 3.0, 1.0, if selected { 0xFFFFFFFF } else { INK }, false);
        let score = if e.goal > 0 { format!("{}/{}", e.detected.len(), e.goal) } else { e.detected.len().to_string() };
        ui::right(draw, &score, r[0] + r[2] - 4.0, r[1] + 4.0, SMALL, ending_color(e), false);
    }

    let Some(e) = night_at(journal, u.night) else { return None };
    let [x, y, w, _] = l.detail;
    ui::text(draw, &format!("Noche {}", e.night), x, y, 1.25, INK, true);
    ui::right(draw, &format!("Día {}", e.day), x + w, y + 2.0, SMALL, DIM, false);
    let perfect = e.goal > 0 && e.detected.len() as u32 >= e.goal;
    let ending = if perfect { "Noche perfecta." } else { e.ending.text() };
    ui::text(draw, ending, x, y + 14.0, SMALL, ending_color(e), false);
    ui::right(draw, &format!("Lucidez {} · {}", e.lucidity, lucidity::name(e.lucidity)), x + w, y + 14.0, SMALL, DIM, false);
    draw.fill([x, y + 24.0, w, 1.0], LINE);

    // El mapa del sueño visto desde arriba.
    let cell = 6.0;
    let map_y = y + 29.0;
    let side = plan_size(&e.map) as f32 * cell;
    draw.fill([x - 1.0, map_y - 1.0, side + 2.0, side + 2.0], 0xFF3A2E66);
    for (row, line) in e.map.iter().enumerate() {
        for (col, c) in line.chars().enumerate() {
            draw.fill([x + col as f32 * cell, map_y + row as f32 * cell, cell, cell], map_color(c));
        }
    }
    let legend = [('H', "Tu cama"), ('X', "Anomalía encontrada"), ('#', "Tierra"), ('^', "Alturas"), ('~', "Agua")];
    let lx = x + side + 8.0;
    for (i, (c, name)) in legend.iter().enumerate() {
        let ly = map_y + i as f32 * 9.0;
        draw.fill([lx, ly + 1.0, 5.0, 5.0], map_color(*c));
        ui::text(draw, name, lx + 9.0, ly, SMALL, DIM, false);
    }

    // Lo que encontraste.
    let mut ly = map_y + side.max(46.0) + 6.0;
    ly = header(draw, &format!("ENCONTRADAS · {}", e.detected.len()), x, ly, w);
    if e.detected.is_empty() {
        ui::text(draw, "Nada: el sueño guardó sus secretos.", x, ly, SMALL, FAINT, false);
    }
    let col_w = (w / 2.0).floor();
    for (i, id) in e.detected.iter().enumerate() {
        let Some(sp) = anomaly::species(*id) else { continue };
        let (cx, cy) = (x + (i % 2) as f32 * col_w, ly + (i / 2) as f32 * 9.0);
        draw.fill([cx, cy + 1.0, 4.0, 4.0], sp.category.color());
        let mut name = sp.name.clone();
        while name.chars().count() > 4 && ui::width(draw, &name, SMALL) > col_w - 10.0 {
            name = name.chars().take(name.chars().count() - 2).collect::<String>().trim_end().to_owned() + "…";
        }
        ui::text(draw, &name, cx + 7.0, cy, SMALL, sp.rarity.color(), false);
    }
    None
}

fn plan_size(map: &[String]) -> usize {
    map.len().max(map.iter().map(|l| l.chars().count()).max().unwrap_or(0))
}

fn draw_guide(draw: &mut dyn DrawContext, u: &mut Ui, body: [f32; 4], clock: f32) -> Tip {
    let left_w = (body[2] * 0.54).round();
    let (x, w) = (body[0], left_w - 8.0);
    let start = ui::time_text(config::dream_ticks() as i32);
    let bonus = config::bonus_ticks() / 20;
    let steps = [
        "Duerme en una cama. Abrirás los ojos dentro del sueño: tu casa, pero no del todo.".to_owned(),
        format!("Tienes {start} antes de que amanezca. Cada anomalía que encuentres suma {bonus} segundos."),
        "Busca lo que no encaja: criaturas raras, objetos gigantes, estructuras en el cielo y círculos en el suelo.".to_owned(),
        "Para detectarla, mírala fijamente un segundo. Los círculos se detectan quedándote dentro.".to_owned(),
        "El Sentido onírico (arriba, en el sueño) te dice si tienes una cerca.".to_owned(),
        "No llevas tu inventario: el sueño te da un arma, comida y armadura. Si mueres, despiertas con Peso Onírico.".to_owned(),
    ];
    let mut y = header(draw, "CÓMO SE SUEÑA", x, body[1], w);
    for (i, step) in steps.iter().enumerate() {
        ui::disc(draw, [x + 5.0, y + 4.0], 5.0, 0xFF5A4AA0);
        ui::centered(draw, &(i + 1).to_string(), x + 5.5, y + 1.0, SMALL, 0xFFFFFFFF, false);
        y = ui::paragraph(draw, step, x + 14.0, y, w - 14.0, SMALL, INK) + 3.0;
    }

    let rx = body[0] + left_w + 4.0;
    let rw = body[2] - left_w - 4.0;
    let mut y = header(draw, "TUS OBJETIVOS", rx, body[1], rw);
    let goals = goals(&u.state);
    let next = goals.iter().position(|g| !g.done());
    for (i, g) in goals.iter().enumerate() {
        let done = g.done();
        let is_next = next == Some(i);
        if is_next {
            draw.fill([rx - 2.0, y - 2.0, rw + 2.0, 19.0], ui::fade(0xFF5A4AA0, 0.35 + 0.25 * ui::pulse(clock, 40.0)));
        }
        ui::diamond(draw, [rx + 3.0, y + 3.5], 3.0, if done { GREEN } else if is_next { GOLD } else { 0xFF2A2248 });
        ui::text(draw, &g.text, rx + 9.0, y, SMALL, if done { GREEN } else if is_next { 0xFFFFFFFF } else { DIM }, false);
        if is_next {
            ui::bar(draw, [rx + 9.0, y + 9.0, rw - 50.0, 5.0], g.have as f32 / g.need.max(1) as f32, 0xFF120C22, GOLD);
            ui::right(draw, &format!("{}/{}", g.have, g.need), rx + rw - 2.0, y + 8.0, SMALL, GOLD, false);
            y += 9.0;
        } else if !done && g.need > 1 {
            ui::right(draw, &format!("{}/{}", g.have, g.need), rx + rw - 2.0, y, SMALL, FAINT, false);
        }
        y += 10.0;
    }
    None
}

// ───────────────────────────── ratón y teclado ─────────────────────────────

fn click_sound(host: &dyn ClientHost) {
    let _ = host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.button.click"), 0);
}

/// Aplica un clic en `mouse`; dice si tocó algo.
fn press(u: &mut Ui, mouse: [f32; 2]) -> bool {
    let l = layout(u.size);
    if ui::inside(l.close, mouse) {
        u.close = true;
        return true;
    }
    if let Some(i) = l.tabs.iter().position(|r| ui::inside(*r, mouse)) {
        u.tab = Tab::ALL[i];
        return true;
    }
    match u.tab {
        Tab::Registro => {
            let r = registry_layout(l.body);
            if let Some(i) = r.chips.iter().position(|c| ui::inside(*c, mouse)) {
                u.filter = i.checked_sub(1).map(|c| Category::ALL[c]);
                u.scroll = 0;
                return true;
            }
            let species = listed(u.filter);
            if let Some(i) = cell_at(&r, mouse, u.scroll, species.len()) {
                let id = species[i].id;
                u.selected = if u.selected == Some(id) { None } else { Some(id) };
                return true;
            }
            false
        }
        Tab::Noches => {
            let n = nights_layout(l.body);
            if !ui::inside(n.list, mouse) {
                return false;
            }
            let index = ((mouse[1] - n.list[1]) / NIGHT_ROW) as usize + u.night_scroll;
            if index < u.state.journal.len() {
                u.night = index;
                return true;
            }
            false
        }
        _ => false,
    }
}

pub fn click(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if event.button == 0 && with_ui(|u| press(u, event.screen.mouse)) {
        click_sound(host);
    }
    Flow::Cancel
}

/// Mueve la lista que toca `steps` filas (positivo: hacia abajo).
fn wheel(u: &mut Ui, steps: i32) {
    let l = layout(u.size);
    let shift = |value: usize, max: usize| (value as i64 + i64::from(steps)).clamp(0, max as i64) as usize;
    match u.tab {
        Tab::Registro => {
            let r = registry_layout(l.body);
            u.scroll = shift(u.scroll, max_scroll(listed(u.filter).len(), r.cols, r.rows));
        }
        Tab::Noches => {
            let n = nights_layout(l.body);
            u.night_scroll = shift(u.night_scroll, u.state.journal.len().saturating_sub(n.rows));
        }
        _ => {}
    }
}

pub fn scroll(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    let dy = event.scroll[1];
    if dy.abs() > 1e-6 {
        with_ui(|u| wheel(u, if dy > 0.0 { -1 } else { 1 }));
    }
    Flow::Cancel
}

/// Teclas: E o la del Códice cierran; los números y las flechas cambian de pestaña.
fn key_press(u: &mut Ui, key: &str) -> bool {
    let current = Tab::ALL.iter().position(|t| *t == u.tab).unwrap_or(0);
    let tab = match key {
        "key.keyboard.e" | KEY_DEFAULT => {
            u.close = true;
            return true;
        }
        "key.keyboard.1" => 0,
        "key.keyboard.2" => 1,
        "key.keyboard.3" => 2,
        "key.keyboard.4" => 3,
        "key.keyboard.right" | "key.keyboard.tab" => (current + 1) % 4,
        "key.keyboard.left" => (current + 3) % 4,
        "key.keyboard.down" | "key.keyboard.page.down" => {
            wheel(u, 1);
            return true;
        }
        "key.keyboard.up" | "key.keyboard.page.up" => {
            wheel(u, -1);
            return true;
        }
        _ => return false,
    };
    u.tab = Tab::ALL[tab];
    true
}

pub fn key(host: &dyn ClientHost, event: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if with_ui(|u| key_press(u, event.key)) { Flow::Cancel } else { Flow::Continue }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui_of(size: [f32; 2]) -> Ui {
        Ui {
            state: PlayerState::default(),
            tab: Tab::Registro,
            filter: None,
            selected: None,
            scroll: 0,
            night: 0,
            night_scroll: 0,
            size,
            clock: 0,
            close: false,
            icons: HashMap::new(),
        }
    }

    fn center(r: [f32; 4]) -> [f32; 2] {
        [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
    }

    #[test]
    fn the_panel_fits_every_screen() {
        for size in [[320.0, 240.0], [427.0, 240.0], [480.0, 270.0], [640.0, 360.0], [960.0, 540.0]] {
            let l = layout(size);
            assert!(l.panel[0] >= 0.0 && l.panel[0] + l.panel[2] <= size[0], "{size:?}");
            assert!(l.panel[1] >= 0.0 && l.panel[1] + l.panel[3] <= size[1], "{size:?}");
            let r = registry_layout(l.body);
            assert!(r.cols >= 4 && r.rows >= 3, "{size:?}: {} x {}", r.cols, r.rows);
            // La rejilla y la ficha no se pisan ni se salen del cuerpo.
            assert!(r.grid[0] + r.cols as f32 * PITCH <= r.detail[0], "{size:?}");
            assert!(r.detail[0] + r.detail[2] <= l.body[0] + l.body[2] + 0.5, "{size:?}");
            assert!(r.chips[4][0] + r.chips[4][2] <= r.detail[0], "{size:?}");
        }
    }

    #[test]
    fn cells_and_clicks_agree() {
        let l = registry_layout(layout([480.0, 270.0]).body);
        let count = listed(None).len();
        for (index, scroll) in [(0, 0), (l.cols - 1, 0), (l.cols, 0), (l.cols * 3 + 2, 2)] {
            let r = cell_rect(&l, index, scroll).unwrap();
            assert_eq!(cell_at(&l, center(r), scroll, count), Some(index));
        }
        // Una fila ya pasada o más allá de la vista no tiene casilla.
        assert_eq!(cell_rect(&l, 0, 1), None);
        assert_eq!(cell_rect(&l, l.cols * l.rows, 0), None);
        // El hueco entre casillas no es ninguna.
        let first = cell_rect(&l, 0, 0).unwrap();
        assert_eq!(cell_at(&l, [first[0] + CELL + 1.0, first[1] + 2.0], 0, count), None);
        assert_eq!(cell_at(&l, center(first), 0, 0), None);
    }

    #[test]
    fn the_whole_registry_can_be_scrolled_to() {
        let l = registry_layout(layout([427.0, 240.0]).body);
        let count = listed(None).len();
        let max = max_scroll(count, l.cols, l.rows);
        assert!(max > 0);
        assert!(cell_rect(&l, count - 1, max).is_some());
        assert_eq!(max_scroll(3, 8, 5), 0);
    }

    #[test]
    fn filters_split_the_catalogue() {
        let all = listed(None).len();
        let parts: usize = Category::ALL.iter().map(|c| listed(Some(*c)).len()).sum();
        assert_eq!(all, parts);
        assert_eq!(number(listed(None)[0].id), 1);
        assert_eq!(number(listed(None)[all - 1].id), all);
    }

    #[test]
    fn clicking_changes_tab_filter_and_selection() {
        let mut u = ui_of([480.0, 270.0]);
        let l = layout(u.size);
        assert!(press(&mut u, center(l.tabs[2])));
        assert_eq!(u.tab, Tab::Noches);
        assert!(press(&mut u, center(l.tabs[0])));
        let r = registry_layout(l.body);
        u.scroll = 3;
        assert!(press(&mut u, center(r.chips[3])));
        assert_eq!((u.filter, u.scroll), (Some(Category::Estructura), 0));
        let cell = cell_rect(&r, 1, 0).unwrap();
        assert!(press(&mut u, center(cell)));
        assert_eq!(u.selected, Some(listed(Some(Category::Estructura))[1].id));
        // Otro clic en la misma la suelta.
        assert!(press(&mut u, center(cell)));
        assert_eq!(u.selected, None);
        assert!(press(&mut u, center(l.close)));
        assert!(u.close);
    }

    #[test]
    fn wheel_and_keys() {
        let mut u = ui_of([427.0, 240.0]);
        wheel(&mut u, -1);
        assert_eq!(u.scroll, 0);
        wheel(&mut u, 1);
        assert_eq!(u.scroll, 1);
        for _ in 0..500 {
            wheel(&mut u, 1);
        }
        let r = registry_layout(layout(u.size).body);
        assert_eq!(u.scroll, max_scroll(listed(None).len(), r.cols, r.rows));
        assert!(key_press(&mut u, "key.keyboard.right"));
        assert_eq!(u.tab, Tab::Progreso);
        assert!(key_press(&mut u, "key.keyboard.4"));
        assert_eq!(u.tab, Tab::Guia);
        assert!(key_press(&mut u, "key.keyboard.right"));
        assert_eq!(u.tab, Tab::Registro);
        assert!(!key_press(&mut u, "key.keyboard.q"));
        assert!(key_press(&mut u, "key.keyboard.e"));
        assert!(u.close);
    }

    #[test]
    fn goals_follow_the_state() {
        let mut s = PlayerState::default();
        let fresh = goals(&s);
        assert!(fresh.iter().all(|g| !g.done()));
        let ids: Vec<Id> = Category::ALL.iter().map(|c| listed(Some(*c))[0].id).collect();
        s.record_night(Entry { night: 1, day: 1, lucidity: 1, ending: Ending::Amanecer, detected: ids, goal: 4, map: vec![] });
        let after = goals(&s);
        // Primera noche, primera anomalía, una de cada categoría y noche perfecta.
        assert!(after[..4].iter().all(Goal::done), "{after:?}");
        assert!(!after.last().unwrap().done());
    }

    #[test]
    fn nights_are_listed_from_the_last_one() {
        let entry = |n| Entry { night: n, day: 1, lucidity: 0, ending: Ending::Amanecer, detected: vec![], goal: 5, map: vec![] };
        let journal = vec![entry(1), entry(2), entry(3)];
        assert_eq!(night_at(&journal, 0).map(|e| e.night), Some(3));
        assert_eq!(night_at(&journal, 2).map(|e| e.night), Some(1));
        assert!(night_at(&journal, 3).is_none());
        assert_eq!(plan_size(&["###".to_owned(), "#H#".to_owned(), "###".to_owned()]), 3);
    }

    #[test]
    fn every_creature_has_a_portrait() {
        for sp in anomaly::catalog() {
            let portrait = creature(sp.spec, [0.0, 0.0, 100.0, 60.0]);
            assert_eq!(portrait.is_some(), sp.category == Category::Criatura, "{}", sp.name);
            if let Some((_, size)) = portrait {
                assert!(size > 4.0 && size < 120.0, "{}: {size}", sp.name);
            }
        }
    }
}
