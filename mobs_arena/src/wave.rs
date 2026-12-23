//! Plan de una oleada: cuántos enemigos, cuántos especiales y por qué lados aparecen (sección 3 y 6.2).

use crate::config::{self, CreatureSpec, Special};

/// Puntos de aparición del día, uno por lado (`x`, `z`), alejados del centro y de los muros.
pub fn spawn_points(day: u8) -> Vec<[f64; 2]> {
    match day {
        1 => vec![[0.0, -19.0]],
        2 => vec![[0.0, -20.0], [0.0, 20.0]],
        // Un punto por lado del triángulo, a 4,5 bloques del muro.
        3 => {
            let inr = 64.0 / (2.0 * 3f64.sqrt()) - 4.5;
            [-90.0f64, 30.0, 150.0]
                .iter()
                .map(|a| [a.to_radians().cos() * inr, a.to_radians().sin() * inr])
                .collect()
        }
        4 => vec![[0.0, -44.0], [44.0, 0.0], [0.0, 44.0], [-44.0, 0.0]],
        _ => vec![[0.0, -50.0]],
    }
}

/// Aparición de un lado: punto, enemigos totales y cuántos de ellos son especiales (bebés o venenosos).
#[derive(Clone, Debug, PartialEq)]
pub struct SidePlan {
    pub point: [f64; 2],
    pub total: u32,
    pub special: u32,
}

/// Reparte la oleada del día entre sus lados; los especiales forman parte del total.
pub fn plan(spec: &CreatureSpec, day: u8) -> Vec<SidePlan> {
    let total = spec.enemy_count(day);
    let special = if spec.special == Special::None { 0 } else { config::special_count(total, day) };
    let points = spawn_points(day);
    let sides = if day >= config::DAYS { 1 } else { config::spawn_sides(day) };
    let totals = config::split_among_sides(total, sides);
    let special_split = config::split_among_sides(special, sides);
    points
        .into_iter()
        .zip(totals.into_iter().zip(special_split))
        .map(|(point, (total, special))| SidePlan { point, total, special: special.min(total) })
        .collect()
}

/// Bloques que el grupo de arañas se acerca al centro: su cuadrícula es más ancha y, sin esto, la
/// última fila aparecería dentro del muro y se asfixiaría.
const SPIDER_INSET: f64 = 1.0;

/// Sitio (`x`, `z`) del enemigo número `index` del frente `point`: una cuadrícula de 5x5 alrededor.
pub fn spot(point: [f64; 2], index: u32, spider: bool) -> [f64; 2] {
    let (gap, inset) = if spider { (1.4, SPIDER_INSET) } else { (1.0, 0.0) };
    let k = 1.0 - inset / point[0].hypot(point[1]).max(1.0);
    [point[0] * k + (f64::from(index % 5) - 2.0) * gap, point[1] * k + (f64::from((index / 5) % 5) - 2.0) * gap]
}

/// Barra de vida de `width` casillas: (llenas, vacías).
pub fn bar_cells(health: f32, max: f32, width: usize) -> (usize, usize) {
    let ratio = if max > 0.0 { (health / max).clamp(0.0, 1.0) } else { 0.0 };
    let filled = if health > 0.0 { ((ratio * width as f32).ceil() as usize).clamp(1, width) } else { 0 };
    (filled, width - filled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena;

    #[test]
    fn plans_keep_the_totals() {
        for spec in [config::ZOMBIE, config::SKELETON, config::SPIDER] {
            for day in 1..=5u8 {
                let plan = plan(&spec, day);
                let total: u32 = plan.iter().map(|s| s.total).sum();
                let special: u32 = plan.iter().map(|s| s.special).sum();
                assert_eq!(total, spec.enemy_count(day));
                let expected = if spec.special == Special::None { 0 } else { config::special_count(total, day) };
                assert_eq!(special, expected);
                assert_eq!(plan.len(), config::spawn_sides(day) as usize);
            }
        }
    }

    #[test]
    fn spawn_points_are_inside_and_away_from_walls() {
        for day in 1..=5u8 {
            for [x, z] in spawn_points(day) {
                let (xi, zi) = (x.floor() as i32, z.floor() as i32);
                assert!(arena::inside(day, xi, zi), "día {day} ({x},{z}) fuera");
                for dx in -2..=2 {
                    for dz in -2..=2 {
                        assert!(!arena::is_edge(day, xi + dx, zi + dz), "día {day} ({x},{z}) pegado al muro");
                    }
                }
            }
        }
    }

    #[test]
    fn health_bar() {
        assert_eq!(bar_cells(20.0, 20.0, 10), (10, 0));
        assert_eq!(bar_cells(10.0, 20.0, 10), (5, 5));
        assert_eq!(bar_cells(0.5, 20.0, 10), (1, 9));
        assert_eq!(bar_cells(0.0, 20.0, 10), (0, 10));
    }
}
