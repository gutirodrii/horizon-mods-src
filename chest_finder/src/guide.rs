//! Señalización visual de un contenedor: el contorno que pulsa en el mundo y el indicador de
//! dirección con la distancia y las coordenadas. La geometría es pura y se prueba; el dibujo solo
//! la pasa al juego. No mueve al jugador: solo enseña dónde está el contenedor.
use crate::model::Container;
use mod_api::DrawContext;

/// Color base de la señal (ámbar), sin alfa.
const AMBER: u32 = 0x00_F2_C9_4C;
const INK: u32 = 0xFF_E8_EE_F5;
const MUTED: u32 = 0xFF_8C_9A_AE;

/// Contenedor señalado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub dimension: String,
    pub container: Container,
}

/// Ángulo en grados, de -180 a 180, entre hacia dónde mira el jugador (`yaw` de Minecraft) y la
/// dirección al destino. 0 es de frente; positivo, a la derecha.
pub fn relative_bearing(yaw: f32, from: [f64; 3], to: [f64; 3]) -> f32 {
    let (dx, dz) = (to[0] - from[0], to[2] - from[2]);
    if dx.abs() < 1e-6 && dz.abs() < 1e-6 {
        return 0.0;
    }
    // Minecraft: yaw 0 mira al sur (+z) y crece en sentido horario visto desde arriba.
    let target_yaw = (-dx).atan2(dz).to_degrees() as f32;
    let mut rel = (target_yaw - yaw) % 360.0;
    if rel > 180.0 {
        rel -= 360.0;
    } else if rel <= -180.0 {
        rel += 360.0;
    }
    rel
}

/// Los cuatro vértices de una flecha en forma de punta, girada `rel` grados en sentido horario
/// (0 apunta hacia arriba de la pantalla), centrada en `center` y de `size` píxeles de alto.
pub fn arrow(center: [f32; 2], size: f32, rel: f32) -> [[f32; 2]; 4] {
    let (s, c) = rel.to_radians().sin_cos();
    // Puntos con "arriba" = -y, antes de girar.
    let base = [[0.0, -1.0], [0.75, 0.9], [0.0, 0.45], [-0.75, 0.9]];
    base.map(|[x, y]| {
        let (x, y) = (x * size / 2.0, y * size / 2.0);
        [center[0] + x * c - y * s, center[1] + x * s + y * c]
    })
}

/// Ticks que dura un ciclo de la pulsación (2 s).
pub const PULSE_PERIOD: u32 = 40;

/// Pulsación discreta: el brillo sube y baja despacio entre 0.55 y 1.0 (un ciclo cada `PULSE_PERIOD` ticks).
pub fn pulse(ticks: f32) -> f32 {
    0.775 + 0.225 * (ticks / 20.0 * std::f32::consts::PI).sin()
}

/// ARGB del ámbar con el alfa dado (0..1).
pub fn amber(alpha: f32) -> u32 {
    (((alpha.clamp(0.0, 1.0) * 255.0).round() as u32) << 24) | AMBER
}

/// Las 12 aristas de una caja `[min x, y, z, max x, y, z]`, ensanchada `grow` por cada lado.
pub fn box_edges(b: [f64; 6], grow: f64) -> [([f64; 3], [f64; 3]); 12] {
    let (x0, y0, z0, x1, y1, z1) = (b[0] - grow, b[1] - grow, b[2] - grow, b[3] + grow, b[4] + grow, b[5] + grow);
    let p = |x: f64, y: f64, z: f64| [x, y, z];
    [
        // Base.
        (p(x0, y0, z0), p(x1, y0, z0)),
        (p(x1, y0, z0), p(x1, y0, z1)),
        (p(x1, y0, z1), p(x0, y0, z1)),
        (p(x0, y0, z1), p(x0, y0, z0)),
        // Tapa.
        (p(x0, y1, z0), p(x1, y1, z0)),
        (p(x1, y1, z0), p(x1, y1, z1)),
        (p(x1, y1, z1), p(x0, y1, z1)),
        (p(x0, y1, z1), p(x0, y1, z0)),
        // Aristas verticales.
        (p(x0, y0, z0), p(x0, y1, z0)),
        (p(x1, y0, z0), p(x1, y1, z0)),
        (p(x1, y0, z1), p(x1, y1, z1)),
        (p(x0, y0, z1), p(x0, y1, z1)),
    ]
}

/// «▲ 5» o «▼ 3» si el destino queda a más de un bloque por encima o por debajo.
pub fn vertical_hint(from_y: f64, to_y: f64) -> Option<String> {
    let dy = (to_y - from_y).round() as i32;
    match dy {
        d if d >= 2 => Some(format!("▲ {d}")),
        d if d <= -2 => Some(format!("▼ {}", -d)),
        _ => None,
    }
}

/// Distancia legible: «850 m» o «12.3 m».
pub fn format_distance(d: f64) -> String {
    if d < 10.0 { format!("{d:.1} m") } else { format!("{} m", d.round() as i64) }
}

pub fn format_coords(p: [i32; 3]) -> String {
    format!("{}, {}, {}", p[0], p[1], p[2])
}

/// Indicador de dirección en pantalla: flecha, tipo, distancia y coordenadas del destino.
pub fn draw_hud(d: &mut dyn DrawContext, target: &Target, me: [f64; 3], yaw: f32, ticks: f32) {
    let size = d.size();
    let c = target.container.center();
    let dist = target.container.distance_to(me);
    let rel = relative_bearing(yaw, me, c);
    let glow = pulse(ticks);

    let title = format!("{} · {}", target.container.kind.label(), format_distance(dist));
    let coords = format_coords(target.container.pos);
    let vertical = vertical_hint(me[1], c[1]);
    let hint = vertical.clone().unwrap_or_default();
    let text_w = d.text_width(&title).max(d.text_width(&coords) + if hint.is_empty() { 0.0 } else { d.text_width(&hint) + 8.0 });
    let w = (text_w + 44.0).floor();
    let h = 32.0;
    let x = ((size[0] - w) / 2.0).floor();
    let y = 6.0;

    d.fill([x - 1.0, y - 1.0, w + 2.0, h + 2.0], 0xFF_05_06_0A);
    d.fill_gradient([x, y, w, h], 0xE6_1B_1F_2B, 0xE6_10_12_1A);
    d.fill([x, y, 2.0, h], amber(glow));

    // Flecha con un contorno oscuro detrás para que se lea sobre cualquier fondo.
    let centre = [x + 21.0, y + h / 2.0];
    d.quad(arrow(centre, 24.0, rel), 0xFF_05_06_0A);
    d.quad(arrow(centre, 20.0, rel), amber(glow));

    d.text(&title, [x + 38.0, y + 6.0], INK, true);
    d.text(&coords, [x + 38.0, y + 18.0], MUTED, false);
    if !hint.is_empty() {
        let at = x + 38.0 + d.text_width(&coords) + 8.0;
        d.text(&hint, [at, y + 18.0], amber(1.0), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: [f64; 3] = [0.0, 64.0, 0.0];

    #[test]
    fn bearing_is_zero_when_facing_the_target() {
        // yaw 0 mira al sur (+z).
        assert!(relative_bearing(0.0, ORIGIN, [0.0, 64.0, 10.0]).abs() < 1e-3);
        // yaw 180 mira al norte (-z).
        assert!(relative_bearing(180.0, ORIGIN, [0.0, 64.0, -10.0]).abs() < 1e-3);
        // yaw -90 mira al este (+x).
        assert!(relative_bearing(-90.0, ORIGIN, [10.0, 64.0, 0.0]).abs() < 1e-3);
    }

    #[test]
    fn bearing_is_positive_to_the_right_and_negative_to_the_left() {
        // Mirando al sur, el oeste (-x) queda a la derecha y el este (+x) a la izquierda.
        let right = relative_bearing(0.0, ORIGIN, [-10.0, 64.0, 0.0]);
        let left = relative_bearing(0.0, ORIGIN, [10.0, 64.0, 0.0]);
        assert!((right - 90.0).abs() < 1e-3, "{right}");
        assert!((left + 90.0).abs() < 1e-3, "{left}");
        // Justo detrás.
        assert!((relative_bearing(0.0, ORIGIN, [0.0, 64.0, -10.0]).abs() - 180.0).abs() < 1e-3);
    }

    #[test]
    fn bearing_wraps_large_yaw_values() {
        let a = relative_bearing(720.0 + 30.0, ORIGIN, [0.0, 64.0, 10.0]);
        let b = relative_bearing(30.0, ORIGIN, [0.0, 64.0, 10.0]);
        assert!((a - b).abs() < 1e-3, "{a} {b}");
        assert!(a > -180.0 && a <= 180.0);
        assert_eq!(relative_bearing(10.0, ORIGIN, ORIGIN), 0.0, "encima del destino no hay dirección");
    }

    #[test]
    fn arrow_points_up_when_ahead_and_turns_clockwise() {
        let up = arrow([100.0, 100.0], 20.0, 0.0);
        assert!(up[0][1] < 100.0 && (up[0][0] - 100.0).abs() < 1e-3, "la punta va hacia arriba: {up:?}");
        let right = arrow([100.0, 100.0], 20.0, 90.0);
        assert!(right[0][0] > 100.0 && (right[0][1] - 100.0).abs() < 1e-3, "a 90° apunta a la derecha: {right:?}");
        let back = arrow([100.0, 100.0], 20.0, 180.0);
        assert!(back[0][1] > 100.0, "{back:?}");
    }

    #[test]
    fn pulse_stays_in_a_discreet_range() {
        for i in 0..400 {
            let p = pulse(i as f32 * 0.5);
            assert!((0.55 - 1e-4..=1.0 + 1e-4).contains(&p), "{p}");
        }
        assert!((pulse(0.0) - pulse(40.0)).abs() < 1e-3, "un ciclo cada 40 ticks");
    }

    #[test]
    fn amber_keeps_alpha_in_the_top_byte() {
        assert_eq!(amber(1.0), 0xFF_F2_C9_4C);
        assert_eq!(amber(0.0), 0x00_F2_C9_4C);
        assert_eq!(amber(2.0), amber(1.0));
    }

    #[test]
    fn box_has_twelve_edges_each_along_one_axis() {
        let edges = box_edges([0.0, 0.0, 0.0, 2.0, 1.0, 1.0], 0.0);
        assert_eq!(edges.len(), 12);
        for (a, b) in edges {
            let moved = (0..3).filter(|&i| (a[i] - b[i]).abs() > 1e-9).count();
            assert_eq!(moved, 1, "{a:?} → {b:?}");
        }
        let grown = box_edges([0.0, 0.0, 0.0, 1.0, 1.0, 1.0], 0.1);
        assert!(grown.iter().flat_map(|(a, b)| [*a, *b]).all(|p| p.iter().all(|v| (-0.1 - 1e-9..=1.1 + 1e-9).contains(v))));
    }

    #[test]
    fn vertical_hint_ignores_small_differences() {
        assert_eq!(vertical_hint(64.0, 64.4), None);
        assert_eq!(vertical_hint(64.0, 65.0), None);
        assert_eq!(vertical_hint(64.0, 70.0).as_deref(), Some("▲ 6"));
        assert_eq!(vertical_hint(64.0, 60.0).as_deref(), Some("▼ 4"));
    }

    #[test]
    fn distance_and_coordinates_are_readable() {
        assert_eq!(format_distance(3.04), "3.0 m");
        assert_eq!(format_distance(23.6), "24 m");
        assert_eq!(format_coords([-5, 64, 120]), "-5, 64, 120");
    }
}
