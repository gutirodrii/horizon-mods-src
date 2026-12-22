//! Perfil de velocidad: aceleración al salir, velocidad constante y frenado al llegar.
//!
//! La cabina avanza de bloque en bloque; este módulo dice cuántos ticks pasan entre un paso y el
//! siguiente. A velocidad constante `speed` (bloques por segundo) son `20 / speed` ticks.

/// Velocidad por defecto, en bloques por segundo.
pub const DEFAULT_SPEED: f64 = 3.0;
/// Velocidad mínima y máxima admitidas por la configuración.
pub const MIN_SPEED: f64 = 1.0;
pub const MAX_SPEED: f64 = 8.0;
/// Bloques que dura la aceleración (y el frenado).
pub const RAMP_BLOCKS: i32 = 2;
/// Fracción de la velocidad máxima al arrancar y al terminar.
const START_FRACTION: f64 = 0.45;
const TICKS_PER_SECOND: f64 = 20.0;

pub fn clamp_speed(speed: f64) -> f64 {
    if speed.is_finite() { speed.clamp(MIN_SPEED, MAX_SPEED) } else { DEFAULT_SPEED }
}

/// Ticks que se tarda en recorrer el bloque `index` (empezando en 0) de un viaje de `total`
/// bloques. Siempre al menos 1.
pub fn step_ticks(speed: f64, index: i32, total: i32) -> u32 {
    let speed = clamp_speed(speed);
    let total = total.max(1);
    let index = index.clamp(0, total - 1);
    // Distancia al extremo más cercano, medida al centro del bloque.
    let edge = (f64::from(index) + 0.5).min(f64::from(total - index) - 0.5);
    let ramp = f64::from(RAMP_BLOCKS);
    let factor = if edge >= ramp { 1.0 } else { START_FRACTION + (1.0 - START_FRACTION) * (edge / ramp) };
    let blocks_per_second = (speed * factor).max(0.1);
    ((TICKS_PER_SECOND / blocks_per_second).round() as u32).max(1)
}

/// Ticks totales de un viaje de `total` bloques.
pub fn trip_ticks(speed: f64, total: i32) -> u32 {
    (0..total.max(0)).map(|i| step_ticks(speed, i, total)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cruising_speed_matches_blocks_per_second() {
        // A 3 bloques/s son unos 7 ticks por bloque en el tramo central.
        assert_eq!(step_ticks(3.0, 10, 21), 7);
        assert_eq!(step_ticks(4.0, 10, 21), 5);
    }

    #[test]
    fn ramps_up_and_down() {
        let total = 12;
        let first = step_ticks(3.0, 0, total);
        let second = step_ticks(3.0, 1, total);
        let mid = step_ticks(3.0, 6, total);
        assert!(first > second && second > mid, "{first} {second} {mid}");
        // Simétrico: el último bloque frena igual que el primero acelera.
        assert_eq!(step_ticks(3.0, total - 1, total), first);
        assert_eq!(step_ticks(3.0, total - 2, total), second);
    }

    #[test]
    fn short_trip_never_reaches_full_speed() {
        let t = (0..2).map(|i| step_ticks(3.0, i, 2)).collect::<Vec<_>>();
        assert!(t.iter().all(|v| *v > 7), "{t:?}");
        assert!(step_ticks(3.0, 0, 1) > 7);
    }

    #[test]
    fn speed_is_clamped() {
        assert_eq!(clamp_speed(f64::NAN), DEFAULT_SPEED);
        assert_eq!(clamp_speed(100.0), MAX_SPEED);
        assert_eq!(clamp_speed(0.0), MIN_SPEED);
        assert!(step_ticks(f64::INFINITY, 5, 20) >= 1);
    }

    #[test]
    fn trip_time_is_close_to_distance_over_speed() {
        // 60 bloques a 3 b/s: unos 20 s = 400 ticks, algo más por rampas.
        let t = trip_ticks(3.0, 60);
        assert!((400..470).contains(&t), "{t}");
        assert_eq!(trip_ticks(3.0, 0), 0);
    }

    #[test]
    fn out_of_range_indices_are_safe() {
        assert!(step_ticks(3.0, -5, 10) >= 1);
        assert!(step_ticks(3.0, 99, 10) >= 1);
        assert!(step_ticks(3.0, 0, 0) >= 1);
    }
}
