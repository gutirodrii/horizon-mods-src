//! La pantalla del mapa: colocación, dibujo y zonas que se pueden pulsar. No decide nada: lo que pasa
//! al pulsar está en `client.rs`.
use crate::atlas::Dim;
use crate::colors;
use crate::i18n::Lang;
use crate::paint::Mode;
use crate::structures;
use crate::view::{self, View};
use crate::waypoints::{self, Book, Waypoint, COLORS, ICONS};
use mod_api::client::widgets::{TextField, WidgetId, Widgets};
use mod_api::{ClientHost, DrawContext, ItemKey, Text};

pub const PANEL: u32 = 0xF0_1E_19_13;
pub const PLATE: u32 = 0xD8_1A_15_0F;
pub const BORDER: u32 = 0xFF_7A_5A_30;
pub const INK: u32 = 0xFF_F4_EA_D0;
pub const MUTED: u32 = 0xFF_B4_A4_86;
pub const GOLD: u32 = 0xFF_F0_C8_5A;
pub const BAD: u32 = 0xFF_FF_70_60;
const DARK: u32 = 0xFF_10_0C_08;

/// Lado de los botones.
const BTN: f32 = 20.0;
const GAP: f32 = 4.0;
pub const ROW_H: f32 = 24.0;
/// Lo que crece la fila elegida para enseñar sus botones.
pub const ROW_TOOLS: f32 = 22.0;

pub type Rect = [f32; 4];

pub fn inside(r: Rect, p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[1] >= r[1] && p[0] < r[0] + r[2] && p[1] < r[1] + r[3]
}

fn overlap(a: Rect, b: Rect) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Map,
    /// Tapa lo de debajo sin hacer nada.
    Nothing,
    Marker(u32),
    Dimension,
    PickDimension(usize),
    Mode,
    Grid,
    Structures,
    Hud,
    ZoomIn,
    ZoomOut,
    Center,
    Panel,
    Close,
    Search,
    AddHere,
    AddPoint,
    Row(u32),
    Target(u32),
    Edit(u32),
    Visible(u32),
    OnHud(u32),
    Delete(u32),
    DeleteYes(u32),
    DeleteNo,
    Color(u8),
    Icon(u8),
    EditDimension(i32),
    EditHere,
    EditVisible,
    EditHud,
    Save,
    Cancel,
}

pub type Hits = Vec<(Rect, Hit)>;

/// Lo de más arriba en ese punto.
pub fn hit_at(hits: &[(Rect, Hit)], p: [f32; 2]) -> Option<Hit> {
    hits.iter().rev().find(|(r, _)| inside(*r, p)).map(|h| h.1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// La parte del mapa que no tapa el panel.
    pub map: Rect,
    pub panel: Option<Rect>,
    pub search: Rect,
    pub add: Rect,
    pub list: Rect,
}

pub fn layout(size: [f32; 2], panel: bool) -> Layout {
    let [w, h] = size;
    if !panel {
        return Layout { map: [0.0, 0.0, w, h], panel: None, search: [0.0; 4], add: [0.0; 4], list: [0.0; 4] };
    }
    let pw = (w * 0.32).clamp(132.0, 172.0).floor();
    let x = w - pw;
    let inner = pw - 12.0;
    Layout {
        map: [0.0, 0.0, x, h],
        panel: Some([x, 0.0, pw, h]),
        search: [x + 6.0, 18.0, inner, 14.0],
        add: [x + 6.0, 36.0, inner, 16.0],
        list: [x + 4.0, 57.0, pw - 8.0, h - 61.0],
    }
}

/// Alto de la lista con la fila elegida abierta.
fn list_height(rows: usize, open: bool) -> f32 {
    rows as f32 * ROW_H + if open { ROW_TOOLS } else { 0.0 }
}

pub fn clamp_scroll(scroll: f32, rows: usize, open: bool, view_h: f32) -> f32 {
    scroll.clamp(0.0, (list_height(rows, open) - view_h).max(0.0))
}

// ---------------------------------------------------------------------------------------------
// Editor.

pub struct Editor {
    /// Marcador que se edita; `None` si es nuevo.
    pub id: Option<u32>,
    pub fields: Widgets,
    ids: [WidgetId; 5],
    pub color: u32,
    pub icon: u8,
    pub dimension: String,
    pub visible: bool,
    pub hud: bool,
    pub error: Option<&'static str>,
}

pub const EDITOR: [f32; 2] = [220.0, 206.0];

pub fn editor_rect(size: [f32; 2]) -> Rect {
    [((size[0] - EDITOR[0]) / 2.0).floor(), ((size[1] - EDITOR[1]) / 2.0).floor().max(0.0), EDITOR[0], EDITOR[1]]
}

/// Marcador a partir de lo escrito; el error es la clave de su mensaje.
pub fn build(values: [&str; 5], base: Waypoint) -> Result<Waypoint, &'static str> {
    let name = values[0].trim();
    if name.is_empty() {
        return Err("error.name");
    }
    let number = |s: &str, max: i32| s.trim().parse::<i32>().ok().filter(|v| v.abs() <= max);
    let x = number(values[1], 30_000_000).ok_or("error.x")?;
    let y = number(values[2], 4096).ok_or("error.y")?;
    let z = number(values[3], 30_000_000).ok_or("error.z")?;
    Ok(Waypoint { name: name.to_owned(), pos: [x, y, z], description: values[4].trim().to_owned(), ..base })
}

impl Editor {
    pub fn new(w: &Waypoint, id: Option<u32>) -> Editor {
        let mut fields = Widgets::new();
        let values = [w.name.clone(), w.pos[0].to_string(), w.pos[1].to_string(), w.pos[2].to_string(), w.description.clone()];
        let ids = std::array::from_fn(|i| {
            let mut f = TextField::new([0.0; 4], [32, 9, 5, 9, 96][i]);
            f.set_value(&values[i]);
            fields.add_text_field(f)
        });
        Editor {
            id,
            fields,
            ids,
            color: w.color,
            icon: w.icon,
            dimension: w.dimension.clone(),
            visible: w.visible,
            hud: w.hud,
            error: None,
        }
    }

    /// Listo para escribir el nombre; en uno nuevo, lo escrito sustituye al que trae.
    pub fn focus_name(&mut self, host: &dyn ClientHost) {
        self.fields.set_focus(host, Some(self.ids[0]));
        if self.id.is_none() {
            self.fields.key_pressed(host, "key.keyboard.a", 2);
        }
    }

    pub fn set_position(&mut self, pos: [i32; 3]) {
        for i in 0..3 {
            if let Some(f) = self.fields.text_field_mut(self.ids[i + 1]) {
                f.set_value(&pos[i].to_string());
            }
        }
    }

    /// Uno de muerte que se edita pasa a ser del jugador: ya no se borra solo.
    pub fn build(&self, id: u32) -> Result<Waypoint, &'static str> {
        let v = self.ids.map(|i| self.fields.text_field(i).map_or("", |f| f.value()));
        let mut base = Waypoint::new(id, "", [0; 3], &self.dimension);
        base.color = self.color;
        base.icon = self.icon;
        base.visible = self.visible;
        base.hud = self.hud;
        build(v, base)
    }
}

// ---------------------------------------------------------------------------------------------
// Dibujo.

/// Lo que enseña la pantalla.
pub struct Model<'a> {
    pub host: &'a dyn ClientHost,
    pub lang: &'a Lang,
    pub size: [f32; 2],
    pub mouse: [f32; 2],
    pub view: &'a View,
    pub scale: f32,
    /// Teselas: textura, esquina y lado en bloques.
    pub tiles: Vec<(String, [f64; 2], f64)>,
    pub viewed: &'a str,
    pub dimensions: &'a [String],
    pub dim: Option<&'a Dim>,
    pub menu_open: bool,
    /// Posición y giro del jugador, si está en la dimensión que se ve.
    pub player: Option<([f64; 3], f32)>,
    pub player_dim: &'a str,
    pub me: Option<[f64; 3]>,
    pub book: &'a Book,
    pub rows: &'a [u32],
    pub scroll: f32,
    pub selected: Option<u32>,
    pub confirm: bool,
    pub mode: Mode,
    pub grid: bool,
    pub structures_on: bool,
    pub hud_on: bool,
    pub panel: bool,
    pub picked: Option<[i32; 3]>,
    /// Altura y bioma bajo el cursor o en el punto elegido.
    pub under: Option<(i32, String)>,
}

struct Painter<'a, 'b> {
    d: &'b mut dyn DrawContext,
    m: &'a Model<'a>,
    hits: Hits,
    tip: Option<Vec<String>>,
    /// Con el editor abierto, lo de debajo no reacciona al ratón.
    live: bool,
}

fn item(host: &dyn ClientHost, id: &str) -> Option<ItemKey> {
    host.item_key(&mod_api::Identifier::parse(id).ok()?)
}

/// Texto recortado con «…» para que quepa en `max`.
pub fn fit(d: &dyn DrawContext, text: &str, max: f32) -> String {
    if d.text_width(text) <= max {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    while out.pop().is_some() {
        let t = format!("{}…", out.trim_end());
        if d.text_width(&t) <= max {
            return t;
        }
    }
    String::new()
}

/// Parte un texto en líneas que quepan en `max`.
pub fn wrap(d: &dyn DrawContext, text: &str, max: f32) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in text.split_whitespace() {
        let last = out.last_mut().expect("siempre hay una");
        let joined = if last.is_empty() { word.to_owned() } else { format!("{last} {word}") };
        if last.is_empty() || d.text_width(&joined) <= max {
            *last = joined;
        } else {
            out.push(word.to_owned());
        }
    }
    out
}

pub fn frame(d: &mut dyn DrawContext, r: Rect, border: u32, fill: u32) {
    d.fill(r, border);
    d.fill([r[0] + 1.0, r[1] + 1.0, r[2] - 2.0, r[3] - 2.0], fill);
}

pub fn icon(d: &mut dyn DrawContext, ix: u8, r: Rect, tint: Option<u32>) {
    d.sprite(&waypoints::icon_sprite(ix), [0.0, 0.0, 32.0, 32.0], r, tint);
}

/// Chapa de un marcador, centrada en `at`.
pub fn marker(d: &mut dyn DrawContext, at: [f32; 2], w: &Waypoint, size: f32, ring: bool, alpha: u32) {
    let a = alpha << 24 | 0x00FF_FFFF;
    let r = [at[0] - size / 2.0, at[1] - size / 2.0, size, size];
    let grow = |n: f32| [r[0] - n, r[1] - n, r[2] + 2.0 * n, r[3] + 2.0 * n];
    d.fill(grow(if ring { 3.0 } else { 2.0 }), if ring { GOLD } else { DARK } & a);
    d.fill(grow(if ring { 2.0 } else { 1.0 }), (w.color | 0xFF00_0000) & a);
    d.fill(r, 0xFF_24_1C_14 & a);
    icon(d, w.icon, r, (alpha < 255).then_some(a));
}

/// Flecha girada `angle` grados (0 = arriba, positivo a la derecha).
pub fn arrow(d: &mut dyn DrawContext, at: [f32; 2], angle: f32, scale: f32, color: u32) {
    let (s, c) = angle.to_radians().sin_cos();
    let p = |f: f32, side: f32| [at[0] + (s * f + c * side) * scale, at[1] + (-c * f + s * side) * scale];
    for (g, col) in [(2.6, DARK), (1.3, 0xFF_FF_FF_FF), (0.0, color)] {
        // Dos mitades: un cuadrilátero cóncavo no se dibuja bien de una pieza.
        for side in [1.0f32, -1.0] {
            d.quad([p(7.0 + g * 1.6, 0.0), p(-5.0 - g, side * (5.0 + g)), p(-2.5 - g, 0.0), p(-2.5 - g, 0.0)], col);
        }
    }
}

impl Painter<'_, '_> {
    fn t(&self, key: &str) -> String {
        self.m.lang.get(self.m.host, key)
    }

    fn over(&self, r: Rect) -> bool {
        self.live && inside(r, self.m.mouse)
    }

    /// Botón con marco; devuelve si el ratón está encima.
    fn button(&mut self, r: Rect, hit: Hit, on: bool, tip: &str) -> bool {
        let over = self.over(r);
        let border = if over {
            INK
        } else if on {
            GOLD
        } else {
            BORDER
        };
        self.d.fill([r[0] + 1.0, r[1] + 1.0, r[2], r[3]], 0x60_00_00_00);
        frame(self.d, r, border, if on { 0xFF_5A_42_22 } else { 0xF0_2E_25_1A });
        self.d.fill([r[0] + 1.0, r[1] + 1.0, r[2] - 2.0, 1.0], 0x30_FF_FF_FF);
        self.hits.push((r, hit));
        if over && !tip.is_empty() {
            self.tip = Some(vec![tip.to_owned()]);
        }
        over
    }

    /// Botón con un objeto. `on` es si está activado; `None`, que no es de los que se activan.
    fn item_button(&mut self, r: Rect, hit: Hit, on: Option<bool>, item_id: &str, tip: &str) {
        self.button(r, hit, on == Some(true), tip);
        let s = (r[2] - 4.0).min(16.0);
        if let Some(k) = item(self.m.host, item_id) {
            self.d.item(k, [r[0] + (r[2] - s) / 2.0, r[1] + (r[3] - s) / 2.0], s);
        }
        if on == Some(false) {
            self.d.fill([r[0] + 1.0, r[1] + 1.0, r[2] - 2.0, r[3] - 2.0], 0x90_1E_19_13);
        }
    }

    fn text_button(&mut self, r: Rect, hit: Hit, label: &str, color: u32) {
        self.button(r, hit, false, "");
        let label = fit(self.d, label, r[2] - 4.0);
        let w = self.d.text_width(&label);
        self.d.text(&label, [(r[0] + (r[2] - w) / 2.0).round(), r[1] + ((r[3] - 8.0) / 2.0).round()], color, true);
    }

    fn plate(&mut self, r: Rect) {
        frame(self.d, r, 0xC0_7A_5A_30, PLATE);
        self.hits.push((r, Hit::Nothing));
    }

    // --- Mapa ---------------------------------------------------------------------------------

    fn map(&mut self, l: &Layout) {
        let (m, r) = (self.m, l.map);
        self.d.fill(r, colors::PARCHMENT);
        self.hits.push((r, Hit::Map));
        // Pergamino: cuadros apenas marcados que se mueven con el mapa.
        let step = view::grid_step(m.view.ppb(), 40.0) as f64;
        let lo = m.view.to_world(r, [r[0], r[1]]);
        let hi = m.view.to_world(r, [r[0] + r[2], r[1] + r[3]]);
        let (x0, z0) = ((lo[0] / step).floor() as i64, (lo[1] / step).floor() as i64);
        let (x1, z1) = ((hi[0] / step).ceil() as i64, (hi[1] / step).ceil() as i64);
        for z in z0..z1 {
            for x in x0..x1 {
                if (x + z).rem_euclid(2) == 0 {
                    let a = m.view.to_screen(r, [x as f64 * step, z as f64 * step]);
                    let s = (step * m.view.ppb()) as f32;
                    self.d.fill([a[0], a[1], s, s], 0x14_6A_4E_20);
                }
            }
        }
        // Cada borde se redondea a píxeles de pantalla: las teselas casan sin rendijas.
        let snap = |v: f32| (v * m.scale).round() / m.scale;
        for (tex, at, side) in &m.tiles {
            let a = m.view.to_screen(r, *at);
            let b = m.view.to_screen(r, [at[0] + side, at[1] + side]);
            let (x, y) = (snap(a[0]), snap(a[1]));
            self.d.sprite(tex, [0.0, 0.0, 128.0, 128.0], [x, y, snap(b[0]) - x, snap(b[1]) - y], None);
        }
        if m.grid {
            self.grid(r, lo, hi);
        }
        let mut labels: Vec<Rect> = Vec::new();
        let near = |a: [f32; 2], by: f32| a[0] > r[0] - by && a[1] > r[1] - by && a[0] < r[0] + r[2] + by && a[1] < r[1] + r[3] + by;
        if m.structures_on {
            let small = m.view.ppb() < 0.2;
            for s in m.dim.map_or(&[][..], |d| &d.structures) {
                let c = s.center();
                let at = m.view.to_screen(r, [f64::from(c[0]) + 0.5, f64::from(c[2]) + 0.5]);
                if !near(at, 10.0) {
                    continue;
                }
                let n = if small { 7.0 } else { 11.0 };
                let b = [at[0] - n / 2.0, at[1] - n / 2.0, n, n];
                frame(self.d, [b[0] - 1.0, b[1] - 1.0, n + 2.0, n + 2.0], 0xC0_4A_34_1C, 0xE0_D8_C4_96);
                icon(self.d, structures::icon(&s.id), b, Some(0xFF_9A_80_60));
                if self.over(b) {
                    self.tip = Some(vec![m.lang.structure(m.host, &s.id), format!("{} {}", c[0], c[2])]);
                }
            }
        }
        if let Some(p) = m.picked {
            let c = m.view.to_screen(r, [f64::from(p[0]) + 0.5, f64::from(p[2]) + 0.5]);
            for (w, col) in [(3.0, DARK), (1.0, 0xFF_FF_FF_FF)] {
                for (dx, dy) in [(-9.0, 0.0), (4.0, 0.0)] {
                    self.d.fill([c[0] + dx - (w - 1.0) / 2.0, c[1] + dy - w / 2.0, 5.0 + w - 1.0, w], col);
                }
                for (dx, dy) in [(0.0, -9.0), (0.0, 4.0)] {
                    self.d.fill([c[0] + dx - w / 2.0, c[1] + dy - (w - 1.0) / 2.0, w, 5.0 + w - 1.0], col);
                }
            }
        }
        // Los marcadores: el elegido, encima de los demás.
        let mut list: Vec<&Waypoint> = m.book.list.iter().filter(|w| w.dimension == m.viewed && (w.visible || m.selected == Some(w.id))).collect();
        list.sort_by_key(|w| (m.selected == Some(w.id), m.book.target == Some(w.id)));
        let mut zones: Vec<(u32, Rect)> = Vec::new();
        for w in &list {
            let at = m.view.to_screen(r, [f64::from(w.pos[0]) + 0.5, f64::from(w.pos[2]) + 0.5]);
            if !near(at, 12.0) {
                continue;
            }
            let zone = [at[0] - 7.0, at[1] - 7.0, 14.0, 14.0];
            let (chosen, over) = (m.selected == Some(w.id), self.over(zone));
            marker(self.d, at, w, if over || chosen { 12.0 } else { 10.0 }, chosen || m.book.target == Some(w.id), 255);
            self.hits.push((zone, Hit::Marker(w.id)));
            zones.push((w.id, zone));
            if over {
                let mut lines = vec![w.name.clone(), format!("{} {} {}", w.pos[0], w.pos[1], w.pos[2])];
                if let Some((p, _)) = m.player {
                    lines[1] = format!("{}  ·  {}", lines[1], waypoints::format_distance(waypoints::distance(p, w.pos)));
                }
                if !w.description.is_empty() {
                    lines.extend(wrap(self.d, &w.description, 150.0));
                }
                self.tip = Some(lines);
            }
        }
        for w in list.iter().rev() {
            let at = m.view.to_screen(r, [f64::from(w.pos[0]) + 0.5, f64::from(w.pos[2]) + 0.5]);
            if !near(at, 12.0) {
                continue;
            }
            let name = fit(self.d, &w.name, 90.0);
            let tw = self.d.text_width(&name);
            // Debajo o, si ahí pisa otro nombre u otro marcador, encima; si tampoco cabe, se calla.
            let free = |b: &Rect| !labels.iter().any(|o| overlap(*o, *b)) && !zones.iter().any(|(id, z)| *id != w.id && overlap(*z, *b));
            let x = (at[0] - tw / 2.0 - 2.0).round();
            let Some(b) = [at[1] + 9.0, at[1] - 19.0].map(|y| [x, y.round(), tw + 4.0, 10.0]).into_iter().find(free) else { continue };
            labels.push(b);
            self.d.fill(b, 0xA0_14_10_0C);
            self.d.text(&name, [b[0] + 2.0, b[1] + 1.0], INK, false);
        }
        if let Some((p, yaw)) = m.player {
            let at = m.view.to_screen(r, [p[0], p[2]]);
            if near(at, 10.0) {
                arrow(self.d, at, yaw + 180.0, 0.9, 0xFF_E0_3A_30);
            }
        }
    }

    fn grid(&mut self, r: Rect, lo: [f64; 2], hi: [f64; 2]) {
        let step = view::grid_step(self.m.view.ppb(), 56.0);
        let lines = |a: f64, b: f64| ((a / step as f64).ceil() as i64..=(b / step as f64).floor() as i64).map(move |i| i * step);
        for x in lines(lo[0], hi[0]) {
            let sx = self.m.view.to_screen(r, [x as f64, 0.0])[0].round();
            self.d.fill([sx, r[1], 1.0, r[3]], if x == 0 { 0x90_20_14_08 } else { 0x50_20_14_08 });
            let label = x.to_string();
            let tw = self.d.text_width(&label);
            // Ni bajo el selector de dimensión ni bajo los botones de la derecha.
            if sx > r[0] + 118.0 && sx + tw + 4.0 < r[0] + r[2] - 52.0 {
                self.d.text(&label, [sx + 2.0, r[1] + 2.0], INK, true);
            }
        }
        for z in lines(lo[1], hi[1]) {
            let sy = self.m.view.to_screen(r, [0.0, z as f64])[1].round();
            self.d.fill([r[0], sy, r[2], 1.0], if z == 0 { 0x90_20_14_08 } else { 0x50_20_14_08 });
            let label = z.to_string();
            let tw = self.d.text_width(&label);
            if sy > r[1] + 30.0 && sy < r[1] + r[3] - 84.0 {
                self.d.text(&label, [r[0] + r[2] - tw - 3.0, sy + 2.0], INK, true);
            }
        }
    }

    // --- Controles ----------------------------------------------------------------------------

    fn controls(&mut self, l: &Layout) {
        let (m, r) = (self.m, l.map);
        // Selector de dimensión.
        let dim = [r[0] + GAP, r[1] + GAP, 108.0, BTN];
        let tip = if m.menu_open { String::new() } else { self.t("tip.dimension") };
        self.button(dim, Hit::Dimension, m.menu_open, &tip);
        self.dimension_label(dim, m.viewed);
        let x = dim[0] + dim[2] - 11.0;
        for i in 0..3 {
            let i = i as f32;
            self.d.fill([x + i, dim[1] + 8.0 + i, 7.0 - 2.0 * i, 1.0], INK);
        }
        // Capas, en columna.
        let mode = if m.mode == Mode::Terrain { ("minecraft:grass_block", "tip.mode.terrain") } else { ("minecraft:cherry_sapling", "tip.mode.biomes") };
        let state = |on: bool| if on { "on" } else { "off" };
        let layers = [
            (Hit::Mode, None, mode.0, self.t(mode.1)),
            (Hit::Grid, Some(m.grid), "minecraft:iron_bars", format!("{}: {}", self.t("tip.grid"), self.t(state(m.grid)))),
            (Hit::Structures, Some(m.structures_on), "minecraft:bell", format!("{}: {}", self.t("tip.structures"), self.t(state(m.structures_on)))),
            (Hit::Hud, Some(m.hud_on), "minecraft:compass", format!("{}: {}", self.t("tip.hud"), self.t(state(m.hud_on)))),
        ];
        for (i, (hit, on, id, tip)) in layers.into_iter().enumerate() {
            self.item_button([r[0] + GAP, r[1] + GAP + (i + 1) as f32 * (BTN + 3.0), BTN, BTN], hit, on, id, &tip);
        }
        // Arriba a la derecha: panel y cerrar.
        let right = r[0] + r[2] - GAP - BTN;
        let tip = self.t("tip.close");
        let b = [right, r[1] + GAP, BTN, BTN];
        self.button(b, Hit::Close, false, &tip);
        for i in 0..8 {
            let i = i as f32;
            self.d.fill([b[0] + 6.0 + i, b[1] + 6.0 + i, 1.5, 1.5], INK);
            self.d.fill([b[0] + 13.0 - i, b[1] + 6.0 + i, 1.5, 1.5], INK);
        }
        let tip = self.t("tip.panel");
        let b = [right - BTN - 3.0, r[1] + GAP, BTN, BTN];
        self.button(b, Hit::Panel, m.panel, &tip);
        for i in 0..3 {
            let y = b[1] + 5.5 + i as f32 * 4.0;
            self.d.fill([b[0] + 5.0, y, 2.0, 2.0], GOLD);
            self.d.fill([b[0] + 9.0, y, 6.0, 2.0], INK);
        }
        // Abajo a la derecha: centrar y zoom.
        let bottom = r[1] + r[3] - GAP - BTN;
        for (i, (hit, key)) in [(Hit::ZoomOut, "tip.zoom_out"), (Hit::ZoomIn, "tip.zoom_in"), (Hit::Center, "tip.center")].into_iter().enumerate() {
            let b = [right, bottom - i as f32 * (BTN + 3.0), BTN, BTN];
            let tip = self.t(key);
            self.button(b, hit, false, &tip);
            let c = [b[0] + BTN / 2.0, b[1] + BTN / 2.0];
            if hit == Hit::Center {
                arrow(self.d, [c[0], c[1] + 1.0], 0.0, 0.75, 0xFF_E0_3A_30);
            } else {
                self.d.fill([c[0] - 4.0, c[1] - 1.0, 8.0, 2.0], INK);
                if hit == Hit::ZoomIn {
                    self.d.fill([c[0] - 1.0, c[1] - 4.0, 2.0, 8.0], INK);
                }
            }
        }
        self.footer(r);
        if m.menu_open {
            self.dimension_menu(dim);
        }
    }

    fn dimension_label(&mut self, r: Rect, id: &str) {
        let block = match id {
            "minecraft:overworld" => "minecraft:grass_block",
            "minecraft:the_nether" => "minecraft:netherrack",
            "minecraft:the_end" => "minecraft:end_stone",
            _ => "minecraft:ender_eye",
        };
        if let Some(k) = item(self.m.host, block) {
            self.d.item(k, [r[0] + 3.0, r[1] + 2.0], 16.0);
        }
        let name = self.m.lang.dimension(self.m.host, id);
        let name = fit(self.d, &name, r[2] - 36.0);
        self.d.text(&name, [r[0] + 22.0, r[1] + 6.0], INK, true);
    }

    fn dimension_menu(&mut self, under: Rect) {
        let n = self.m.dimensions.len();
        let y = under[1] + under[3] + 1.0;
        self.plate([under[0], y, under[2], n as f32 * BTN + 2.0]);
        for (i, id) in self.m.dimensions.iter().enumerate() {
            let r = [under[0] + 1.0, y + 1.0 + i as f32 * BTN, under[2] - 2.0, BTN];
            if self.over(r) {
                self.d.fill(r, 0x40_FF_E0_A0);
                self.tip = None;
            }
            self.dimension_label(r, id);
            if id == self.m.player_dim {
                arrow(self.d, [r[0] + r[2] - 8.0, r[1] + 10.0], 0.0, 0.55, 0xFF_E0_3A_30);
            }
            self.hits.push((r, Hit::PickDimension(i)));
        }
    }

    /// Escala, coordenadas y lo que hay bajo el cursor.
    fn footer(&mut self, r: Rect) {
        let m = self.m;
        let c = m.view.to_world(r, m.mouse);
        let first = format!("X {}  Z {}", c[0].floor() as i64, c[1].floor() as i64);
        let second = match &m.under {
            Some((y, biome)) => format!("{} · {biome}", m.lang.with(m.host, "height", &y.to_string())),
            None => self.t("unexplored"),
        };
        let room = r[2] - 2.0 * GAP - BTN - 10.0;
        let second = fit(self.d, &second, room);
        let w = self.d.text_width(&first).max(self.d.text_width(&second)) + 8.0;
        let y = r[1] + r[3] - GAP - 24.0;
        self.plate([r[0] + GAP, y, w, 24.0]);
        self.d.text(&first, [r[0] + GAP + 4.0, y + 3.0], INK, true);
        self.d.text(&second, [r[0] + GAP + 4.0, y + 13.0], MUTED, true);
        let (blocks, px) = view::scale_bar(m.view.ppb(), 70.0);
        let (x, y) = (r[0] + GAP + 2.0, y - 6.0);
        self.d.fill([x - 1.0, y - 5.0, px + 2.0, 7.0], 0x90_14_10_0C);
        for (at, w, h) in [(x, px, 1.0), (x, 1.0, -4.0), (x + px - 1.0, 1.0, -4.0)] {
            self.d.fill([at, y + f32::min(h, 0.0), w, h.abs() + if h < 0.0 { 1.0 } else { 0.0 }], INK);
        }
        let label = m.lang.with(m.host, "blocks", &blocks.to_string());
        self.d.text(&label, [x + px + 5.0, y - 6.0], INK, true);
    }

    /// Tarjeta del punto elegido.
    fn picked(&mut self, l: &Layout) {
        let (m, r) = (self.m, l.map);
        let Some(p) = m.picked else { return };
        let at = m.view.to_screen(r, [f64::from(p[0]) + 0.5, f64::from(p[2]) + 0.5]);
        if !inside(r, at) {
            return;
        }
        let coords = format!("{} {} {}", p[0], p[1], p[2]);
        let label = self.t("add_point");
        let bw = self.d.text_width(&label) + 12.0;
        let w = self.d.text_width(&coords) + bw + 14.0;
        let x = (at[0] - w / 2.0).clamp(r[0] + 2.0, (r[0] + r[2] - w - 2.0).max(r[0] + 2.0)).round();
        let y = if at[1] > r[1] + 60.0 { at[1] - 34.0 } else { at[1] + 14.0 }.round();
        self.plate([x, y, w, 20.0]);
        self.d.text(&coords, [x + 5.0, y + 6.0], INK, true);
        self.text_button([x + w - bw - 3.0, y + 3.0, bw, 14.0], Hit::AddPoint, &label, GOLD);
    }

    // --- Panel --------------------------------------------------------------------------------

    fn panel(&mut self, l: &Layout, search: &mut Widgets) {
        let Some(p) = l.panel else { return };
        let m = self.m;
        self.d.fill(p, PANEL);
        self.d.fill([p[0], p[1], 1.0, p[3]], BORDER);
        self.hits.push((p, Hit::Nothing));
        let title = self.t("title");
        self.d.text(&title, [p[0] + 7.0, 6.0], GOLD, true);
        let count = m.rows.len().to_string();
        let cw = self.d.text_width(&count);
        self.d.text(&count, [p[0] + p[2] - cw - 7.0, 6.0], MUTED, true);
        let _ = search.draw(self.d, m.host, if self.live { m.mouse } else { [-1.0; 2] });
        self.hits.push((l.search, Hit::Search));
        let label = format!("+ {}", self.t("add_here"));
        self.text_button(l.add, Hit::AddHere, &label, GOLD);

        if m.rows.is_empty() {
            let searching = m.book.list.iter().any(|w| w.dimension == m.viewed);
            let keys: &[&str] = if searching { &["empty.search"] } else { &["empty", "empty.hint"] };
            let mut y = l.list[1] + 6.0;
            for k in keys {
                for line in wrap(self.d, &self.t(k), l.list[2] - 8.0) {
                    self.d.text(&line, [l.list[0] + 4.0, y], MUTED, true);
                    y += 10.0;
                }
                y += 5.0;
            }
            return;
        }
        if self.d.push_clip(l.list).is_err() {
            return;
        }
        let mut y = l.list[1] - m.scroll;
        for id in m.rows {
            let Some(w) = m.book.get(*id) else { continue };
            let open = m.selected == Some(*id);
            let h = ROW_H + if open { ROW_TOOLS } else { 0.0 };
            if y + h > l.list[1] && y < l.list[1] + l.list[3] {
                self.row([l.list[0], y, l.list[2], h - 2.0], l.list, w, open);
            }
            y += h;
        }
        let _ = self.d.pop_clip();
        let total = list_height(m.rows.len(), m.selected.is_some_and(|s| m.rows.contains(&s)));
        if total > l.list[3] {
            let bar = (l.list[3] * l.list[3] / total).max(10.0);
            let at = l.list[1] + (l.list[3] - bar) * m.scroll / (total - l.list[3]);
            self.d.fill([p[0] + p[2] - 3.0, at, 2.0, bar], BORDER);
        }
    }

    fn row(&mut self, r: Rect, clip: Rect, w: &Waypoint, open: bool) {
        let m = self.m;
        // Lo que asoma fuera de la lista ni se ve ni se pulsa.
        let visible = |b: Rect| {
            let top = b[1].max(clip[1]);
            [b[0], top, b[2], ((b[1] + b[3]).min(clip[1] + clip[3]) - top).max(0.0)]
        };
        let head = visible([r[0], r[1], r[2], ROW_H - 2.0]);
        let over = self.over(head);
        self.d.fill(r, if open { 0xFF_3E_30_1E } else if over { 0xFF_30_27_1B } else { 0xFF_27_20_17 });
        self.d.fill([r[0], r[1], 2.0, r[3]], w.color | 0xFF00_0000);
        self.hits.push((head, Hit::Row(w.id)));
        let target = m.book.target == Some(w.id);
        marker(self.d, [r[0] + 13.0, r[1] + 11.0], w, 12.0, target, if w.visible { 255 } else { 110 });
        let room = r[2] - 29.0;
        let name = fit(self.d, &w.name, room);
        self.d.text(&name, [r[0] + 25.0, r[1] + 2.0], if w.visible { INK } else { MUTED }, true);
        let info = match m.me.filter(|_| w.dimension == m.player_dim) {
            Some(p) => {
                let dir = self.t(&format!("dir.{}", waypoints::compass_point(waypoints::bearing(p, w.pos))));
                format!("{} {dir}", waypoints::format_distance(waypoints::distance(p, w.pos)))
            }
            None => m.lang.dimension(m.host, &w.dimension),
        };
        let info = fit(self.d, &info, room);
        self.d.text(&info, [r[0] + 25.0, r[1] + 12.0], MUTED, true);
        if !open {
            return;
        }
        let y = r[1] + ROW_H - 3.0;
        if m.confirm {
            let ask = self.t("delete.ask");
            self.d.text(&ask, [r[0] + 6.0, y + 5.0], BAD, true);
            let (yes, no) = (self.t("yes"), self.t("no"));
            for (i, (hit, label, col)) in [(Hit::DeleteNo, no, INK), (Hit::DeleteYes(w.id), yes, BAD)].into_iter().enumerate() {
                let b = [r[0] + r[2] - 32.0 * (i + 1) as f32, y, 29.0, 18.0];
                if visible(b)[3] >= 9.0 {
                    self.text_button(b, hit, &label, col);
                }
            }
            return;
        }
        let tools = [
            (Hit::Target(w.id), Some(target), "minecraft:target", if target { "tip.untarget" } else { "tip.target" }),
            (Hit::Visible(w.id), Some(w.visible), "minecraft:ender_eye", if w.visible { "tip.hide" } else { "tip.show" }),
            (Hit::OnHud(w.id), Some(w.hud), "minecraft:compass", if w.hud { "tip.hud_on" } else { "tip.hud_off" }),
            (Hit::Edit(w.id), None, "minecraft:writable_book", "tip.edit"),
            (Hit::Delete(w.id), None, "minecraft:barrier", "tip.delete"),
        ];
        let step = ((r[2] - 8.0) / 5.0).min(26.0).floor();
        for (i, (hit, on, id, tip)) in tools.into_iter().enumerate() {
            let b = [r[0] + 5.0 + i as f32 * step, y, 22.0f32.min(step - 1.0), 18.0];
            if visible(b)[3] >= 9.0 {
                let tip = self.t(tip);
                self.item_button(b, hit, on, id, &tip);
            }
        }
    }

    // --- Editor -------------------------------------------------------------------------------

    fn editor(&mut self, e: &mut Editor) {
        let m = self.m;
        self.d.fill([0.0, 0.0, m.size[0], m.size[1]], 0x90_0A_07_04);
        self.hits.clear();
        self.tip = None;
        self.live = true;
        let r = editor_rect(m.size);
        frame(self.d, r, BORDER, 0xFF_1E_19_13);
        let title = self.t(if e.id.is_some() { "edit.edit" } else { "edit.new" });
        self.d.text(&title, [r[0] + 8.0, r[1] + 6.0], GOLD, true);
        let (left, x, right) = (r[0] + 8.0, r[0] + 66.0, r[0] + r[2] - 8.0);
        let w = right - x;
        let mut y = r[1] + 19.0;
        for (key, dy) in [("edit.name", 0.0), ("edit.coords", 18.0), ("edit.dimension", 36.0), ("edit.description", 54.0)] {
            let label = fit(self.d, &self.t(key), 56.0);
            self.d.text(&label, [left, y + dy + 4.0], MUTED, true);
        }
        let here = self.t("edit.here");
        let hw = (self.d.text_width(&here) + 8.0).min(36.0);
        let cw = ((w - hw - 6.0) / 3.0).floor();
        let rects = [
            [x, y, w, 15.0],
            [x, y + 18.0, cw + 4.0, 15.0],
            [x + cw + 6.0, y + 18.0, cw - 8.0, 15.0],
            [x + 2.0 * cw, y + 18.0, cw + 4.0, 15.0],
            [x, y + 54.0, w, 15.0],
        ];
        for (id, rect) in e.ids.iter().zip(rects) {
            if let Some(f) = e.fields.text_field_mut(*id) {
                f.rect = rect;
            }
        }
        let _ = e.fields.draw(self.d, m.host, m.mouse);
        self.text_button([right - hw, y + 18.0, hw, 15.0], Hit::EditHere, &here, INK);
        self.text_button([x, y + 36.0, 14.0, 15.0], Hit::EditDimension(-1), "<", INK);
        self.text_button([right - 14.0, y + 36.0, 14.0, 15.0], Hit::EditDimension(1), ">", INK);
        let name = fit(self.d, &m.lang.dimension(m.host, &e.dimension), w - 34.0);
        let nw = self.d.text_width(&name);
        self.d.text(&name, [(x + (w - nw) / 2.0).round(), y + 40.0], INK, true);
        y += 74.0;
        // 16 colores en una fila.
        let step = (r[2] - 16.0) / 16.0;
        for (i, c) in COLORS.iter().enumerate() {
            let b = [left + i as f32 * step, y, step, 13.0];
            let border = if e.color == *c { 0xFF_FF_FF_FF } else if self.over(b) { GOLD } else { DARK };
            frame(self.d, [b[0] + 0.5, b[1], step - 1.0, 12.0], border, *c);
            self.hits.push((b, Hit::Color(i as u8)));
        }
        y += 17.0;
        // 16 iconos en dos filas.
        let step = (r[2] - 16.0) / 8.0;
        for (i, name) in ICONS.iter().enumerate() {
            let b = [left + (i % 8) as f32 * step, y + (i / 8) as f32 * 21.0, step, 21.0];
            let c = [b[0] + step / 2.0 - 9.0, b[1] + 1.0, 18.0, 18.0];
            let over = self.over(b);
            let chosen = usize::from(e.icon) == i;
            frame(self.d, c, if chosen { e.color | 0xFF00_0000 } else if over { GOLD } else { 0xFF_3A_2E_20 }, 0xFF_24_1C_14);
            icon(self.d, i as u8, [c[0] + 2.0, c[1] + 2.0, 14.0, 14.0], None);
            self.hits.push((b, Hit::Icon(i as u8)));
            if over {
                self.tip = Some(vec![self.t(&format!("icon.{name}"))]);
            }
        }
        y += 45.0;
        for (i, (hit, on, key)) in [(Hit::EditVisible, e.visible, "edit.visible"), (Hit::EditHud, e.hud, "edit.hud")].into_iter().enumerate() {
            let b = [left + i as f32 * 100.0, y, 98.0, 12.0];
            let over = self.over(b);
            frame(self.d, [b[0], y + 1.0, 10.0, 10.0], if over { INK } else { BORDER }, 0xFF_14_10_0C);
            if on {
                self.d.fill([b[0] + 2.0, y + 3.0, 6.0, 6.0], GOLD);
            }
            let label = fit(self.d, &self.t(key), 84.0);
            self.d.text(&label, [b[0] + 14.0, y + 2.0], INK, true);
            self.hits.push((b, hit));
        }
        y += 15.0;
        if let Some(err) = e.error {
            let msg = self.t(err);
            self.d.text(&msg, [left, y + 1.0], BAD, true);
        }
        let (save, cancel) = (self.t("edit.save"), self.t("edit.cancel"));
        let y = r[1] + r[3] - 24.0;
        let bw = (r[2] - 20.0) / 2.0;
        self.text_button([left, y, bw, 18.0], Hit::Cancel, &cancel, INK);
        self.text_button([left + bw + 4.0, y, bw, 18.0], Hit::Save, &save, GOLD);
    }
}

/// Dibuja todo y devuelve lo que se puede pulsar.
pub fn render(d: &mut dyn DrawContext, m: &Model<'_>, search: &mut Widgets, editor: Option<&mut Editor>) -> Hits {
    let l = layout(m.size, m.panel);
    let mut p = Painter { d, m, hits: Vec::new(), tip: None, live: editor.is_none() };
    let clipped = p.d.push_clip(l.map).is_ok();
    p.map(&l);
    if clipped {
        let _ = p.d.pop_clip();
    }
    let map_tip = p.tip.take();
    p.picked(&l);
    p.controls(&l);
    p.panel(&l, search);
    // Un marcador tapado por un control no se señala.
    if p.live && matches!(hit_at(&p.hits, m.mouse), Some(Hit::Map | Hit::Marker(_))) {
        p.tip = map_tip;
    }
    if let Some(e) = editor {
        p.editor(e);
    }
    if let Some(lines) = p.tip.take() {
        let lines: Vec<Text> = lines.into_iter().map(Text::literal).collect();
        let _ = p.d.gui_tooltip(&lines, m.mouse);
    }
    p.hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_in_the_smallest_window() {
        for size in [[320.0, 240.0], [427.0, 240.0], [480.0, 270.0], [960.0, 540.0]] {
            let l = layout(size, true);
            let p = l.panel.unwrap();
            assert_eq!(l.map[2] + p[2], size[0], "el panel no tapa el mapa");
            assert!(l.map[2] / size[0] >= 0.55, "el mapa ocupa la mayor parte");
            for r in [l.search, l.add, l.list] {
                assert!(r[0] >= p[0] && r[0] + r[2] <= p[0] + p[2] && r[1] + r[3] <= size[1]);
            }
            // Selector a la izquierda y dos botones a la derecha.
            assert!(GAP + 108.0 < l.map[2] - GAP - 2.0 * BTN - 3.0);
            // Columna de capas sobre la escala; zoom y centrar bajo los de arriba.
            assert!(GAP + 5.0 * (BTN + 3.0) < size[1] - 40.0);
            let e = editor_rect(size);
            assert!(e[1] >= 0.0 && e[1] + e[3] <= size[1] && e[0] >= 0.0);
        }
        assert_eq!(layout([480.0, 270.0], false).map, [0.0, 0.0, 480.0, 270.0]);
    }

    #[test]
    fn the_topmost_zone_wins() {
        let hits = vec![([0.0, 0.0, 100.0, 100.0], Hit::Map), ([10.0, 10.0, 10.0, 10.0], Hit::Marker(3))];
        assert_eq!(hit_at(&hits, [15.0, 15.0]), Some(Hit::Marker(3)));
        assert_eq!(hit_at(&hits, [50.0, 50.0]), Some(Hit::Map));
        assert_eq!(hit_at(&hits, [150.0, 50.0]), None);
    }

    #[test]
    fn the_editor_checks_what_is_written() {
        let base = || Waypoint::new(7, "", [0; 3], "minecraft:overworld");
        let w = build(["  Mina ", "10", "-40", " -5", " con hierro "], base()).unwrap();
        assert_eq!((w.id, w.name.as_str(), w.pos, w.description.as_str()), (7, "Mina", [10, -40, -5], "con hierro"));
        assert_eq!(build([" ", "1", "1", "1", ""], base()), Err("error.name"));
        assert_eq!(build(["a", "1x", "1", "1", ""], base()), Err("error.x"));
        assert_eq!(build(["a", "1", "", "1", ""], base()), Err("error.y"));
        assert_eq!(build(["a", "1", "1", "99999999999", ""], base()), Err("error.z"));
    }

    #[test]
    fn the_list_scrolls_only_as_far_as_needed() {
        assert_eq!(clamp_scroll(50.0, 3, false, 200.0), 0.0);
        assert_eq!(clamp_scroll(999.0, 10, false, 200.0), 40.0);
        assert_eq!(clamp_scroll(999.0, 10, true, 200.0), 62.0);
        assert_eq!(clamp_scroll(-5.0, 10, false, 200.0), 0.0);
    }
}
