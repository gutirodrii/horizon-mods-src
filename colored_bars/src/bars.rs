//! Qué icono va en cada hueco y de qué color (puro). Cada barra tiene 10 iconos de 2 puntos: al
//! llenarse, los puntos siguientes se pintan encima desde la izquierda con el color que toca.

/// Los puntos que caben en una barra.
pub const FULL: i32 = 20;
/// Lo que ocupa la mitad izquierda de un icono de 9.
pub const HALF_WIDTH: i32 = 5;

/// Colores de la armadura a partir de la segunda vuelta; la primera es la blanca del juego.
const ARMOR: [u32; 7] = [0xFFFFD23F, 0xFF3FE0E0, 0xFFD25CFF, 0xFFFF5A4A, 0xFF6CE04A, 0xFF4F7BFF, 0xFFFF9A2E];
/// Colores de los corazones a partir de la segunda vuelta; la primera es la roja del juego. Sin
/// amarillo, que es el de la absorción.
const HEALTH: [u32; 7] = [0xFFFF9A2E, 0xFF5BE04A, 0xFF3FE0E0, 0xFF4F7BFF, 0xFFB45CFF, 0xFFFF7AD0, 0xFFFFFFFF];

/// El color de la vuelta `lap` (0 = la del juego, sin teñir).
fn color(palette: &[u32; 7], lap: i32) -> Option<u32> {
    (lap > 0).then(|| palette[(lap - 1) as usize % palette.len()])
}

pub fn armor_color(lap: i32) -> Option<u32> {
    color(&ARMOR, lap)
}

pub fn health_color(lap: i32) -> Option<u32> {
    color(&HEALTH, lap)
}

/// Un icono: entero o solo su mitad izquierda, de la vuelta `lap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon {
    pub lap: i32,
    pub half: bool,
}

/// Lo que se pinta en el hueco `slot` (0-9) con `points`: primero el fondo, luego lo de encima.
pub fn icons(points: i32, slot: i32) -> [Option<Icon>; 2] {
    if points <= 0 {
        return [None, None];
    }
    let lap = (points - 1) / FULL;
    let rest = points - lap * FULL;
    let under = (lap > 0).then_some(Icon { lap: lap - 1, half: false });
    let top = match rest - slot * 2 {
        ..=0 => None,
        1 => Some(Icon { lap, half: true }),
        _ => Some(Icon { lap, half: false }),
    };
    [if top.is_some_and(|t| !t.half) { None } else { under }, top]
}

/// Los puntos de la barra de armadura. Dureza y Protección (la suma de niveles de lo puesto) también
/// quitan daño, y con netherite completa y Protección VIII en todo dan justo cuatro vueltas:
/// 20 + 12 + 32 × 1,5 = 80.
pub fn armor_points(armor: i32, toughness: f64, protection: u32) -> i32 {
    let extra = toughness.max(0.0) + f64::from(protection) * 1.5;
    armor.max(0).saturating_add(extra.floor() as i32)
}

/// `java.util.Random` con la semilla de la interfaz: los mismos temblores que el juego.
pub struct Shake(u64);

impl Shake {
    const MASK: u64 = (1 << 48) - 1;

    pub fn new(tick: i32) -> Self {
        let seed = i64::from(tick.wrapping_mul(312_871)) as u64;
        Self((seed ^ 0x5DEE_CE66D) & Self::MASK)
    }

    /// `nextInt(bound)`, para `bound` pequeño.
    pub fn next(&mut self, bound: i32) -> i32 {
        self.0 = self.0.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB) & Self::MASK;
        let bits = (self.0 >> 17) as i64;
        if bound & (bound - 1) == 0 { ((i64::from(bound) * bits) >> 31) as i32 } else { (bits % i64::from(bound)) as i32 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full(lap: i32) -> Option<Icon> {
        Some(Icon { lap, half: false })
    }

    #[test]
    fn the_first_lap_is_the_games() {
        assert_eq!(icons(0, 0), [None, None]);
        assert_eq!(icons(5, 1), [None, full(0)]);
        assert_eq!(icons(5, 2), [None, Some(Icon { lap: 0, half: true })]);
        assert_eq!(icons(5, 3), [None, None]);
        assert_eq!(icons(20, 9), [None, full(0)]);
        assert_eq!((armor_color(0), health_color(0)), (None, None));
    }

    #[test]
    fn past_full_the_next_color_covers_from_the_left() {
        assert_eq!(icons(23, 0), [None, full(1)]);
        assert_eq!(icons(23, 1), [full(0), Some(Icon { lap: 1, half: true })]);
        assert_eq!(icons(23, 2), [full(0), None]);
        assert_eq!(icons(40, 9), [None, full(1)]);
        assert_eq!(icons(41, 9), [full(1), None]);
    }

    #[test]
    fn full_netherite_with_top_protection_fills_the_fourth_lap() {
        assert_eq!(armor_points(20, 12.0, 0), 32);
        assert_eq!(armor_points(20, 12.0, 16), 56);
        assert_eq!(armor_points(20, 12.0, 32), 80);
        assert_eq!(icons(80, 9), [None, full(3)]);
        // Sin nada extra, la del juego.
        assert_eq!(armor_points(15, 0.0, 0), 15);
    }

    #[test]
    fn colors_never_run_out() {
        for lap in 1..200 {
            assert!(armor_color(lap).is_some() && health_color(lap).is_some());
        }
        assert_ne!(armor_color(7), armor_color(8));
    }

    #[test]
    fn the_shake_is_javas_random() {
        // new Random(0): nextInt(10) da 0, 8, 9.
        let mut random = Shake::new(0);
        assert_eq!([random.next(10), random.next(10), random.next(10)], [0, 8, 9]);
    }
}
