//! La física de la atracción, pura: de posiciones y configuración salen velocidades.
//!
//! Aquí no hay nada del juego. El servidor mide distancias, pregunta si hay línea de visión y
//! aplica el resultado; lo que decide cuánto y hacia dónde se mueve un objeto vive en este módulo
//! para poder probarlo.

/// Cerca de esta distancia al objetivo se deja de empujar: el juego recoge por contacto y un
/// objeto que ya está encima no necesita más impulso (evita temblores).
pub const STOP_DISTANCE: f64 = 0.35;

/// Cuánto de la velocidad deseada se mezcla en cada tick. Menos de 1 = el objeto acelera de forma
/// progresiva en vez de salir disparado.
pub const BLEND: f64 = 0.35;

/// Máximo de entidades que se examinan por jugador y tick.
pub const MAX_SCANNED: usize = 256;

/// Cuánto más rápido va un objeto pegado al jugador que uno en el borde del radio (+50 %).
const CLOSE_BOOST: f64 = 0.5;

pub fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// ¿Está el objeto en el radio y fuera de la zona de parada?
pub fn in_pull_range(dist: f64, radius: f64) -> bool {
    dist.is_finite() && dist <= radius && dist > STOP_DISTANCE
}

/// La velocidad de aproximación (bloques por tick): la base en el borde del radio y algo más
/// (hasta +50 %) cuanto más cerca está del jugador.
pub fn approach_speed(dist: f64, radius: f64, base: f64) -> f64 {
    if radius <= 0.0 {
        return base;
    }
    let closeness = 1.0 - (dist / radius).clamp(0.0, 1.0);
    base * (1.0 + CLOSE_BOOST * closeness)
}

/// La velocidad que se quiere: hacia `to`, con la rapidez de `approach_speed` pero sin pasarse de
/// largo (nunca más que la distancia que falta).
pub fn desired_velocity(from: [f64; 3], to: [f64; 3], radius: f64, base: f64) -> [f64; 3] {
    let d = distance(from, to);
    if d <= f64::EPSILON || !d.is_finite() {
        return [0.0; 3];
    }
    let speed = approach_speed(d, radius, base).min(d);
    [
        (to[0] - from[0]) / d * speed,
        (to[1] - from[1]) / d * speed,
        (to[2] - from[2]) / d * speed,
    ]
}

/// Mezcla la velocidad actual con la deseada: aceleración suave.
pub fn blend(current: [f64; 3], desired: [f64; 3]) -> [f64; 3] {
    [
        current[0] + (desired[0] - current[0]) * BLEND,
        current[1] + (desired[1] - current[1]) * BLEND,
        current[2] + (desired[2] - current[2]) * BLEND,
    ]
}

/// La caja que cubre el radio alrededor de `center`.
pub fn bounds(center: [f64; 3], radius: f64) -> ([f64; 3], [f64; 3]) {
    (
        [center[0] - radius, center[1] - radius, center[2] - radius],
        [center[0] + radius, center[1] + radius, center[2] + radius],
    )
}

/// ¿Está activo el imán? En modo automático, siempre que esté en una mano; en manual, si se ha
/// encendido con clic derecho.
pub fn is_active(auto: bool, switched_on: bool) -> bool {
    auto || switched_on
}

/// ¿Puede este jugador atraer este objeto? Un objeto con retardo de recogida (recién soltado o
/// lanzado por un jugador) se deja en paz: ese retardo existe para que no vuelva a la mano al
/// instante. Un objeto reservado a otro jugador tampoco se atrae.
pub fn may_pull_item(pickup_delay: Option<i32>, target: Option<u128>, player: u128) -> bool {
    let ready = pickup_delay.is_some_and(|delay| delay <= 0);
    let mine = target.is_none_or(|t| t == player);
    ready && mine
}

/// Las chispas del cliente: en qué ticks se barre el entorno (cada pocos ticks, para no pesar).
pub fn sparks_this_tick(tick: u64) -> bool {
    tick.is_multiple_of(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: [f64; 3] = [0.0, 0.0, 0.0];

    #[test]
    fn speed_grows_slightly_when_closer() {
        let far = approach_speed(6.0, 6.0, 0.2);
        let mid = approach_speed(3.0, 6.0, 0.2);
        let near = approach_speed(0.5, 6.0, 0.2);
        assert!((far - 0.2).abs() < 1e-12, "en el borde, la velocidad base");
        assert!(far < mid && mid < near, "más cerca, más rápido");
        assert!(near < 0.2 * 1.5 + 1e-12, "pero solo ligeramente (+50 % como mucho)");
    }

    #[test]
    fn speed_is_the_same_curve_for_any_radius() {
        let a = approach_speed(3.0, 6.0, 0.3);
        let b = approach_speed(6.0, 12.0, 0.3);
        assert!((a - b).abs() < 1e-12);
    }

    #[test]
    fn range_respects_radius_and_stop_zone() {
        assert!(in_pull_range(5.9, 6.0));
        assert!(in_pull_range(6.0, 6.0));
        assert!(!in_pull_range(6.01, 6.0));
        assert!(!in_pull_range(0.2, 6.0), "encima del jugador no se empuja");
        assert!(!in_pull_range(f64::NAN, 6.0));
        assert!(!in_pull_range(f64::INFINITY, 12.0));
    }

    #[test]
    fn velocity_points_at_the_target() {
        let v = desired_velocity([4.0, 0.0, 0.0], ORIGIN, 6.0, 0.2);
        assert!(v[0] < 0.0 && v[1].abs() < 1e-12 && v[2].abs() < 1e-12);
        let up = desired_velocity([0.0, -3.0, 0.0], ORIGIN, 6.0, 0.2);
        assert!(up[1] > 0.0, "un objeto por debajo sube hacia el jugador");
    }

    #[test]
    fn velocity_never_overshoots_the_target() {
        // Muy cerca y con velocidad enorme: como mucho recorre lo que falta.
        let v = desired_velocity([0.5, 0.0, 0.0], ORIGIN, 6.0, 1.0);
        assert!(v[0].abs() <= 0.5 + 1e-12);
        assert_eq!(desired_velocity(ORIGIN, ORIGIN, 6.0, 0.2), [0.0; 3]);
    }

    #[test]
    fn velocity_magnitude_matches_the_speed_curve() {
        let from = [3.0, 4.0, 0.0]; // distancia 5
        let v = desired_velocity(from, ORIGIN, 6.0, 0.2);
        let mag = distance(v, ORIGIN);
        assert!((mag - approach_speed(5.0, 6.0, 0.2)).abs() < 1e-12);
    }

    #[test]
    fn blend_is_gradual_not_instant() {
        let desired = [-0.3, 0.0, 0.0];
        let first = blend(ORIGIN, desired);
        assert!(first[0] < 0.0 && first[0] > desired[0], "el primer tick no llega a la deseada");
        let mut v = ORIGIN;
        for _ in 0..40 {
            v = blend(v, desired);
        }
        assert!((v[0] - desired[0]).abs() < 1e-6, "pero converge");
    }

    #[test]
    fn a_far_item_takes_many_ticks_to_arrive() {
        // «No se debe producir una recogida instantánea desde cualquier punto del radio.»
        let target = ORIGIN;
        let mut pos = [6.0, 0.0, 0.0];
        let mut vel = ORIGIN;
        let mut ticks = 0;
        while in_pull_range(distance(pos, target), 6.0) && ticks < 1000 {
            let want = desired_velocity(pos, target, 6.0, 0.2);
            vel = blend(vel, want);
            for i in 0..3 {
                pos[i] += vel[i];
            }
            ticks += 1;
        }
        assert!(ticks >= 15, "llegó en {ticks} ticks: demasiado rápido");
        assert!(ticks < 200, "llegó en {ticks} ticks: demasiado lento");
    }

    #[test]
    fn bounds_cover_the_radius() {
        let (min, max) = bounds([10.0, 64.0, -3.0], 6.0);
        assert_eq!(min, [4.0, 58.0, -9.0]);
        assert_eq!(max, [16.0, 70.0, 3.0]);
    }

    #[test]
    fn activation_rules() {
        assert!(!is_active(false, false), "manual y apagado");
        assert!(is_active(false, true), "manual y encendido");
        assert!(is_active(true, false), "automático: siempre");
        assert!(is_active(true, true));
    }

    #[test]
    fn items_with_delay_or_another_owner_are_left_alone() {
        const ME: u128 = 7;
        assert!(may_pull_item(Some(0), None, ME));
        assert!(may_pull_item(Some(-3), Some(ME), ME));
        assert!(!may_pull_item(Some(10), None, ME), "recién soltado");
        assert!(!may_pull_item(Some(32767), None, ME), "retardo infinito");
        assert!(!may_pull_item(Some(0), Some(8), ME), "reservado a otro jugador");
        assert!(!may_pull_item(None, None, ME), "sin datos del objeto");
    }

    #[test]
    fn sparks_are_throttled() {
        assert_eq!((0..20).filter(|t| sparks_this_tick(*t)).count(), 5);
    }
}
