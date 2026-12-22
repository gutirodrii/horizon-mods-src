//! Barra de vida fina sobre los enemigos del desafío (sección 11), dibujada en el cliente.
//! La geometría es pura (sin depender del juego) para poder comprobarla con tests.

/// Distancia máxima, en bloques, a la que se dibuja la barra.
pub const MAX_DISTANCE: f64 = 32.0;
const BG: u32 = 0xB0_10_10_10;

/// Color de la parte llena según la vida restante.
pub fn fill_color(ratio: f32) -> u32 {
    if ratio > 0.5 {
        0xFF_3C_D0_3C
    } else if ratio > 0.25 {
        0xFF_E0_C0_30
    } else {
        0xFF_E0_3A_30
    }
}

/// Un rectángulo de la barra en el espacio del mundo.
#[derive(Clone, Debug, PartialEq)]
pub struct Rect {
    pub corners: [[f64; 3]; 4],
    pub color: u32,
}

/// Datos mínimos de un enemigo para dibujar su barra.
pub struct Subject {
    /// Centro de la base del enemigo.
    pub feet: [f64; 3],
    /// Altura de su caja de colisión.
    pub height: f64,
    /// Anchura de su caja de colisión.
    pub width: f64,
    pub health: f32,
    pub max_health: f32,
}

/// Rectángulos (fondo y relleno) de una barra que mira a la cámara con el vector `right`
/// (horizontal, unitario). Su anchura y grosor escalan con el tamaño del enemigo.
pub fn rects(s: &Subject, right: [f64; 2]) -> Vec<Rect> {
    let ratio = if s.max_health > 0.0 { (s.health / s.max_health).clamp(0.0, 1.0) } else { 0.0 };
    let width = (s.width * 1.3).clamp(0.6, 4.0);
    let thick = (width * 0.09).max(0.05);
    let y = s.feet[1] + s.height + 0.25 + thick;
    let pad = thick * 0.25;
    let at = |u: f64, v: f64| [s.feet[0] + right[0] * u, y + v, s.feet[2] + right[1] * u];
    let quad = |u0: f64, u1: f64, v0: f64, v1: f64, color| Rect { corners: [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)], color };
    let half = width / 2.0;
    let mut out = vec![quad(-half - pad, half + pad, -pad, thick + pad, BG)];
    if ratio > 0.0 {
        out.push(quad(-half, -half + width * f64::from(ratio), 0.0, thick, fill_color(ratio)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject(height: f64, width: f64, hp: f32) -> Subject {
        Subject { feet: [10.0, 64.0, 5.0], height, width, health: hp, max_health: 20.0 }
    }

    #[test]
    fn full_bar_has_background_and_fill() {
        let r = rects(&subject(1.95, 0.6, 20.0), [1.0, 0.0]);
        assert_eq!(r.len(), 2);
        assert_eq!(r[1].color, fill_color(1.0));
    }

    #[test]
    fn empty_bar_has_no_fill_and_half_bar_is_half_wide() {
        assert_eq!(rects(&subject(1.95, 0.6, 0.0), [1.0, 0.0]).len(), 1);
        let r = rects(&subject(1.95, 0.6, 10.0), [1.0, 0.0]);
        let (bg, fill) = (&r[0], &r[1]);
        let fw = fill.corners[1][0] - fill.corners[0][0];
        let full = bg.corners[1][0] - bg.corners[0][0];
        assert!(fw > 0.0 && fw < full);
    }

    #[test]
    fn bar_scales_with_the_size_and_sits_above_the_head() {
        let small = rects(&subject(1.95, 0.6, 20.0), [1.0, 0.0]);
        let boss = rects(&subject(5.85, 1.8, 20.0), [1.0, 0.0]);
        let w = |r: &Vec<Rect>| r[0].corners[1][0] - r[0].corners[0][0];
        assert!(w(&boss) > w(&small));
        assert!(small[0].corners[0][1] > 64.0 + 1.95);
        assert!(boss[0].corners[0][1] > 64.0 + 5.85);
    }

    #[test]
    fn colour_follows_remaining_health() {
        assert_ne!(fill_color(1.0), fill_color(0.4));
        assert_ne!(fill_color(0.4), fill_color(0.1));
    }
}
