//! Piezas de dibujo que comparten el HUD del sueño y el Códice: texto a escala, marcos, barras.
use mod_api::client::hud_layout::PoseOp;
use mod_api::{DrawContext, GuiDraw, Text};

/// Escala del texto pequeño.
pub const SMALL: f32 = 0.75;

/// `color` con la opacidad multiplicada por `alpha` (0 a 1).
pub fn fade(color: u32, alpha: f32) -> u32 {
    let a = ((color >> 24) as f32 * alpha.clamp(0.0, 1.0)).round() as u32;
    (a << 24) | (color & 0x00FF_FFFF)
}

/// Mezcla de dos colores ARGB: `t` = 0 da `a`, 1 da `b`.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xFF) as f32, ((b >> shift) & 0xFF) as f32);
        ((x + (y - x) * t).round() as u32) << shift
    };
    ch(24) | ch(16) | ch(8) | ch(0)
}

/// Texto a `scale` con la esquina en `(x, y)`.
pub fn text(draw: &mut dyn DrawContext, s: &str, x: f32, y: f32, scale: f32, color: u32, shadow: bool) {
    // El texto casi transparente no se dibuja (el juego trata la opacidad mínima como opaca).
    if color >> 24 < 8 {
        return;
    }
    if (scale - 1.0).abs() < 0.01 {
        draw.text(s, [x.round(), y.round()], color, shadow);
        return;
    }
    let ops = [
        GuiDraw::Push(vec![PoseOp::Translate(x, y), PoseOp::Scale(scale, scale)]),
        GuiDraw::Text { text: Text::literal(s), x: 0, y: 0, color, shadow },
        GuiDraw::Pop,
    ];
    let _ = draw.gui_paint(&ops);
}

pub fn width(draw: &dyn DrawContext, s: &str, scale: f32) -> f32 {
    draw.text_width(s) * scale
}

/// Texto centrado en `cx`.
pub fn centered(draw: &mut dyn DrawContext, s: &str, cx: f32, y: f32, scale: f32, color: u32, shadow: bool) {
    let w = width(draw, s, scale);
    text(draw, s, cx - w / 2.0, y, scale, color, shadow);
}

/// Texto pegado a la derecha de `right`.
pub fn right(draw: &mut dyn DrawContext, s: &str, right: f32, y: f32, scale: f32, color: u32, shadow: bool) {
    let w = width(draw, s, scale);
    text(draw, s, right - w, y, scale, color, shadow);
}

/// Parte `s` en líneas de no más de `max` de ancho, midiendo con `measure`.
pub fn wrap_with(s: &str, max: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        let candidate = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if !line.is_empty() && measure(&candidate) > max {
            lines.push(std::mem::take(&mut line));
            line = word.to_owned();
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

pub fn wrap(draw: &dyn DrawContext, s: &str, max: f32, scale: f32) -> Vec<String> {
    wrap_with(s, max, |t| draw.text_width(t) * scale)
}

/// Párrafo ajustado a `max` de ancho; devuelve la `y` siguiente.
pub fn paragraph(draw: &mut dyn DrawContext, s: &str, x: f32, y: f32, max: f32, scale: f32, color: u32) -> f32 {
    let step = (9.0 * scale).ceil() + 1.0;
    let mut y = y;
    for line in wrap(draw, s, max, scale) {
        text(draw, &line, x, y, scale, color, false);
        y += step;
    }
    y
}

/// Borde de un píxel alrededor de `rect` (`[x, y, ancho, alto]`).
pub fn outline(draw: &mut dyn DrawContext, r: [f32; 4], color: u32) {
    draw.fill([r[0], r[1], r[2], 1.0], color);
    draw.fill([r[0], r[1] + r[3] - 1.0, r[2], 1.0], color);
    draw.fill([r[0], r[1] + 1.0, 1.0, r[3] - 2.0], color);
    draw.fill([r[0] + r[2] - 1.0, r[1] + 1.0, 1.0, r[3] - 2.0], color);
}

/// Un panel: fondo en degradado y borde.
pub fn panel(draw: &mut dyn DrawContext, r: [f32; 4], top: u32, bottom: u32, border: u32) {
    draw.fill_gradient(r, top, bottom);
    outline(draw, r, border);
}

/// Una barra de progreso: fondo, relleno hasta `fraction` y un brillo arriba.
pub fn bar(draw: &mut dyn DrawContext, r: [f32; 4], fraction: f32, back: u32, fill: u32) {
    draw.fill(r, back);
    let w = ((r[2] - 2.0) * fraction.clamp(0.0, 1.0)).round();
    if w > 0.0 {
        draw.fill([r[0] + 1.0, r[1] + 1.0, w, r[3] - 2.0], fill);
        draw.fill([r[0] + 1.0, r[1] + 1.0, w, 1.0], mix(fill, 0xFFFF_FFFF, 0.35));
    }
}

/// Un disco relleno de `color` (por franjas de un píxel).
pub fn disc(draw: &mut dyn DrawContext, c: [f32; 2], r: f32, color: u32) {
    let rows = (r * 2.0).ceil() as i32;
    for i in 0..rows {
        let y = -r + i as f32 + 0.5;
        let half = (r * r - y * y).max(0.0).sqrt();
        draw.fill([c[0] - half, c[1] + y - 0.5, half * 2.0, 1.0], color);
    }
}

/// Un rombo centrado en `c` de medio lado `r`.
pub fn diamond(draw: &mut dyn DrawContext, c: [f32; 2], r: f32, color: u32) {
    draw.quad([[c[0], c[1] - r], [c[0] + r, c[1]], [c[0], c[1] + r], [c[0] - r, c[1]]], color);
}

/// ¿Está `p` dentro de `rect`?
pub fn inside(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

/// Un valor entre 0 y 1 que sube y baja con el tiempo (para latidos y brillos).
pub fn pulse(clock: f32, period: f32) -> f32 {
    0.5 + 0.5 * (clock / period * std::f32::consts::TAU).sin()
}

/// Minutos y segundos de `ticks`.
pub fn time_text(ticks: i32) -> String {
    let secs = (ticks.max(0) + 19) / 20;
    format!("{}:{:02}", secs / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_round_up_to_the_second() {
        assert_eq!(time_text(1200), "1:00");
        assert_eq!(time_text(61 * 20), "1:01");
        assert_eq!(time_text(1), "0:01");
        assert_eq!(time_text(0), "0:00");
        assert_eq!(time_text(-5), "0:00");
    }

    #[test]
    fn colours_fade_and_mix() {
        assert_eq!(fade(0xFF112233, 0.0), 0x00112233);
        assert_eq!(fade(0xFF112233, 1.0), 0xFF112233);
        assert_eq!(mix(0xFF000000, 0xFFFFFFFF, 0.0), 0xFF000000);
        assert_eq!(mix(0xFF000000, 0xFFFFFFFF, 1.0), 0xFFFFFFFF);
        assert_eq!(mix(0xFF000000, 0xFF646464, 0.5), 0xFF323232);
    }

    #[test]
    fn wrapping_respects_the_width() {
        let lines = wrap_with("uno dos tres cuatro cinco", 9.0, |t| t.chars().count() as f32);
        assert_eq!(lines, vec!["uno dos", "tres", "cuatro", "cinco"]);
        // Una palabra más larga que el ancho va sola en su línea.
        assert_eq!(wrap_with("supercalifragilístico sí", 5.0, |t| t.chars().count() as f32).len(), 2);
        assert!(wrap_with("", 10.0, |t| t.len() as f32).is_empty());
    }

    #[test]
    fn rects_contain_their_corner_but_not_their_edge() {
        let r = [10.0, 10.0, 5.0, 5.0];
        assert!(inside(r, [10.0, 10.0]));
        assert!(!inside(r, [15.0, 12.0]));
        assert!(!inside(r, [9.9, 12.0]));
    }
}
