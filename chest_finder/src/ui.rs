//! Interfaz del buscador (solo cliente): disposición, qué hay bajo el ratón y dibujo.
//!
//! La disposición, los clics y el desplazamiento son funciones puras con tests. El dibujo recibe un
//! [`Model`] ya preparado y un `DrawContext`, sin tocar el estado del juego.
use crate::guide::{format_coords, format_distance, vertical_hint};
use crate::model::{Container, ContainerKind, Snapshot};
use crate::search::{ItemInfo, Row};
use mod_api::{DrawContext, ItemKey, Text};

pub const PANEL_W: f32 = 364.0;
pub const PANEL_H: f32 = 236.0;
const MARGIN: f32 = 4.0;

// Paleta: pizarra oscura con acento ámbar, a juego con la señal del mundo.
const INK: u32 = 0xFF_E8_EE_F5;
const MUTED: u32 = 0xFF_8C_9A_AE;
const GOLD: u32 = 0xFF_F2_C9_4C;
const GOOD: u32 = 0xFF_6F_E3_A8;
const BAD: u32 = 0xFF_FF_6B_6B;
const BORDER: u32 = 0xFF_05_06_0A;

/// Cómo se agrupan los resultados.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    ByItem,
    ByContainer,
}

/// Qué hay bajo el ratón.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    None,
    Close,
    Refresh,
    ClearQuery,
    Tab(View),
    Locate,
    Cancel,
    /// El área de la lista, sin fila concreta debajo.
    List,
    /// Una fila de `Model::rows`.
    Row(usize),
    Search,
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub panel: [f32; 4],
    pub close: [f32; 4],
    pub refresh: [f32; 4],
    pub search: [f32; 4],
    pub clear: [f32; 4],
    pub tab_item: [f32; 4],
    pub tab_container: [f32; 4],
    pub status: [f32; 4],
    pub list: [f32; 4],
    pub scrollbar: [f32; 4],
    pub detail: [f32; 4],
    pub locate: [f32; 4],
    pub cancel: [f32; 4],
}

pub fn contains(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

pub fn layout(size: [f32; 2]) -> Layout {
    let w = PANEL_W.min((size[0] - MARGIN * 2.0).max(200.0));
    let h = PANEL_H.min((size[1] - MARGIN * 2.0).max(150.0));
    let x = ((size[0] - w) / 2.0).floor().max(0.0);
    let y = ((size[1] - h) / 2.0).floor().max(0.0);
    let inner = w - 16.0;
    let detail_h = 40.0;
    let list_y = y + 60.0;
    let list_h = (h - 60.0 - detail_h - 12.0).max(40.0);
    Layout {
        panel: [x, y, w, h],
        close: [x + w - 20.0, y + 4.0, 14.0, 14.0],
        refresh: [x + w - 94.0, y + 4.0, 70.0, 14.0],
        search: [x + 8.0, y + 22.0, inner, 16.0],
        clear: [x + 8.0 + inner - 14.0, y + 23.0, 14.0, 14.0],
        tab_item: [x + 8.0, y + 42.0, 84.0, 14.0],
        tab_container: [x + 96.0, y + 42.0, 96.0, 14.0],
        status: [x + 196.0, y + 42.0, inner - 188.0, 14.0],
        list: [x + 8.0, list_y, inner - 6.0, list_h],
        scrollbar: [x + 8.0 + inner - 4.0, list_y, 4.0, list_h],
        detail: [x + 8.0, list_y + list_h + 6.0, inner, detail_h],
        locate: [x + 8.0 + inner - 150.0, list_y + list_h + 6.0 + 20.0, 76.0, 16.0],
        cancel: [x + 8.0 + inner - 70.0, list_y + list_h + 6.0 + 20.0, 70.0, 16.0],
    }
}

/// Alto total de las filas.
pub fn content_height(rows: &[Row]) -> f32 {
    rows.iter().map(Row::height).sum()
}

/// El desplazamiento más grande que deja la lista llena.
pub fn max_scroll(rows: &[Row], list_h: f32) -> f32 {
    (content_height(rows) - list_h).max(0.0)
}

pub fn clamp_scroll(scroll: f32, rows: &[Row], list_h: f32) -> f32 {
    scroll.clamp(0.0, max_scroll(rows, list_h))
}

/// La fila bajo el ratón, si el ratón está sobre la lista.
pub fn row_at(rows: &[Row], scroll: f32, list: [f32; 4], mouse: [f32; 2]) -> Option<usize> {
    if !contains(list, mouse) {
        return None;
    }
    let target = mouse[1] - list[1] + scroll;
    let mut top = 0.0;
    for (i, r) in rows.iter().enumerate() {
        let bottom = top + r.height();
        if target >= top && target < bottom {
            return Some(i);
        }
        top = bottom;
    }
    None
}

/// Desplazamiento que deja la fila `index` a la vista.
pub fn scroll_to_row(rows: &[Row], index: usize, scroll: f32, list_h: f32) -> f32 {
    let top: f32 = rows.iter().take(index).map(Row::height).sum();
    let bottom = top + rows.get(index).map_or(0.0, Row::height);
    if top < scroll {
        top
    } else if bottom > scroll + list_h {
        bottom - list_h
    } else {
        scroll
    }
}

pub fn hit(l: &Layout, rows: &[Row], scroll: f32, mouse: [f32; 2]) -> Hit {
    if contains(l.close, mouse) {
        return Hit::Close;
    }
    if contains(l.refresh, mouse) {
        return Hit::Refresh;
    }
    if contains(l.clear, mouse) {
        return Hit::ClearQuery;
    }
    if contains(l.search, mouse) {
        return Hit::Search;
    }
    if contains(l.tab_item, mouse) {
        return Hit::Tab(View::ByItem);
    }
    if contains(l.tab_container, mouse) {
        return Hit::Tab(View::ByContainer);
    }
    if contains(l.locate, mouse) {
        return Hit::Locate;
    }
    if contains(l.cancel, mouse) {
        return Hit::Cancel;
    }
    if let Some(i) = row_at(rows, scroll, l.list, mouse) {
        return Hit::Row(i);
    }
    if contains(l.list, mouse) {
        return Hit::List;
    }
    Hit::None
}

/// Recorta `text` con «…» para que quepa en `max` píxeles.
pub fn fit(d: &dyn DrawContext, text: &str, max: f32) -> String {
    if d.text_width(text) <= max {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>() + "…";
        if d.text_width(&candidate) <= max {
            return candidate;
        }
    }
    String::new()
}

/// Estado de la lista para el dibujo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Esperando la primera respuesta del servidor.
    Loading,
    /// El servidor no respondió (el mod no está en el servidor o no hay mundo).
    Unavailable,
    Ready,
}

/// Todo lo que el dibujo necesita, ya resuelto.
pub struct Model<'a> {
    pub status: Status,
    pub snapshot: Option<&'a Snapshot>,
    pub infos: &'a [ItemInfo],
    /// Iconos de los objetos, en el orden de `snapshot.items`.
    pub icons: &'a [Option<ItemKey>],
    /// Iconos de contenedor: cofre, cofre trampa, barril, shulker.
    pub kind_icons: &'a [Option<ItemKey>; 4],
    pub rows: &'a [Row],
    pub results: usize,
    pub scroll: f32,
    pub query: &'a str,
    pub caret_on: bool,
    pub view: View,
    pub selected: Option<[i32; 3]>,
    pub guiding: bool,
    pub me: [f64; 3],
    /// Una vez abierta la interfaz, ticks de reloj para animaciones.
    pub clock: f32,
}

fn kind_icon(m: &Model<'_>, kind: ContainerKind) -> Option<ItemKey> {
    let i = match kind {
        ContainerKind::Chest | ContainerKind::DoubleChest => 0,
        ContainerKind::TrappedChest | ContainerKind::DoubleTrappedChest => 1,
        ContainerKind::Barrel => 2,
        ContainerKind::ShulkerBox => 3,
    };
    m.kind_icons[i]
}

fn item_name(m: &Model<'_>, item: u32) -> String {
    m.infos.get(item as usize).map_or_else(String::new, |i| i.name.clone())
}

fn icon(d: &mut dyn DrawContext, key: Option<ItemKey>, at: [f32; 2], size: f32) {
    if let Some(k) = key {
        d.item(k, at, size);
    }
}

fn count_text(n: u64) -> String {
    format!("×{n}")
}

/// Línea de ubicación de un contenedor: tipo, coordenadas y distancia viva al jugador.
pub fn place_line(c: &Container, me: [f64; 3]) -> String {
    format!("{} · {} · {}", c.kind.label(), format_coords(c.pos), format_distance(c.distance_to(me)))
}

pub fn render(d: &mut dyn DrawContext, size: [f32; 2], mouse: [f32; 2], m: &Model<'_>) {
    let l = layout(size);
    let [px, py, pw, ph] = l.panel;
    d.fill([0.0, 0.0, size[0], size[1]], 0x70_05_06_0A);
    d.fill([px - 1.0, py - 1.0, pw + 2.0, ph + 2.0], BORDER);
    d.fill_gradient(l.panel, 0xF4_1B_1F_2B, 0xF4_10_12_1A);

    // Cabecera.
    icon(d, m.kind_icons[0], [px + 7.0, py + 3.0], 14.0);
    d.text("Chest Finder", [px + 25.0, py + 7.0], INK, true);
    let _ = d.widget_button(l.refresh, &Text::literal("Actualizar"), true, contains(l.refresh, mouse));
    let hover_close = contains(l.close, mouse);
    d.text("✕", [l.close[0] + 3.0, l.close[1] + 3.0], if hover_close { BAD } else { MUTED }, true);

    draw_search(d, &l, m);
    draw_tabs(d, &l, mouse, m);
    draw_list(d, &l, mouse, m);
    draw_detail(d, &l, mouse, m);
}

fn draw_search(d: &mut dyn DrawContext, l: &Layout, m: &Model<'_>) {
    let s = l.search;
    d.fill([s[0] - 1.0, s[1] - 1.0, s[2] + 2.0, s[3] + 2.0], 0xFF_3A_40_52);
    d.fill(s, 0xFF_0B_0D_14);
    if m.query.is_empty() {
        d.text("Buscar objeto, categoría o #tag…", [s[0] + 5.0, s[1] + 4.0], 0xFF_5C_66_78, false);
        if m.caret_on {
            d.fill([s[0] + 3.0, s[1] + 3.0, 1.0, 10.0], INK);
        }
        return;
    }
    let max = s[2] - 24.0;
    // Si no cabe, se enseña el final del texto (donde está el cursor).
    let mut shown: String = m.query.to_owned();
    while d.text_width(&shown) > max && shown.chars().count() > 1 {
        shown.remove(0);
    }
    d.text(&shown, [s[0] + 5.0, s[1] + 4.0], INK, true);
    if m.caret_on {
        let x = s[0] + 5.0 + d.text_width(&shown);
        d.fill([x, s[1] + 3.0, 1.0, 10.0], INK);
    }
    d.text("✕", [l.clear[0] + 3.0, l.clear[1] + 3.0], MUTED, true);
}

fn draw_tabs(d: &mut dyn DrawContext, l: &Layout, mouse: [f32; 2], m: &Model<'_>) {
    for (rect, view, label) in [(l.tab_item, View::ByItem, "Por objeto"), (l.tab_container, View::ByContainer, "Por contenedor")] {
        let on = m.view == view;
        let hover = contains(rect, mouse);
        d.fill(rect, if on { 0xFF_2A_30_44 } else if hover { 0xFF_20_25_35 } else { 0xFF_16_19_24 });
        if on {
            d.fill([rect[0], rect[1] + rect[3] - 2.0, rect[2], 2.0], GOLD);
        }
        let w = d.text_width(label);
        d.text(label, [(rect[0] + (rect[2] - w) / 2.0).floor(), rect[1] + 3.0], if on { INK } else { MUTED }, true);
    }
    let status = match (m.status, m.snapshot) {
        (Status::Ready, Some(s)) => {
            let more = if s.truncated { " · recortado" } else { "" };
            format!("{} resultados · radio {}{more}", m.results, s.radius)
        }
        (Status::Loading, _) => "Buscando…".to_owned(),
        _ => "Sin datos".to_owned(),
    };
    let status = fit(d, &status, l.status[2]);
    let w = d.text_width(&status);
    d.text(&status, [l.status[0] + l.status[2] - w, l.status[1] + 3.0], MUTED, false);
}

fn draw_list(d: &mut dyn DrawContext, l: &Layout, mouse: [f32; 2], m: &Model<'_>) {
    let list = l.list;
    d.fill([list[0] - 1.0, list[1] - 1.0, list[2] + 2.0 + 6.0, list[3] + 2.0], 0xFF_23_27_33);
    d.fill([list[0], list[1], list[2] + 6.0, list[3]], 0xFF_0B_0D_14);

    if m.rows.is_empty() {
        let msg = match (m.status, m.snapshot) {
            (Status::Loading, _) => "Buscando contenedores cercanos…",
            (Status::Unavailable, _) => "El servidor no responde. ¿Tiene el mod instalado?",
            (_, Some(s)) if s.containers.is_empty() => "No hay contenedores cargados dentro del radio.",
            _ if m.query.is_empty() => "Los contenedores cercanos están vacíos.",
            _ => "Ningún resultado para esa búsqueda.",
        };
        let w = d.text_width(msg);
        d.text(msg, [(list[0] + (list[2] - w) / 2.0).floor(), list[1] + list[3] / 2.0 - 4.0], MUTED, false);
        return;
    }

    let clipped = d.push_clip(list).is_ok();
    let mut y = list[1] - m.scroll;
    for (i, row) in m.rows.iter().enumerate() {
        let h = row.height();
        if y + h >= list[1] && y <= list[1] + list[3] {
            let rect = [list[0], y, list[2], h];
            let hover = contains(list, mouse) && contains(rect, mouse);
            draw_row(d, rect, row, i, hover, m);
        }
        y += h;
    }
    if clipped {
        let _ = d.pop_clip();
    }

    // Barra de desplazamiento.
    let max = max_scroll(m.rows, list[3]);
    if max > 0.0 {
        let bar = l.scrollbar;
        d.fill(bar, 0xFF_16_19_24);
        let total = content_height(m.rows);
        let thumb_h = (bar[3] * list[3] / total).max(10.0);
        let thumb_y = bar[1] + (bar[3] - thumb_h) * (m.scroll / max);
        d.fill([bar[0], thumb_y, bar[2], thumb_h], 0xFF_5C_66_78);
    }
}

fn is_selected(m: &Model<'_>, container: usize) -> bool {
    match (m.selected, m.snapshot.and_then(|s| s.containers.get(container))) {
        (Some(p), Some(c)) => c.pos == p,
        _ => false,
    }
}

fn draw_row(d: &mut dyn DrawContext, r: [f32; 4], row: &Row, _index: usize, hover: bool, m: &Model<'_>) {
    let Some(snap) = m.snapshot else { return };
    match row {
        Row::ItemHeader { item, total, containers } => {
            d.fill(r, 0xFF_1A_1E_2A);
            icon(d, m.icons.get(*item as usize).copied().flatten(), [r[0] + 3.0, r[1] + 1.0], 12.0);
            let right = format!("{} en {} {}", total, containers, if *containers == 1 { "contenedor" } else { "contenedores" });
            let rw = d.text_width(&right);
            d.text(&right, [r[0] + r[2] - rw - 6.0, r[1] + 3.0], MUTED, false);
            let name = fit(d, &item_name(m, *item), r[2] - rw - 34.0);
            d.text(&name, [r[0] + 19.0, r[1] + 3.0], GOLD, true);
        }
        Row::ContainerHeader { container, total } => {
            let Some(c) = snap.containers.get(*container) else { return };
            d.fill(r, 0xFF_1A_1E_2A);
            icon(d, kind_icon(m, c.kind), [r[0] + 3.0, r[1] + 1.0], 12.0);
            let right = format!("{total} coinciden");
            let rw = d.text_width(&right);
            d.text(&right, [r[0] + r[2] - rw - 6.0, r[1] + 3.0], MUTED, false);
            let title = fit(d, &format!("{} · {}", c.kind.label(), format_distance(c.distance_to(m.me))), r[2] - rw - 34.0);
            d.text(&title, [r[0] + 19.0, r[1] + 3.0], GOLD, true);
        }
        Row::Entry(h) => {
            let Some(c) = snap.containers.get(h.container) else { return };
            let selected = is_selected(m, h.container);
            if selected {
                d.fill(r, 0xFF_2A_30_44);
                d.fill([r[0], r[1], 2.0, r[3]], GOLD);
            } else if hover {
                d.fill(r, 0xFF_20_25_35);
            }
            icon(d, m.icons.get(h.item as usize).copied().flatten(), [r[0] + 5.0, r[1] + 3.0], 16.0);
            let count = count_text(h.total());
            let cw = d.text_width(&count);
            d.text(&count, [r[0] + r[2] - cw - 6.0, r[1] + 3.0], GOLD, true);
            let name = fit(d, &item_name(m, h.item), r[2] - cw - 40.0);
            d.text(&name, [r[0] + 25.0, r[1] + 3.0], INK, true);
            let mut line = place_line(c, m.me);
            if let Some(v) = vertical_hint(m.me[1], c.center()[1]) {
                line.push_str(" · ");
                line.push_str(&v);
            }
            if h.nested > 0 {
                line.push_str(&format!(" · {} en shulker", h.nested));
            }
            let line = fit(d, &line, r[2] - 32.0);
            d.text(&line, [r[0] + 25.0, r[1] + 13.0], MUTED, false);
        }
    }
}

fn draw_detail(d: &mut dyn DrawContext, l: &Layout, mouse: [f32; 2], m: &Model<'_>) {
    let r = l.detail;
    d.fill([r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], 0xFF_23_27_33);
    d.fill(r, 0xFF_13_16_20);
    let selected = m.selected.and_then(|p| m.snapshot.and_then(|s| s.containers.iter().find(|c| c.pos == p)));
    match selected {
        Some(c) => {
            icon(d, kind_icon(m, c.kind), [r[0] + 4.0, r[1] + 3.0], 16.0);
            d.text(c.kind.label(), [r[0] + 25.0, r[1] + 3.0], INK, true);
            let coords = match c.pos2 {
                Some(p2) => format!("{}  y  {}", format_coords(c.pos), format_coords(p2)),
                None => format_coords(c.pos),
            };
            d.text(&fit(d, &coords, r[2] - 160.0), [r[0] + 25.0, r[1] + 13.0], MUTED, false);
            let dist = c.distance_to(m.me);
            let mut line = format!("A {}", format_distance(dist));
            if let Some(v) = vertical_hint(m.me[1], c.center()[1]) {
                line.push_str(&format!(" ({v})"));
            }
            d.text(&line, [r[0] + 6.0, r[1] + 26.0], GOOD, false);
            let label = if m.guiding { "Detener señal" } else { "Localizar" };
            let _ = d.widget_button(l.locate, &Text::literal(label), true, contains(l.locate, mouse));
        }
        None => {
            d.text("Elige un resultado para ver dónde está.", [r[0] + 6.0, r[1] + 5.0], MUTED, false);
            let _ = d.widget_button(l.locate, &Text::literal("Localizar"), false, false);
        }
    }
    let can_cancel = m.guiding || !m.query.is_empty() || m.selected.is_some();
    let _ = d.widget_button(l.cancel, &Text::literal("Cancelar"), can_cancel, can_cancel && contains(l.cancel, mouse));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{Hit as SearchHit, ENTRY_H, HEADER_H};

    fn entry(i: usize) -> Row {
        Row::Entry(SearchHit { container: i, item: 0, direct: 1, nested: 0 })
    }

    fn rows() -> Vec<Row> {
        vec![Row::ItemHeader { item: 0, total: 3, containers: 2 }, entry(0), entry(1), Row::ItemHeader { item: 1, total: 1, containers: 1 }, entry(2)]
    }

    #[test]
    fn panel_fits_common_gui_sizes() {
        for size in [[427.0, 240.0], [480.0, 270.0], [640.0, 360.0], [960.0, 540.0], [320.0, 180.0]] {
            let l = layout(size);
            let p = l.panel;
            assert!(p[0] >= 0.0 && p[1] >= 0.0 && p[0] + p[2] <= size[0] && p[1] + p[3] <= size[1], "{size:?}");
            for r in [l.close, l.refresh, l.search, l.tab_item, l.tab_container, l.list, l.detail, l.locate, l.cancel] {
                assert!(r[0] >= p[0] && r[1] >= p[1] && r[0] + r[2] <= p[0] + p[2] + 0.01 && r[1] + r[3] <= p[1] + p[3] + 0.01, "{size:?} {r:?} fuera de {p:?}");
            }
            assert!(l.list[3] >= 40.0, "la lista siempre enseña algo: {size:?}");
        }
    }

    #[test]
    fn controls_do_not_overlap() {
        let l = layout([480.0, 270.0]);
        let overlap = |a: [f32; 4], b: [f32; 4]| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
        let all = [l.close, l.refresh, l.search, l.tab_item, l.tab_container, l.status, l.list, l.detail];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                // El botón de borrar vive dentro del campo de búsqueda a propósito.
                assert!(!overlap(*a, *b), "{a:?} {b:?}");
            }
        }
        assert!(!overlap(l.locate, l.cancel));
        assert!(overlap(l.search, l.clear), "el botón de borrar está dentro del campo");
    }

    #[test]
    fn row_heights_add_up() {
        let r = rows();
        assert_eq!(content_height(&r), 2.0 * HEADER_H + 3.0 * ENTRY_H);
        assert_eq!(max_scroll(&r, 1000.0), 0.0);
        assert_eq!(max_scroll(&r, 50.0), content_height(&r) - 50.0);
    }

    #[test]
    fn row_at_follows_scroll() {
        let r = rows();
        let list = [10.0, 100.0, 200.0, 60.0];
        assert_eq!(row_at(&r, 0.0, list, [20.0, 101.0]), Some(0));
        assert_eq!(row_at(&r, 0.0, list, [20.0, 100.0 + HEADER_H + 1.0]), Some(1));
        assert_eq!(row_at(&r, 0.0, list, [20.0, 100.0 + HEADER_H + ENTRY_H + 1.0]), Some(2));
        // Con el desplazamiento de un encabezado, la primera fila visible es la 1.
        assert_eq!(row_at(&r, HEADER_H, list, [20.0, 101.0]), Some(1));
        assert_eq!(row_at(&r, 0.0, list, [5.0, 101.0]), None, "fuera de la lista a la izquierda");
        assert_eq!(row_at(&r, 0.0, list, [20.0, 99.0]), None, "por encima");
        assert_eq!(row_at(&[], 0.0, list, [20.0, 101.0]), None);
        // Más allá de la última fila no hay nada, aunque el ratón esté dentro de la lista.
        let short = vec![entry(0)];
        assert_eq!(row_at(&short, 0.0, list, [20.0, 100.0 + ENTRY_H + 5.0]), None);
    }

    #[test]
    fn scroll_is_clamped() {
        let r = rows();
        assert_eq!(clamp_scroll(-5.0, &r, 50.0), 0.0);
        assert_eq!(clamp_scroll(1e6, &r, 50.0), max_scroll(&r, 50.0));
        assert_eq!(clamp_scroll(10.0, &r, 1000.0), 0.0);
    }

    #[test]
    fn scroll_to_row_reveals_it() {
        let r = rows();
        let list_h = 40.0;
        // La última fila está fuera: se baja justo lo necesario.
        let s = scroll_to_row(&r, 4, 0.0, list_h);
        assert_eq!(s, content_height(&r) - list_h);
        // Una fila ya visible no mueve nada.
        assert_eq!(scroll_to_row(&r, 0, 0.0, list_h), 0.0);
        // Una fila por encima del desplazamiento sube hasta ella.
        assert_eq!(scroll_to_row(&r, 1, 80.0, list_h), HEADER_H);
    }

    #[test]
    fn hit_finds_every_control() {
        let l = layout([480.0, 270.0]);
        let center = |r: [f32; 4]| [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0];
        let r = rows();
        assert_eq!(hit(&l, &r, 0.0, center(l.close)), Hit::Close);
        assert_eq!(hit(&l, &r, 0.0, center(l.refresh)), Hit::Refresh);
        assert_eq!(hit(&l, &r, 0.0, center(l.tab_item)), Hit::Tab(View::ByItem));
        assert_eq!(hit(&l, &r, 0.0, center(l.tab_container)), Hit::Tab(View::ByContainer));
        assert_eq!(hit(&l, &r, 0.0, center(l.locate)), Hit::Locate);
        assert_eq!(hit(&l, &r, 0.0, center(l.cancel)), Hit::Cancel);
        assert_eq!(hit(&l, &r, 0.0, [l.search[0] + 5.0, l.search[1] + 5.0]), Hit::Search);
        assert_eq!(hit(&l, &r, 0.0, center(l.clear)), Hit::ClearQuery);
        assert_eq!(hit(&l, &r, 0.0, [l.list[0] + 5.0, l.list[1] + 2.0]), Hit::Row(0));
        assert_eq!(hit(&l, &[], 0.0, center(l.list)), Hit::List);
        assert_eq!(hit(&l, &r, 0.0, [1.0, 1.0]), Hit::None);
    }

    #[test]
    fn place_line_has_kind_coordinates_and_distance() {
        let c = Container { kind: ContainerKind::DoubleChest, pos: [10, 64, -3], pos2: Some([11, 64, -3]), lines: vec![] };
        let line = place_line(&c, [10.5, 64.5, -2.5]);
        assert!(line.starts_with("Cofre doble · 10, 64, -3 · "), "{line}");
        assert!(line.ends_with(" m"), "{line}");
    }
}
