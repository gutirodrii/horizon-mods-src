//! Interfaz del ascensor: la misma ventana para el motor y para el panel interior.
//! Lista vertical de plantas (la más alta arriba), con número, nombre e indicador de planta actual.
use crate::{View, ViewFloor};
use mod_api::DrawContext;

pub const INK: u32 = 0xFF_E8_EE_F5;
pub const MUTED: u32 = 0xFF_8A_95_A3;
pub const GOOD: u32 = 0xFF_62_F0_84;
pub const BAD: u32 = 0xFF_F0_52_48;
pub const AMBER: u32 = 0xFF_FF_B8_30;
const PANEL: u32 = 0xF2_1B_1F_26;
const EDGE: u32 = 0xFF_C4_6E_44;
const ROW: u32 = 0xFF_2A_30_3A;
const ROW_HOVER: u32 = 0xFF_3A_42_50;
const ROW_HERE: u32 = 0xFF_1F_3A_2A;

/// Filas por columna antes de pasar a una segunda columna.
pub const ROWS_PER_COLUMN: usize = 8;
const ROW_H: f32 = 18.0;
const ROW_GAP: f32 = 3.0;
const HEADER: f32 = 44.0;
const FOOTER: f32 = 16.0;
const MARGIN: f32 = 10.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Ventana: x, y, ancho, alto.
    pub panel: [f32; 4],
    pub close: [f32; 4],
    /// Zona del nombre del ascensor (clic derecho para renombrar).
    pub title: [f32; 4],
    /// Un rectángulo por planta, en el orden de `View::floors` (de abajo arriba).
    pub rows: Vec<[f32; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    None,
    Close,
    Title,
    Floor(usize),
}

/// Qué se está renombrando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Lift,
    /// Índice de la planta en `View::floors`.
    Floor(usize),
}

/// Texto en edición (nombres de ascensor y plantas).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub target: Target,
    pub text: String,
}

impl Edit {
    pub fn new(target: Target, initial: &str) -> Self {
        Edit { target, text: initial.chars().take(crate::model::MAX_NAME).collect() }
    }

    /// Añade un carácter si vale para un nombre y cabe.
    pub fn push(&mut self, c: char) -> bool {
        if c.is_control() || c == '|' || c == '=' || self.text.chars().count() >= crate::model::MAX_NAME {
            return false;
        }
        self.text.push(c);
        true
    }

    pub fn backspace(&mut self) {
        self.text.pop();
    }

    /// El texto listo para enviar; `None` si no queda nada.
    pub fn finish(&self) -> Option<String> {
        crate::model::clean_name(&self.text)
    }
}

pub fn layout(size: [f32; 2], floors: usize) -> Layout {
    let columns = if floors > ROWS_PER_COLUMN { 2 } else { 1 };
    let per_col = floors.div_ceil(columns).max(1);
    let col_w = if columns == 2 { 112.0 } else { 196.0 };
    let w = MARGIN * 2.0 + col_w * columns as f32 + if columns == 2 { 4.0 } else { 0.0 };
    let h = HEADER + per_col as f32 * (ROW_H + ROW_GAP) + FOOTER;
    let x = ((size[0] - w) / 2.0).floor();
    let y = ((size[1] - h) / 2.0).floor().max(0.0);
    let mut rows = vec![[0.0; 4]; floors];
    // Orden visual: la planta más alta arriba, por columnas.
    for k in 0..floors {
        let floor_index = floors - 1 - k;
        let (col, row) = (k / per_col, k % per_col);
        rows[floor_index] = [
            x + MARGIN + col as f32 * (col_w + 4.0),
            y + HEADER + row as f32 * (ROW_H + ROW_GAP),
            col_w,
            ROW_H,
        ];
    }
    Layout { panel: [x, y, w, h], close: [x + w - 16.0, y + 4.0, 12.0, 12.0], title: [x + MARGIN, y + 4.0, w - 2.0 * MARGIN - 20.0, 13.0], rows }
}

fn contains(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

pub fn hit(l: &Layout, mouse: [f32; 2]) -> Hit {
    if contains(l.close, mouse) {
        return Hit::Close;
    }
    if contains(l.title, mouse) {
        return Hit::Title;
    }
    match l.rows.iter().position(|r| contains(*r, mouse)) {
        Some(i) => Hit::Floor(i),
        None => Hit::None,
    }
}

pub fn status_text(code: &str) -> (&'static str, u32) {
    match code {
        "up" => ("↑ Subiendo", AMBER),
        "down" => ("↓ Bajando", AMBER),
        "blocked" => ("⚠ Bloqueado", BAD),
        _ => ("● Detenido", GOOD),
    }
}

/// Recorta un texto con puntos suspensivos para que quepa en `max` píxeles.
pub fn fit(d: &dyn DrawContext, text: &str, max: f32) -> String {
    if d.text_width(text) <= max {
        return text.to_owned();
    }
    let mut out: String = text.to_owned();
    while !out.is_empty() && d.text_width(&format!("{out}…")) > max {
        out.pop();
    }
    format!("{out}…")
}

pub struct Model<'a> {
    pub view: &'a View,
    /// Mensaje y tiempo restante (0..1).
    pub message: Option<(&'a str, bool, f32)>,
    /// Nombre en edición y reloj (para el cursor parpadeante).
    pub editing: Option<(&'a Edit, f32)>,
}

pub fn render(d: &mut dyn DrawContext, size: [f32; 2], mouse: [f32; 2], m: &Model<'_>) {
    let v = m.view;
    let l = layout(size, v.floors.len());
    let [px, py, pw, ph] = l.panel;
    d.fill([0.0, 0.0, size[0], size[1]], 0x70_05_06_0A);
    d.fill([px - 1.0, py - 1.0, pw + 2.0, ph + 2.0], EDGE);
    d.fill([px, py, pw, ph], PANEL);
    match m.editing {
        Some((edit, clock)) if edit.target == Target::Lift => draw_field(d, l.title, edit, clock),
        _ => {
            d.text(&fit(d, &v.name, pw - 40.0), [px + MARGIN, py + 7.0], INK, true);
        }
    }
    let hover_close = contains(l.close, mouse);
    d.text("✕", [l.close[0] + 3.0, l.close[1] + 2.0], if hover_close { BAD } else { MUTED }, true);

    let (status, color) = status_text(&v.status);
    let current = v.floors.iter().find(|f| f.y.0 == v.current_y.0).map(|f| f.name.as_str()).unwrap_or("entre plantas");
    d.text(&fit(d, &format!("Planta: {current}"), pw - 2.0 * MARGIN), [px + MARGIN, py + 19.0], MUTED, false);
    d.text(status, [px + MARGIN, py + 30.0], color, false);
    let count = format!("{} plantas", v.floors.len());
    let cw = d.text_width(&count);
    d.text(&count, [px + pw - MARGIN - cw, py + 30.0], MUTED, false);

    if v.floors.is_empty() {
        d.text("Sin plantas: vincula paneles de llamada", [px + MARGIN, py + HEADER + 4.0], MUTED, false);
        d.text("con el vinculador de ascensores", [px + MARGIN, py + HEADER + 16.0], MUTED, false);
    }
    for (i, (f, r)) in v.floors.iter().zip(l.rows.iter()).enumerate() {
        match m.editing {
            Some((edit, clock)) if edit.target == Target::Floor(i) => {
                d.fill([r[0], r[1], 2.0, r[3]], AMBER);
                draw_field(d, *r, edit, clock);
            }
            _ => draw_row(d, i, f, *r, contains(*r, mouse), v.status == "blocked"),
        }
    }
    let hint = if m.editing.is_some() { "Intro: guardar · Esc: cancelar" } else { "Clic derecho: renombrar" };
    d.text(hint, [px + MARGIN, py + ph - 12.0], MUTED, false);
    if let Some((text, ok, left)) = m.message {
        let a = ((left * 4.0).min(1.0) * 255.0) as u32;
        let w = d.text_width(text);
        let at = [(px + (pw - w) / 2.0).floor(), py + ph + 4.0];
        d.fill([at[0] - 4.0, at[1] - 3.0, w + 8.0, 14.0], (a * 3 / 4) << 24 | 0x00_0B_0D_14);
        let c = if ok { GOOD } else { BAD };
        d.text(text, at, a.max(5) << 24 | (c & 0x00FF_FFFF), true);
    }
}

/// Campo de texto con cursor parpadeante sobre `r`.
fn draw_field(d: &mut dyn DrawContext, r: [f32; 4], edit: &Edit, clock: f32) {
    d.fill([r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], AMBER);
    d.fill(r, 0xFF_0E_11_16);
    let caret = if ((clock / 10.0) as u32).is_multiple_of(2) { "_" } else { " " };
    let shown = fit(d, &format!("{}{caret}", edit.text), r[2] - 12.0);
    d.text(&shown, [r[0] + 6.0, r[1] + (r[3] - 8.0) / 2.0], INK, false);
}

fn draw_row(d: &mut dyn DrawContext, index: usize, f: &ViewFloor, r: [f32; 4], hover: bool, blocked: bool) {
    let bg = if f.here {
        ROW_HERE
    } else if hover && !blocked {
        ROW_HOVER
    } else {
        ROW
    };
    d.fill(r, bg);
    // Franja de estado a la izquierda.
    let stripe = if f.here {
        GOOD
    } else if f.target {
        AMBER
    } else {
        0xFF_41_48_52
    };
    d.fill([r[0], r[1], 2.0, r[3]], stripe);
    let num = format!("{}", index + 1);
    d.text(&num, [r[0] + 6.0, r[1] + 5.0], AMBER, false);
    let max = r[2] - 40.0;
    let name = fit(d, &f.name, max);
    d.text(&name, [r[0] + 22.0, r[1] + 5.0], if blocked { MUTED } else { INK }, true);
    let mark = if f.here {
        Some(("●", GOOD))
    } else if f.target {
        Some(("→", AMBER))
    } else {
        None
    };
    if let Some((m, c)) = mark {
        let w = d.text_width(m);
        d.text(m, [r[0] + r[2] - w - 5.0, r[1] + 5.0], c, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highest_floor_is_on_top() {
        let l = layout([427.0, 240.0], 4);
        // La planta 3 (la más alta) está por encima de la 0.
        assert!(l.rows[3][1] < l.rows[0][1]);
        assert_eq!(l.rows.len(), 4);
    }

    #[test]
    fn rows_fit_in_the_window_for_every_count() {
        for n in 0..=16 {
            let l = layout([427.0, 240.0], n);
            let [px, py, pw, ph] = l.panel;
            for r in &l.rows {
                assert!(r[0] >= px && r[0] + r[2] <= px + pw, "n={n}");
                assert!(r[1] >= py && r[1] + r[3] <= py + ph, "n={n}");
            }
        }
    }

    #[test]
    fn sixteen_floors_use_two_columns_and_fit_a_small_screen() {
        let l = layout([320.0, 240.0], 16);
        assert!(l.panel[3] <= 240.0 && l.panel[2] <= 320.0, "{:?}", l.panel);
        let cols: std::collections::BTreeSet<i32> = l.rows.iter().map(|r| r[0] as i32).collect();
        assert_eq!(cols.len(), 2);
    }

    #[test]
    fn rows_do_not_overlap() {
        let l = layout([427.0, 240.0], 16);
        for (i, a) in l.rows.iter().enumerate() {
            for b in l.rows.iter().skip(i + 1) {
                let overlap = a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
                assert!(!overlap);
            }
        }
    }

    #[test]
    fn hit_finds_rows_and_close() {
        let l = layout([427.0, 240.0], 3);
        let r = l.rows[1];
        assert_eq!(hit(&l, [r[0] + 3.0, r[1] + 3.0]), Hit::Floor(1));
        assert_eq!(hit(&l, [l.close[0] + 2.0, l.close[1] + 2.0]), Hit::Close);
        assert_eq!(hit(&l, [0.0, 0.0]), Hit::None);
    }

    #[test]
    fn edit_accepts_only_name_characters() {
        let mut e = Edit::new(Target::Lift, "");
        assert!(e.push('A') && e.push('ñ') && e.push(' '));
        assert!(!e.push('|') && !e.push('=') && !e.push('\n'));
        assert_eq!(e.text, "Añ ");
        e.backspace();
        e.backspace();
        e.backspace();
        e.backspace();
        assert_eq!(e.text, "");
        assert_eq!(e.finish(), None);
    }

    #[test]
    fn edit_respects_the_length_limit() {
        let mut e = Edit::new(Target::Floor(0), &"x".repeat(100));
        assert_eq!(e.text.chars().count(), crate::model::MAX_NAME);
        assert!(!e.push('y'));
        e.backspace();
        assert!(e.push('y'));
    }

    #[test]
    fn edit_finish_trims_and_keeps_text() {
        let mut e = Edit::new(Target::Floor(2), "  Garaje ");
        assert_eq!(e.finish().as_deref(), Some("Garaje"));
        e.push('2');
        assert_eq!(e.finish().as_deref(), Some("Garaje 2"));
    }

    #[test]
    fn title_is_clickable_and_does_not_overlap_close() {
        let l = layout([427.0, 240.0], 3);
        assert_eq!(hit(&l, [l.title[0] + 4.0, l.title[1] + 4.0]), Hit::Title);
        assert!(l.title[0] + l.title[2] <= l.close[0]);
    }

    #[test]
    fn statuses_have_text() {
        assert_eq!(status_text("up").0, "↑ Subiendo");
        assert_eq!(status_text("down").0, "↓ Bajando");
        assert_eq!(status_text("blocked").0, "⚠ Bloqueado");
        assert_eq!(status_text("idle").0, "● Detenido");
    }
}
