//! Salto de la Araña colosal: a dónde cae, por dónde vuela y qué telarañas deja. Funciones puras;
//! `lib.rs` mueve al jefe y coloca los bloques.

/// Ticks de aviso, con la marca en el suelo, antes de saltar.
pub const WINDUP: u32 = 30;
/// Ticks que dura el vuelo.
pub const FLIGHT: u32 = 22;
/// Ticks que el jefe queda quieto al caer: el hueco para salir de la seda.
pub const STUN: u32 = 30;
/// Alcance máximo de un salto, en bloques.
pub const RANGE: f64 = 44.0;
/// Radio del impacto, el mismo que dibuja la marca, y su daño.
pub const RADIUS: f64 = 4.5;
pub const DAMAGE: f32 = 8.0;
/// Ticks que duran las telarañas del impacto.
pub const WEB_TICKS: u32 = 100;
/// Distancia a los ejes a la que puede caer: fuera de los muros, con sitio para su cuerpo.
const LIMIT: f64 = 75.0;

/// Punto en el que caerá: donde está el jugador, sin pasar del alcance ni meterse en el muro.
pub fn landing(boss: [f64; 3], player: [f64; 3], ground: f64) -> [f64; 3] {
    let (dx, dz) = (player[0] - boss[0], player[2] - boss[2]);
    let dist = (dx * dx + dz * dz).sqrt();
    let k = if dist > RANGE { RANGE / dist } else { 1.0 };
    [(boss[0] + dx * k).clamp(-LIMIT, LIMIT), ground, (boss[2] + dz * k).clamp(-LIMIT, LIMIT)]
}

/// Un salto en curso.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leap {
    pub from: [f64; 3],
    pub to: [f64; 3],
    /// Tick de la partida en el que despegó.
    pub start: u32,
}

impl Leap {
    /// Posición tras `t` ticks de vuelo: recta en horizontal y parábola en altura.
    pub fn at(&self, t: u32) -> [f64; 3] {
        let k = f64::from(t.min(FLIGHT)) / f64::from(FLIGHT);
        let (dx, dz) = (self.to[0] - self.from[0], self.to[2] - self.from[2]);
        let height = 5.0 + (dx * dx + dz * dz).sqrt() * 0.15;
        let y = self.from[1] + (self.to[1] - self.from[1]) * k + height * 4.0 * k * (1.0 - k);
        [self.from[0] + dx * k, y, self.from[2] + dz * k]
    }

    /// Velocidad que lleva al jefe desde `pos` a donde debe estar en el tick siguiente a `t`.
    pub fn velocity(&self, pos: [f64; 3], t: u32) -> [f64; 3] {
        let next = self.at(t + 1);
        std::array::from_fn(|i| (next[i] - pos[i]).clamp(-3.5, 3.5))
    }
}

/// Puntos de la marca del suelo: el círculo del impacto.
pub fn ring(center: [f64; 3]) -> impl Iterator<Item = [f64; 3]> {
    const POINTS: u32 = 36;
    (0..POINTS).map(move |i| {
        let a = f64::from(i) / f64::from(POINTS) * std::f64::consts::TAU;
        [center[0] + a.cos() * RADIUS, center[1] + 0.1, center[2] + a.sin() * RADIUS]
    })
}

/// ¿Alcanza el impacto en `center` a quien está en `pos`?
pub fn hits(center: [f64; 3], pos: [f64; 3]) -> bool {
    let (dx, dz) = (pos[0] - center[0], pos[2] - center[2]);
    dx * dx + dz * dz <= RADIUS * RADIUS && (pos[1] - center[1]).abs() < 3.0
}

/// Celdas (`x`, `z`) en las que el impacto deja telaraña: una de cada tres del círculo.
pub fn web_cells(center: [f64; 3], seed: u32) -> Vec<[i32; 2]> {
    let (cx, cz) = (center[0].floor() as i32, center[2].floor() as i32);
    let r = RADIUS as i32;
    let mut out = Vec::new();
    for dx in -r..=r {
        for dz in -r..=r {
            if dx * dx + dz * dz <= r * r && (dx * 2 + dz + (seed % 3) as i32).rem_euclid(3) == 0 {
                out.push([cx + dx, cz + dz]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAP: Leap = Leap { from: [0.0, 64.0, -50.0], to: [10.0, 64.0, -20.0], start: 0 };

    #[test]
    fn flight_starts_and_ends_where_it_should() {
        assert_eq!(LEAP.at(0), LEAP.from);
        let end = LEAP.at(FLIGHT);
        assert!((0..3).all(|i| (end[i] - LEAP.to[i]).abs() < 1e-9));
        let top = LEAP.at(FLIGHT / 2)[1];
        assert!(top > 68.0 && top < 64.0 + 38.0, "altura {top}");
    }

    #[test]
    fn following_the_velocity_reaches_the_mark_even_at_full_range() {
        let boss = [0.0, 64.0, -50.0];
        let leap = Leap { from: boss, to: landing(boss, [40.0, 64.0, 70.0], 64.0), start: 0 };
        let mut pos = boss;
        for t in 0..FLIGHT {
            let v = leap.velocity(pos, t);
            pos = std::array::from_fn(|i| pos[i] + v[i]);
        }
        assert!((0..3).all(|i| (pos[i] - leap.to[i]).abs() < 1e-6), "{pos:?}");
    }

    #[test]
    fn landing_respects_the_range_and_the_walls() {
        let near = landing([0.0, 64.0, 0.0], [10.0, 66.0, 5.0], 64.0);
        assert_eq!(near, [10.0, 64.0, 5.0]);
        let far = landing([0.0, 64.0, 0.0], [0.0, 64.0, 79.0], 64.0);
        assert!((far[2] - RANGE).abs() < 1e-9);
        assert_eq!(landing([70.0, 64.0, 0.0], [79.5, 64.0, 0.0], 64.0)[0], LIMIT);
    }

    #[test]
    fn the_mark_is_the_area_that_hurts() {
        let c = [3.0, 64.0, 3.0];
        for p in ring(c) {
            let towards = |k: f64| [c[0] + (p[0] - c[0]) * k, 64.0, c[2] + (p[2] - c[2]) * k];
            assert!(hits(c, towards(0.98)) && !hits(c, towards(1.05)));
        }
    }

    #[test]
    fn webs_leave_gaps_to_walk_out() {
        for seed in 0..3 {
            let cells = web_cells([0.5, 64.0, 0.5], seed);
            assert!((12..=22).contains(&cells.len()), "{}", cells.len());
        }
    }

    /// Dar tiempo a salir: andando (4,3 bloques/s) durante el aviso y el vuelo se escapa del círculo.
    #[test]
    fn it_can_be_dodged_on_foot() {
        let seconds = f64::from(WINDUP + FLIGHT) / 20.0;
        assert!(seconds * 4.3 > RADIUS * 1.5);
    }
}
