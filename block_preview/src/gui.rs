//! La pantalla del mod: una sola tecla la abre y desde ella se controla todo (previsualización,
//! contorno, opacidad y orientación). Aquí vive la disposición, el reparto de clics y el dibujo;
//! lo que toca el estado del juego está en `client`. La disposición y los clics son puros y tienen tests.
use mod_api::{DrawContext, Text};

pub type Rect = [f32; 4];

const PANEL_W: f32 = 264.0;
const PAD: f32 = 10.0;
const HEADER_H: f32 = 24.0;
const BTN_H: f32 = 20.0;
const CHIP_H: f32 = 18.0;
const GAP: f32 = 4.0;
const LINE_H: f32 = 10.0;
/// Hasta cuántas opciones caben como botones sueltos; con más se usa «‹ valor ›».
const MAX_CHIPS: usize = 6;
const STEPPER_W: f32 = 20.0;

pub const MIN_PCT: f64 = 10.0;
pub const MAX_PCT: f64 = 90.0;
const STEP_PCT: f64 = 5.0;

// Paleta: pizarra oscura con acentos verdes.
const INK: u32 = 0xFF_E8_EE_F5;
const MUTED: u32 = 0xFF_8C_9A_AE;
const AMBER: u32 = 0xFF_FF_C0_40;
const ACCENT: u32 = 0xFF_5F_D3_8D;
const BAD: u32 = 0xFF_FF_6B_6B;

pub fn contains(r: Rect, p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

// ------------------------------------------------------------------------------------ disposición

/// Cómo se reparten las opciones de una propiedad.
#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    /// Un botón por opción.
    Chips(Vec<Rect>),
    /// Demasiadas opciones: atrás, valor actual y adelante.
    Stepper { prev: Rect, mid: Rect, next: Rect },
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowLayout {
    pub label: [f32; 2],
    pub kind: RowKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub panel: Rect,
    pub close: Rect,
    pub enabled: Rect,
    pub outline: Rect,
    pub opacity_label: [f32; 2],
    pub slider: Rect,
    pub section: [f32; 2],
    pub auto: Rect,
    pub manual: Rect,
    pub info: [f32; 2],
    pub rows: Vec<RowLayout>,
}

/// La disposición para una pantalla de `size` píxeles; `options[i]` son las opciones de la fila `i`.
pub fn layout(size: [f32; 2], options: &[usize]) -> Layout {
    let (_, height) = build(0.0, 0.0, options);
    let x = ((size[0] - PANEL_W) / 2.0).floor();
    let y = ((size[1] - height) / 2.0).floor().max(0.0);
    build(x, y, options).0
}

fn build(px: f32, py: f32, options: &[usize]) -> (Layout, f32) {
    let inner = PANEL_W - 2.0 * PAD;
    let x = px + PAD;
    let mut y = py + HEADER_H;
    let enabled = [x, y, inner, BTN_H];
    y += BTN_H + GAP;
    let outline = [x, y, inner, BTN_H];
    y += BTN_H + GAP + 2.0;
    let opacity_label = [x, y];
    y += LINE_H + 3.0;
    let slider = [x, y, inner, 12.0];
    y += 12.0 + GAP + 6.0;
    let section = [x, y];
    y += LINE_H + 3.0;
    let half = (inner - GAP) / 2.0;
    let auto = [x, y, half, BTN_H];
    let manual = [x + half + GAP, y, half, BTN_H];
    y += BTN_H + GAP + 2.0;
    let info = [x, y];
    y += 2.0 * LINE_H + GAP + 2.0;
    let mut rows = Vec::new();
    for &n in options {
        let label = [x, y];
        y += LINE_H + 2.0;
        let kind = if n > MAX_CHIPS || n == 0 {
            RowKind::Stepper {
                prev: [x, y, STEPPER_W, CHIP_H],
                mid: [
                    x + STEPPER_W + GAP,
                    y,
                    inner - 2.0 * (STEPPER_W + GAP),
                    CHIP_H,
                ],
                next: [x + inner - STEPPER_W, y, STEPPER_W, CHIP_H],
            }
        } else {
            let w = (inner - GAP * (n as f32 - 1.0)) / n as f32;
            RowKind::Chips(
                (0..n)
                    .map(|i| [x + i as f32 * (w + GAP), y, w, CHIP_H])
                    .collect(),
            )
        };
        y += CHIP_H + GAP + 2.0;
        rows.push(RowLayout { label, kind });
    }
    let height = y - py + PAD - GAP;
    let layout = Layout {
        panel: [px, py, PANEL_W, height],
        close: [px + PANEL_W - 20.0, py + 5.0, 14.0, 14.0],
        enabled,
        outline,
        opacity_label,
        slider,
        section,
        auto,
        manual,
        info,
        rows,
    };
    (layout, height)
}

// --------------------------------------------------------------------------------------- los clics

/// Lo que hay bajo el ratón.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    None,
    Close,
    Enabled,
    Outline,
    Auto,
    Manual,
    /// La barra de opacidad, con el porcentaje que marca ese punto.
    Slider(f64),
    Choose {
        row: usize,
        option: usize,
    },
    Step {
        row: usize,
        delta: i32,
    },
}

pub fn hit(l: &Layout, p: [f32; 2]) -> Hit {
    if !contains(l.panel, p) {
        return Hit::None;
    }
    if contains(l.close, p) {
        return Hit::Close;
    }
    if contains(l.enabled, p) {
        return Hit::Enabled;
    }
    if contains(l.outline, p) {
        return Hit::Outline;
    }
    if contains(l.auto, p) {
        return Hit::Auto;
    }
    if contains(l.manual, p) {
        return Hit::Manual;
    }
    let grab = [
        l.slider[0],
        l.slider[1] - 3.0,
        l.slider[2],
        l.slider[3] + 6.0,
    ];
    if contains(grab, p) {
        return Hit::Slider(slider_pct(l, p[0]));
    }
    for (row, r) in l.rows.iter().enumerate() {
        match &r.kind {
            RowKind::Chips(cells) => {
                if let Some(option) = cells.iter().position(|c| contains(*c, p)) {
                    return Hit::Choose { row, option };
                }
            }
            RowKind::Stepper { prev, next, .. } => {
                if contains(*prev, p) {
                    return Hit::Step { row, delta: -1 };
                }
                if contains(*next, p) {
                    return Hit::Step { row, delta: 1 };
                }
            }
        }
    }
    Hit::None
}

/// El porcentaje de opacidad que marca la posición `x` de la barra, redondeado al paso del ajuste.
pub fn slider_pct(l: &Layout, x: f32) -> f64 {
    let t = f64::from(((x - l.slider[0]) / l.slider[2]).clamp(0.0, 1.0));
    let raw = MIN_PCT + t * (MAX_PCT - MIN_PCT);
    ((raw / STEP_PCT).round() * STEP_PCT).clamp(MIN_PCT, MAX_PCT)
}

/// El índice que se alcanza dando `delta` pasos desde `current` en una lista de `len` opciones.
pub fn step_index(len: usize, current: Option<usize>, delta: i32) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let len = len as i64;
    let at = current.map_or(if delta >= 0 { -1 } else { 0 }, |c| c as i64);
    Some((at + i64::from(delta)).rem_euclid(len) as usize)
}

/// ¿Es `event_key` (como lo cuenta una pantalla: `key.keyboard.b` o `b`) la tecla guardada `saved`?
pub fn key_matches(event_key: &str, saved: &str) -> bool {
    fn norm(k: &str) -> String {
        k.trim()
            .trim_start_matches("key.keyboard.")
            .to_ascii_lowercase()
    }
    let (a, b) = (norm(event_key), norm(saved));
    !a.is_empty() && a == b
}

// -------------------------------------------------------------------------------------- el dibujo

/// Los textos de la pantalla, ya traducidos.
#[derive(Clone, Debug, Default)]
pub struct Texts {
    pub title: String,
    pub enabled: String,
    pub outline: String,
    pub opacity: String,
    pub orientation: String,
    pub auto: String,
    pub manual: String,
    pub yes: String,
    pub no: String,
    pub none_title: String,
    pub none_hint: String,
    pub fixed: String,
    pub approx: String,
    pub close: String,
}

/// Cada texto con su clave de idioma y su versión de reserva.
pub const TEXT_KEYS: [(&str, &str); 14] = [
    ("block_preview.gui.title", "Block Preview"),
    ("block_preview.gui.enabled", "Preview"),
    ("block_preview.gui.outline", "Outline"),
    ("block_preview.gui.opacity", "Opacity"),
    ("block_preview.gui.orientation", "Orientation"),
    ("block_preview.gui.auto", "Automatic"),
    ("block_preview.gui.manual", "Manual"),
    ("block_preview.gui.yes", "On"),
    ("block_preview.gui.no", "Off"),
    ("block_preview.gui.none_title", "No block in sight"),
    (
        "block_preview.gui.none_hint",
        "Aim at a block while holding one.",
    ),
    ("block_preview.gui.fixed", "This block cannot be rotated."),
    ("block_preview.gui.approx", "≈ Approximate placement."),
    ("block_preview.gui.close", "Close"),
];

impl Texts {
    /// Carga los textos con `get(clave, reserva)`.
    pub fn load(mut get: impl FnMut(&str, &str) -> String) -> Self {
        let mut t = TEXT_KEYS.iter().map(|(k, f)| get(k, f));
        let mut next = || t.next().unwrap_or_default();
        Self {
            title: next(),
            enabled: next(),
            outline: next(),
            opacity: next(),
            orientation: next(),
            auto: next(),
            manual: next(),
            yes: next(),
            no: next(),
            none_title: next(),
            none_hint: next(),
            fixed: next(),
            approx: next(),
            close: next(),
        }
    }
}

/// Una propiedad girable del bloque apuntado.
#[derive(Clone, Debug, Default)]
pub struct RowView {
    pub label: String,
    pub options: Vec<String>,
    pub selected: Option<usize>,
}

/// El bloque que se previsualiza.
#[derive(Clone, Debug, Default)]
pub struct BlockView {
    pub name: String,
    pub approx: bool,
}

/// Todo lo que la pantalla necesita para dibujarse.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub enabled: bool,
    pub outline: bool,
    pub manual: bool,
    pub opacity: f64,
    pub block: Option<BlockView>,
    pub rows: Vec<RowView>,
    pub texts: Texts,
}

impl View {
    pub fn option_counts(&self) -> Vec<usize> {
        self.rows.iter().map(|r| r.options.len()).collect()
    }
}

fn frame(d: &mut dyn DrawContext, r: Rect, color: u32) {
    d.fill([r[0], r[1], r[2], 1.0], color);
    d.fill([r[0], r[1] + r[3] - 1.0, r[2], 1.0], color);
    d.fill([r[0], r[1], 1.0, r[3]], color);
    d.fill([r[0] + r[2] - 1.0, r[1], 1.0, r[3]], color);
}

/// Recorta `text` para que quepa en `width`, con «…» si hace falta.
fn fit(d: &dyn DrawContext, text: &str, width: f32) -> String {
    if d.text_width(text) <= width {
        return text.to_owned();
    }
    let mut out: String = text.to_owned();
    while !out.is_empty() {
        out.pop();
        let candidate = format!("{}…", out.trim_end());
        if d.text_width(&candidate) <= width {
            return candidate;
        }
    }
    String::new()
}

fn button(d: &mut dyn DrawContext, r: Rect, label: &str, mouse: [f32; 2], selected: bool) {
    let label = fit(d, label, r[2] - 6.0);
    let _ = d.widget_button(
        r,
        &Text::literal(label),
        true,
        selected || contains(r, mouse),
    );
    if selected {
        frame(d, r, ACCENT);
    }
}

fn centered(d: &mut dyn DrawContext, text: &str, r: Rect, color: u32) {
    let text = fit(d, text, r[2] - 4.0);
    let w = d.text_width(&text);
    d.text(
        &text,
        [
            (r[0] + (r[2] - w) / 2.0).floor(),
            (r[1] + (r[3] - 8.0) / 2.0).floor(),
        ],
        color,
        true,
    );
}

pub fn render(d: &mut dyn DrawContext, size: [f32; 2], mouse: [f32; 2], v: &View) {
    let l = layout(size, &v.option_counts());
    let t = &v.texts;
    let [px, py, pw, ph] = l.panel;
    d.fill([0.0, 0.0, size[0], size[1]], 0x70_00_00_00);
    d.fill([px - 1.0, py - 1.0, pw + 2.0, ph + 2.0], 0xFF_3A_3F_4B);
    d.fill_gradient(l.panel, 0xF2_1B_1F_2B, 0xF2_10_12_1A);

    d.text(&t.title, [px + PAD, py + 8.0], INK, true);
    let close_color = if contains(l.close, mouse) { BAD } else { MUTED };
    d.text("✕", [l.close[0] + 3.0, l.close[1] + 3.0], close_color, true);

    let on_off = |on: bool| if on { &t.yes } else { &t.no };
    button(
        d,
        l.enabled,
        &format!("{}: {}", t.enabled, on_off(v.enabled)),
        mouse,
        v.enabled,
    );
    button(
        d,
        l.outline,
        &format!("{}: {}", t.outline, on_off(v.outline)),
        mouse,
        v.outline,
    );

    // Opacidad: barra con el porcentaje.
    d.text(
        &format!("{}: {:.0} %", t.opacity, v.opacity),
        l.opacity_label,
        INK,
        true,
    );
    let s = l.slider;
    d.fill([s[0], s[1] + 4.0, s[2], 4.0], 0xFF_0B_0D_14);
    let frac = (((v.opacity - MIN_PCT) / (MAX_PCT - MIN_PCT)).clamp(0.0, 1.0)) as f32;
    d.fill([s[0], s[1] + 4.0, s[2] * frac, 4.0], ACCENT);
    let knob = [(s[0] + (s[2] - 4.0) * frac).floor(), s[1], 4.0, s[3]];
    d.fill(
        knob,
        if contains(s, mouse) {
            0xFF_FF_FF_FF
        } else {
            INK
        },
    );

    // Orientación.
    d.text(&t.orientation, l.section, MUTED, true);
    button(d, l.auto, &t.auto, mouse, !v.manual);
    button(d, l.manual, &t.manual, mouse, v.manual);
    match &v.block {
        Some(b) => {
            d.text(&fit(d, &b.name, PANEL_W - 2.0 * PAD), l.info, INK, true);
            let note = if b.approx {
                Some(&t.approx)
            } else if v.rows.is_empty() {
                Some(&t.fixed)
            } else {
                None
            };
            if let Some(note) = note {
                let color = if b.approx { AMBER } else { MUTED };
                d.text(note, [l.info[0], l.info[1] + LINE_H], color, true);
            }
        }
        None => {
            d.text(&t.none_title, l.info, MUTED, true);
            d.text(&t.none_hint, [l.info[0], l.info[1] + LINE_H], MUTED, true);
        }
    }
    for (row, r) in v.rows.iter().zip(&l.rows) {
        d.text(&row.label, r.label, MUTED, true);
        match &r.kind {
            RowKind::Chips(cells) => {
                for (i, (cell, label)) in cells.iter().zip(&row.options).enumerate() {
                    button(d, *cell, label, mouse, row.selected == Some(i));
                }
            }
            RowKind::Stepper { prev, mid, next } => {
                button(d, *prev, "‹", mouse, false);
                button(d, *next, "›", mouse, false);
                let label = row
                    .selected
                    .and_then(|i| row.options.get(i))
                    .map_or("", String::as_str);
                d.fill(*mid, 0xFF_0B_0D_14);
                centered(d, label, *mid, INK);
            }
        }
    }
    if contains(l.close, mouse) {
        let _ = d.gui_tooltip(&[Text::literal(t.close.clone())], mouse);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [640.0, 360.0];

    fn center(r: Rect) -> [f32; 2] {
        [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
    }

    #[test]
    fn panel_is_centred_and_inside_the_screen() {
        for rows in [vec![], vec![4], vec![4, 2], vec![16, 2, 3]] {
            let l = layout(SIZE, &rows);
            let [x, y, w, h] = l.panel;
            assert!(x >= 0.0 && y >= 0.0, "{rows:?}");
            assert!(x + w <= SIZE[0] && y + h <= SIZE[1], "{rows:?}");
            assert!((x + w / 2.0 - SIZE[0] / 2.0).abs() <= 1.0);
        }
    }

    #[test]
    fn every_control_is_inside_the_panel() {
        let l = layout(SIZE, &[6, 2, 9]);
        let mut rects = vec![l.close, l.enabled, l.outline, l.slider, l.auto, l.manual];
        for r in &l.rows {
            match &r.kind {
                RowKind::Chips(c) => rects.extend(c.iter().copied()),
                RowKind::Stepper { prev, mid, next } => rects.extend([*prev, *mid, *next]),
            }
        }
        let [px, py, pw, ph] = l.panel;
        for r in rects {
            assert!(r[0] >= px && r[1] >= py, "{r:?}");
            assert!(
                r[0] + r[2] <= px + pw + 0.01 && r[1] + r[3] <= py + ph,
                "{r:?}"
            );
        }
    }

    #[test]
    fn controls_do_not_overlap() {
        let l = layout(SIZE, &[6, 2, 9]);
        let mut rects = vec![l.enabled, l.outline, l.slider, l.auto, l.manual];
        for r in &l.rows {
            match &r.kind {
                RowKind::Chips(c) => rects.extend(c.iter().copied()),
                RowKind::Stepper { prev, mid, next } => rects.extend([*prev, *mid, *next]),
            }
        }
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                let apart = a[0] + a[2] <= b[0] + 0.01
                    || b[0] + b[2] <= a[0] + 0.01
                    || a[1] + a[3] <= b[1] + 0.01
                    || b[1] + b[3] <= a[1] + 0.01;
                assert!(apart, "{a:?} se solapa con {b:?}");
            }
        }
    }

    #[test]
    fn clicks_reach_the_right_control() {
        let l = layout(SIZE, &[4, 9]);
        assert_eq!(hit(&l, center(l.close)), Hit::Close);
        assert_eq!(hit(&l, center(l.enabled)), Hit::Enabled);
        assert_eq!(hit(&l, center(l.outline)), Hit::Outline);
        assert_eq!(hit(&l, center(l.auto)), Hit::Auto);
        assert_eq!(hit(&l, center(l.manual)), Hit::Manual);
        assert!(matches!(hit(&l, center(l.slider)), Hit::Slider(_)));
        let RowKind::Chips(cells) = &l.rows[0].kind else {
            panic!("fila de botones");
        };
        assert_eq!(hit(&l, center(cells[2])), Hit::Choose { row: 0, option: 2 });
        let RowKind::Stepper { prev, next, mid } = &l.rows[1].kind else {
            panic!("fila con flechas");
        };
        assert_eq!(hit(&l, center(*prev)), Hit::Step { row: 1, delta: -1 });
        assert_eq!(hit(&l, center(*next)), Hit::Step { row: 1, delta: 1 });
        assert_eq!(hit(&l, center(*mid)), Hit::None);
    }

    #[test]
    fn clicks_outside_the_panel_hit_nothing() {
        let l = layout(SIZE, &[4]);
        assert_eq!(hit(&l, [1.0, 1.0]), Hit::None);
        assert_eq!(hit(&l, [SIZE[0] - 1.0, SIZE[1] - 1.0]), Hit::None);
    }

    #[test]
    fn slider_snaps_and_clamps() {
        let l = layout(SIZE, &[]);
        let [x, _, w, _] = l.slider;
        assert_eq!(slider_pct(&l, x - 50.0), MIN_PCT);
        assert_eq!(slider_pct(&l, x + w + 50.0), MAX_PCT);
        assert_eq!(slider_pct(&l, x + w / 2.0), 50.0);
        for i in 0..=100 {
            let pct = slider_pct(&l, x + w * i as f32 / 100.0);
            assert!((MIN_PCT..=MAX_PCT).contains(&pct));
            assert_eq!(pct % STEP_PCT, 0.0, "{pct}");
        }
    }

    #[test]
    fn dragging_past_the_ends_keeps_the_slider_hit_area() {
        let l = layout(SIZE, &[]);
        let y = l.slider[1] + l.slider[3] / 2.0;
        assert_eq!(hit(&l, [l.slider[0] + 0.5, y]), Hit::Slider(MIN_PCT));
        assert_eq!(
            hit(&l, [l.slider[0] + l.slider[2] - 0.5, y]),
            Hit::Slider(MAX_PCT)
        );
    }

    #[test]
    fn stepping_wraps_around() {
        assert_eq!(step_index(0, None, 1), None);
        assert_eq!(step_index(4, Some(3), 1), Some(0));
        assert_eq!(step_index(4, Some(0), -1), Some(3));
        assert_eq!(step_index(4, None, 1), Some(0));
        assert_eq!(step_index(4, None, -1), Some(3));
        assert_eq!(step_index(1, Some(0), 1), Some(0));
    }

    #[test]
    fn key_names_match_in_any_spelling() {
        assert!(key_matches("key.keyboard.b", "key.keyboard.b"));
        assert!(key_matches("B", "key.keyboard.b"));
        assert!(key_matches("b", "B"));
        assert!(!key_matches("n", "key.keyboard.b"));
        assert!(!key_matches("", ""));
    }

    #[test]
    fn texts_load_in_order_from_their_keys() {
        let mut asked = Vec::new();
        let t = Texts::load(|k, f| {
            asked.push(k.to_owned());
            format!("<{f}>")
        });
        assert_eq!(asked.len(), TEXT_KEYS.len());
        assert_eq!(t.title, "<Block Preview>");
        assert_eq!(t.close, "<Close>");
        assert_eq!(t.enabled, "<Preview>");
        assert_eq!(t.approx, "<≈ Approximate placement.>");
    }
}
