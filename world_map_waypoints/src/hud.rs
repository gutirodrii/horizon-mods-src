//! HUD de navegación: la brújula, el destino y los marcadores flotando en su sitio del mundo.
use crate::i18n::Lang;
use crate::ui::{self, GOLD, INK, MUTED};
use crate::waypoints::{self, Book, Waypoint};
use mod_api::{ClientHost, Corner, DrawContext};

/// Grados a cada lado del centro de la brújula.
pub const HALF_FOV: f32 = 80.0;
const BAR_H: f32 = 15.0;
/// Marcadores flotantes a la vez, además del destino.
const MAX_WORLD: usize = 8;

/// Dónde va el HUD (en el orden del ajuste `hud_position`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Position {
    #[default]
    Center,
    Left,
    Right,
}

impl Position {
    pub const KEYS: [&'static str; 3] = ["top_center", "top_left", "top_right"];

    pub fn from_index(i: u32) -> Position {
        match i {
            1 => Position::Left,
            2 => Position::Right,
            _ => Position::Center,
        }
    }

    /// Borde izquierdo de una caja de ancho `w`.
    pub fn x(self, screen: f32, w: f32) -> f32 {
        match self {
            Position::Center => ((screen - w) / 2.0).floor(),
            Position::Left => 4.0,
            Position::Right => screen - w - 4.0,
        }
    }
}

pub struct Options {
    pub compass: bool,
    pub world: bool,
    pub position: Position,
}

/// Posición x en la brújula para un ángulo relativo; `None` si queda fuera.
pub fn compass_x(center: f32, half_width: f32, rel: f32) -> Option<f32> {
    (rel.abs() <= HALF_FOV).then(|| center + rel / HALF_FOV * half_width)
}

/// Lo que se navega: marcadores del HUD con su ángulo y distancia, y el destino.
pub struct Plan<'a> {
    pub marks: Vec<(&'a Waypoint, f32, f64)>,
    pub target: Option<(&'a Waypoint, f32, f64)>,
}

/// Decide qué enseña el HUD. Solo entran marcadores de `dimension`: los de otras no se navegan.
pub fn plan<'a>(book: &'a Book, dimension: &str, me: [f64; 3], yaw: f32) -> Plan<'a> {
    let read = |w: &'a Waypoint| (w, waypoints::relative_angle(yaw, waypoints::bearing(me, w.pos)), waypoints::distance(me, w.pos));
    let target = book.active_target(dimension).map(read);
    let mut marks: Vec<_> = book
        .list
        .iter()
        .filter(|w| w.hud && w.dimension == dimension && target.is_none_or(|t| t.0.id != w.id))
        .map(read)
        .collect();
    // De lejos a cerca: los cercanos se dibujan encima.
    marks.sort_by(|a, b| b.2.total_cmp(&a.2));
    Plan { marks, target }
}

/// `y` libre bajo lo que el juego ya dibuja en esa zona de arriba.
fn top(host: &dyn ClientHost, zone: [f32; 2]) -> f32 {
    let mut y = 4.0f32;
    for layer in ["minecraft:boss_overlay", "minecraft:effects"] {
        if let Some([x, ly, w, h]) = host.hud_layer_bounds(layer)
            && w > 0.0
            && x < zone[1]
            && x + w > zone[0]
            && ly < 60.0
        {
            y = y.max(ly + h + 4.0);
        }
    }
    y
}

#[allow(clippy::too_many_arguments)]
pub fn draw(d: &mut dyn DrawContext, host: &dyn ClientHost, lang: &Lang, p: &Plan<'_>, me: [f64; 3], yaw: f32, o: &Options) {
    if o.world {
        world(d, host, p);
    }
    let [sw, _] = d.size();
    // F3 ocupa las dos columnas de arriba.
    let free = match o.position {
        Position::Center => true,
        Position::Left => host.native_corner_shown(Corner::TopLeft),
        Position::Right => host.native_corner_shown(Corner::TopRight),
    };
    if !free || (p.marks.is_empty() && p.target.is_none()) {
        return;
    }
    let w = 182.0f32.min(sw * 0.45).floor();
    let x = o.position.x(sw, w);
    let mut y = top(host, [x, x + w]);
    if o.compass {
        compass(d, host, lang, p, [x, y, w, BAR_H], yaw);
        y += BAR_H + 4.0;
    }
    if let Some((w, rel, dist)) = p.target {
        target(d, host, lang, w, rel, dist, me, o.position, y);
    }
}

fn compass(d: &mut dyn DrawContext, host: &dyn ClientHost, lang: &Lang, p: &Plan<'_>, r: [f32; 4], yaw: f32) {
    let (cx, half) = (r[0] + r[2] / 2.0, r[2] / 2.0 - 8.0);
    d.fill(r, 0xA0_14_10_0C);
    d.fill([r[0], r[1] + r[3] - 1.0, r[2], 1.0], 0xC0_7A_5A_30);
    for i in 0..24 {
        let b = i as f32 * 15.0;
        let Some(x) = compass_x(cx, half, waypoints::relative_angle(yaw, b)) else { continue };
        if i % 3 == 0 {
            let key = waypoints::compass_point(b);
            let label = lang.get(host, &format!("dir.{key}"));
            let main = i % 6 == 0;
            let color = match key {
                "n" => 0xFF_FF_6A_58,
                _ if main => INK,
                _ => 0xB0_B4_A4_86,
            };
            let tw = d.text_width(&label);
            d.text(&label, [(x - tw / 2.0 + 0.5).round(), r[1] + 4.0], color, main);
        } else {
            d.fill([x.round(), r[1] + 6.0, 1.0, 4.0], 0x70_FF_FF_FF);
        }
    }
    let all = p.marks.iter().map(|m| (m, false)).chain(p.target.iter().map(|t| (t, true)));
    for ((w, rel, _), is_target) in all {
        // Los de fuera se pegan al borde, más tenues.
        let inside = compass_x(cx, half, *rel);
        let x = inside.unwrap_or(if *rel < 0.0 { r[0] + 5.0 } else { r[0] + r[2] - 5.0 });
        let alpha = if inside.is_some() || is_target { 255 } else { 110 };
        ui::marker(d, [x, r[1] + r[3] / 2.0], w, 8.0, is_target, alpha);
    }
    d.fill([cx.floor(), r[1] - 1.0, 1.0, 3.0], GOLD);
    d.fill([cx.floor(), r[1] + r[3] - 2.0, 1.0, 3.0], GOLD);
}

#[allow(clippy::too_many_arguments)]
fn target(
    d: &mut dyn DrawContext,
    host: &dyn ClientHost,
    lang: &Lang,
    w: &Waypoint,
    rel: f32,
    dist: f64,
    me: [f64; 3],
    position: Position,
    y: f32,
) {
    let name = ui::fit(d, &w.name, 130.0);
    let dir = lang.get(host, &format!("dir.{}", waypoints::compass_point(waypoints::bearing(me, w.pos))));
    let up = match w.pos[1] - me[1].floor() as i32 {
        v if v > 2 => format!("  ↑{v}"),
        v if v < -2 => format!("  ↓{}", -v),
        _ => String::new(),
    };
    let distance = format!("{} {dir}{up}", waypoints::format_distance(dist));
    let coords = format!("{} {} {}", w.pos[0], w.pos[1], w.pos[2]);
    let tw = [&name, &distance, &coords].iter().map(|t| d.text_width(t)).fold(0.0, f32::max);
    let bw = tw + 36.0;
    let r = [position.x(d.size()[0], bw), y, bw, 34.0];
    d.fill(r, 0xA0_14_10_0C);
    d.fill([r[0], r[1], 2.0, r[3]], w.color | 0xFF00_0000);
    ui::arrow(d, [r[0] + 16.0, r[1] + 17.0], rel, 1.0, if rel.abs() < 8.0 { GOLD } else { 0xFF_4A_90_E0 });
    let x = r[0] + 30.0;
    d.text(&name, [x, r[1] + 3.0], GOLD, true);
    d.text(&distance, [x, r[1] + 13.0], INK, true);
    d.text(&coords, [x, r[1] + 23.0], MUTED, true);
}

/// Los más cercanos (y el destino), donde están; el nombre, al mirarlos.
fn world(d: &mut dyn DrawContext, host: &dyn ClientHost, p: &Plan<'_>) {
    let [sw, sh] = d.size();
    let from = p.marks.len().saturating_sub(MAX_WORLD);
    for ((w, _, dist), is_target) in p.marks[from..].iter().map(|m| (m, false)).chain(p.target.iter().map(|t| (t, true))) {
        if *dist < 3.0 {
            continue;
        }
        let c = waypoints::center(w.pos);
        let Some([nx, ny, _]) = host.project([c[0], c[1] + 1.0, c[2]]) else { continue };
        if !(-1.05..=1.05).contains(&nx) || !(-1.05..=1.05).contains(&ny) {
            continue;
        }
        let at = [((nx + 1.0) / 2.0 * sw).round(), ((1.0 - ny) / 2.0 * sh).round()];
        let looked = (at[0] - sw / 2.0).abs() < 22.0 && (at[1] - sh / 2.0).abs() < 22.0;
        ui::marker(d, at, w, 10.0, is_target, if looked || is_target { 235 } else { 160 });
        let mut below = at[1] + 9.0;
        let mut line = |d: &mut dyn DrawContext, text: &str, color: u32| {
            let tw = d.text_width(text);
            d.fill([at[0] - tw / 2.0 - 2.0, below - 1.0, tw + 4.0, 10.0], 0x70_14_10_0C);
            d.text(text, [(at[0] - tw / 2.0).round(), below], color, true);
            below += 10.0;
        };
        if looked {
            line(d, &w.name, GOLD);
        }
        if looked || is_target {
            line(d, &waypoints::format_distance(*dist), INK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Book {
        let mut b = Book::default();
        let north = Waypoint::new(1, "Norte", [0, 64, -100], "minecraft:overworld");
        let mut hidden = Waypoint::new(2, "Oculto", [100, 64, 0], "minecraft:overworld");
        hidden.hud = false;
        let near = Waypoint::new(4, "Cerca", [0, 64, 20], "minecraft:overworld");
        let nether = Waypoint::new(3, "Portal", [0, 64, 10], "minecraft:the_nether");
        b.list = vec![north, hidden, near, nether];
        b.target = Some(1);
        b
    }

    #[test]
    fn only_this_dimension_is_navigated() {
        let b = book();
        let me = [0.5, 64.0, 0.5];
        let p = plan(&b, "minecraft:overworld", me, 180.0);
        let (w, rel, dist) = p.target.unwrap();
        assert_eq!(w.id, 1);
        assert!(rel.abs() < 1.0 && (dist - 100.0).abs() < 1.0, "mirando al norte queda delante");
        assert_eq!(p.marks.iter().map(|m| m.0.id).collect::<Vec<_>>(), [4], "ni el oculto ni el destino repetido");
        let nether = plan(&b, "minecraft:the_nether", me, 0.0);
        assert!(nether.target.is_none(), "un destino de la superficie no se navega en el Nether");
        assert_eq!(nether.marks.len(), 1);
    }

    #[test]
    fn the_direction_changes_with_the_player() {
        let b = book();
        let at = |me, yaw| plan(&b, "minecraft:overworld", me, yaw).target.unwrap().1;
        assert!((at([0.5, 64.0, 0.5], 90.0) - 90.0).abs() < 1.0, "mirando al oeste, el norte queda a la derecha");
        assert!((at([0.5, 64.0, -200.0], 180.0).abs() - 180.0).abs() < 1.0, "pasado de largo, queda detrás");
    }

    #[test]
    fn the_compass_keeps_marks_inside() {
        assert_eq!(compass_x(100.0, 80.0, 0.0), Some(100.0));
        assert_eq!(compass_x(100.0, 80.0, HALF_FOV), Some(180.0));
        assert_eq!(compass_x(100.0, 80.0, 120.0), None);
        assert_eq!(Position::Right.x(480.0, 100.0), 376.0);
    }
}
