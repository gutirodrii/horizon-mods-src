//! El panel compacto de la varita: modo, material, dimensiones, opción de reemplazar, contadores
//! y los botones de confirmar o cancelar. La disposición y el reparto de clics son puros (con
//! tests); `client` lo alimenta y reacciona a lo que se pulsa.
use mod_api::{DrawContext, Text};

pub type Rect = [f32; 4];

const PANEL_W: f32 = 236.0;
const PAD: f32 = 10.0;
const HEADER_H: f32 = 22.0;
const BTN_H: f32 = 18.0;
const GAP: f32 = 4.0;
const LINE_H: f32 = 10.0;
const STEP_W: f32 = 20.0;

const INK: u32 = 0xFF_E8_EE_F5;
const MUTED: u32 = 0xFF_8C_9A_AE;
const AMBER: u32 = 0xFF_FF_C0_40;
const ACCENT: u32 = 0xFF_5F_D3_8D;
const BAD: u32 = 0xFF_FF_6B_6B;

pub fn contains(r: Rect, p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub panel: Rect,
    pub close: Rect,
    pub mode_label: [f32; 2],
    pub modes: [Rect; 4],
    pub material_label: [f32; 2],
    pub mat_prev: Rect,
    pub mat_mid: Rect,
    pub mat_next: Rect,
    pub dims_label: [f32; 2],
    /// Por cada dimensión: etiqueta, «−», valor y «+».
    pub dims: Vec<DimRow>,
    pub replace: Rect,
    pub counters: [f32; 2],
    pub confirm: Rect,
    pub cancel: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DimRow {
    pub label: [f32; 2],
    pub minus: Rect,
    pub value: Rect,
    pub plus: Rect,
}

/// Líneas de contadores.
pub const COUNTER_LINES: usize = 4;

/// La disposición para una pantalla de `size` píxeles y `dims` filas de dimensiones.
pub fn layout(size: [f32; 2], dims: usize) -> Layout {
    let (_, height) = build(0.0, 0.0, dims);
    let x = ((size[0] - PANEL_W) / 2.0).floor();
    let y = ((size[1] - height) / 2.0).floor().max(0.0);
    build(x, y, dims).0
}

fn build(px: f32, py: f32, dims: usize) -> (Layout, f32) {
    let inner = PANEL_W - 2.0 * PAD;
    let x = px + PAD;
    let mut y = py + HEADER_H;

    let mode_label = [x, y];
    y += LINE_H + 2.0;
    let w = (inner - 3.0 * GAP) / 4.0;
    let modes = std::array::from_fn(|i| [x + i as f32 * (w + GAP), y, w, BTN_H]);
    y += BTN_H + GAP + 4.0;

    let material_label = [x, y];
    y += LINE_H + 2.0;
    let mat_prev = [x, y, STEP_W, BTN_H];
    let mat_mid = [x + STEP_W + GAP, y, inner - 2.0 * (STEP_W + GAP), BTN_H];
    let mat_next = [x + inner - STEP_W, y, STEP_W, BTN_H];
    y += BTN_H + GAP + 4.0;

    let dims_label = [x, y];
    y += LINE_H + 2.0;
    let mut rows = Vec::new();
    for _ in 0..dims {
        let label = [x, y + 5.0];
        let minus = [x + inner - 3.0 * STEP_W - 2.0 * GAP - 14.0, y, STEP_W, BTN_H];
        let value = [minus[0] + STEP_W + GAP, y, STEP_W + 14.0, BTN_H];
        let plus = [value[0] + value[2] + GAP, y, STEP_W, BTN_H];
        rows.push(DimRow {
            label,
            minus,
            value,
            plus,
        });
        y += BTN_H + GAP;
    }
    if dims == 0 {
        y += LINE_H;
    }
    y += 2.0;

    let replace = [x, y, inner, BTN_H];
    y += BTN_H + GAP + 4.0;

    let counters = [x, y];
    y += COUNTER_LINES as f32 * LINE_H + GAP + 2.0;

    let half = (inner - GAP) / 2.0;
    let confirm = [x, y, half, BTN_H + 2.0];
    let cancel = [x + half + GAP, y, half, BTN_H + 2.0];
    y += BTN_H + 2.0;

    let height = y - py + PAD;
    let layout = Layout {
        panel: [px, py, PANEL_W, height],
        close: [px + PANEL_W - 20.0, py + 5.0, 14.0, 14.0],
        mode_label,
        modes,
        material_label,
        mat_prev,
        mat_mid,
        mat_next,
        dims_label,
        dims: rows,
        replace,
        counters,
        confirm,
        cancel,
    };
    (layout, height)
}

/// Lo que hay bajo el ratón.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    None,
    Close,
    Mode(usize),
    Material(i32),
    Dim { axis: usize, delta: i32 },
    Replace,
    Confirm,
    Cancel,
}

pub fn hit(l: &Layout, p: [f32; 2]) -> Hit {
    if !contains(l.panel, p) {
        return Hit::None;
    }
    if contains(l.close, p) {
        return Hit::Close;
    }
    if let Some(i) = l.modes.iter().position(|r| contains(*r, p)) {
        return Hit::Mode(i);
    }
    if contains(l.mat_prev, p) {
        return Hit::Material(-1);
    }
    if contains(l.mat_next, p) || contains(l.mat_mid, p) {
        return Hit::Material(1);
    }
    for (axis, row) in l.dims.iter().enumerate() {
        if contains(row.minus, p) {
            return Hit::Dim { axis, delta: -1 };
        }
        if contains(row.plus, p) {
            return Hit::Dim { axis, delta: 1 };
        }
    }
    if contains(l.replace, p) {
        return Hit::Replace;
    }
    if contains(l.confirm, p) {
        return Hit::Confirm;
    }
    if contains(l.cancel, p) {
        return Hit::Cancel;
    }
    Hit::None
}

/// Los textos ya traducidos que el panel dibuja.
#[derive(Clone, Debug, Default)]
pub struct Texts {
    pub title: String,
    pub mode: String,
    pub modes: [String; 4],
    pub material: String,
    pub dims: String,
    pub no_selection: String,
    pub replace: String,
    pub yes: String,
    pub no: String,
    pub needed: String,
    pub available: String,
    pub missing: String,
    pub valid: String,
    pub confirm: String,
    pub cancel: String,
    pub no_material: String,
    pub creative: String,
    pub close: String,
    pub replace_off: String,
}

/// Contadores de bloques.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counters {
    pub needed: usize,
    /// `None` en creativo.
    pub available: Option<u32>,
    pub missing: u32,
    pub valid: usize,
    pub total: usize,
}

pub struct View {
    pub texts: Texts,
    pub mode: usize,
    /// Nombre y cantidad del material elegido, si hay.
    pub material: Option<String>,
    /// Etiqueta y valor de cada dimensión.
    pub dims: Vec<(String, u32)>,
    pub replace: bool,
    pub replace_allowed: bool,
    pub counters: Option<Counters>,
    pub can_confirm: bool,
    pub can_cancel: bool,
}

fn frame(d: &mut dyn DrawContext, r: Rect, color: u32) {
    d.fill([r[0], r[1], r[2], 1.0], color);
    d.fill([r[0], r[1] + r[3] - 1.0, r[2], 1.0], color);
    d.fill([r[0], r[1], 1.0, r[3]], color);
    d.fill([r[0] + r[2] - 1.0, r[1], 1.0, r[3]], color);
}

fn fit(d: &dyn DrawContext, text: &str, width: f32) -> String {
    if d.text_width(text) <= width {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    while !out.is_empty() {
        out.pop();
        let candidate = format!("{}…", out.trim_end());
        if d.text_width(&candidate) <= width {
            return candidate;
        }
    }
    String::new()
}

fn button(d: &mut dyn DrawContext, r: Rect, label: &str, mouse: [f32; 2], selected: bool, active: bool) {
    let label = fit(d, label, r[2] - 6.0);
    let _ = d.widget_button(r, &Text::literal(label), active, active && (selected || contains(r, mouse)));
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
    let l = layout(size, v.dims.len());
    let t = &v.texts;
    let [px, py, pw, ph] = l.panel;
    d.fill([0.0, 0.0, size[0], size[1]], 0x60_00_00_00);
    d.fill([px - 1.0, py - 1.0, pw + 2.0, ph + 2.0], 0xFF_3A_3F_4B);
    d.fill_gradient(l.panel, 0xF2_1B_1F_2B, 0xF2_10_12_1A);
    d.text(&t.title, [px + PAD, py + 8.0], INK, true);
    let close_color = if contains(l.close, mouse) { BAD } else { MUTED };
    d.text("✕", [l.close[0] + 3.0, l.close[1] + 3.0], close_color, true);

    d.text(&t.mode, l.mode_label, MUTED, true);
    for (i, rect) in l.modes.iter().enumerate() {
        button(d, *rect, &t.modes[i], mouse, v.mode == i, true);
    }

    d.text(&t.material, l.material_label, MUTED, true);
    button(d, l.mat_prev, "‹", mouse, false, true);
    button(d, l.mat_next, "›", mouse, false, true);
    d.fill(l.mat_mid, 0xFF_0B_0D_14);
    match &v.material {
        Some(m) => centered(d, m, l.mat_mid, INK),
        None => centered(d, &t.no_material, l.mat_mid, BAD),
    }

    d.text(&t.dims, l.dims_label, MUTED, true);
    if v.dims.is_empty() {
        d.text(&t.no_selection, [l.dims_label[0], l.dims_label[1] + LINE_H + 2.0], MUTED, true);
    }
    for ((label, value), row) in v.dims.iter().zip(&l.dims) {
        d.text(label, row.label, INK, true);
        button(d, row.minus, "−", mouse, false, true);
        d.fill(row.value, 0xFF_0B_0D_14);
        centered(d, &value.to_string(), row.value, INK);
        button(d, row.plus, "+", mouse, false, true);
    }

    let on_off = if v.replace { &t.yes } else { &t.no };
    button(
        d,
        l.replace,
        &format!("{}: {}", t.replace, on_off),
        mouse,
        v.replace,
        v.replace_allowed,
    );

    if let Some(c) = &v.counters {
        let [cx, cy] = l.counters;
        let avail = c.available.map_or(t.creative.clone(), |n| n.to_string());
        let lines = [
            (format!("{}: {}", t.needed, c.needed), INK),
            (format!("{}: {}", t.available, avail), INK),
            (
                format!("{}: {}", t.missing, c.missing),
                if c.missing > 0 { BAD } else { MUTED },
            ),
            (
                format!("{}: {} / {}", t.valid, c.valid, c.total),
                if c.valid == 0 { AMBER } else { ACCENT },
            ),
        ];
        for (i, (text, color)) in lines.iter().enumerate() {
            d.text(text, [cx, cy + i as f32 * LINE_H], *color, true);
        }
    }
    button(d, l.confirm, &t.confirm, mouse, false, v.can_confirm);
    button(d, l.cancel, &t.cancel, mouse, false, v.can_cancel);
    if contains(l.close, mouse) {
        let _ = d.gui_tooltip(&[Text::literal(t.close.clone())], mouse);
    }
    if !v.replace_allowed && contains(l.replace, mouse) {
        let _ = d.gui_tooltip(&[Text::literal(t.replace_off.clone())], mouse);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [640.0, 360.0];

    fn center(r: Rect) -> [f32; 2] {
        [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
    }

    fn all_rects(l: &Layout) -> Vec<Rect> {
        let mut v = vec![
            l.close,
            l.mat_prev,
            l.mat_mid,
            l.mat_next,
            l.replace,
            l.confirm,
            l.cancel,
        ];
        v.extend(l.modes);
        for r in &l.dims {
            v.extend([r.minus, r.value, r.plus]);
        }
        v
    }

    #[test]
    fn panel_is_centred_and_inside_the_screen() {
        for dims in 0..=3 {
            let l = layout(SIZE, dims);
            let [x, y, w, h] = l.panel;
            assert!(x >= 0.0 && y >= 0.0, "{dims}");
            assert!(x + w <= SIZE[0] && y + h <= SIZE[1], "{dims}");
            assert!((x + w / 2.0 - SIZE[0] / 2.0).abs() <= 1.0);
        }
    }

    #[test]
    fn every_control_is_inside_the_panel_and_none_overlap() {
        let l = layout(SIZE, 3);
        let rects = all_rects(&l);
        let [px, py, pw, ph] = l.panel;
        for r in &rects {
            assert!(r[0] >= px && r[1] >= py, "{r:?}");
            assert!(r[0] + r[2] <= px + pw + 0.01 && r[1] + r[3] <= py + ph, "{r:?}");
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
    fn clicks_reach_their_controls() {
        let l = layout(SIZE, 2);
        assert_eq!(hit(&l, center(l.close)), Hit::Close);
        for i in 0..4 {
            assert_eq!(hit(&l, center(l.modes[i])), Hit::Mode(i));
        }
        assert_eq!(hit(&l, center(l.mat_prev)), Hit::Material(-1));
        assert_eq!(hit(&l, center(l.mat_next)), Hit::Material(1));
        assert_eq!(hit(&l, center(l.dims[1].minus)), Hit::Dim { axis: 1, delta: -1 });
        assert_eq!(hit(&l, center(l.dims[0].plus)), Hit::Dim { axis: 0, delta: 1 });
        assert_eq!(hit(&l, center(l.replace)), Hit::Replace);
        assert_eq!(hit(&l, center(l.confirm)), Hit::Confirm);
        assert_eq!(hit(&l, center(l.cancel)), Hit::Cancel);
        assert_eq!(hit(&l, [1.0, 1.0]), Hit::None);
    }

    #[test]
    fn the_panel_grows_with_the_dimension_rows() {
        let a = layout(SIZE, 1).panel[3];
        let b = layout(SIZE, 3).panel[3];
        assert!(b > a);
    }
}
