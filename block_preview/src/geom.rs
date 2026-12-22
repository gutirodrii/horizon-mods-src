//! Direcciones y utilidades geométricas puras (sin API del juego), para poder probarlas con `cargo test`.
//! Reproducen las de Minecraft: `Direction`, `fromYRot` y `orderedByNearest`.

/// Una de las seis direcciones de bloque.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Dir {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

/// Eje de coordenadas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Dir {
    pub const ALL: [Dir; 6] = [
        Dir::Down,
        Dir::Up,
        Dir::North,
        Dir::South,
        Dir::West,
        Dir::East,
    ];
    /// Las cuatro horizontales, en el sentido de las agujas del reloj visto desde arriba.
    pub const HORIZONTAL: [Dir; 4] = [Dir::North, Dir::East, Dir::South, Dir::West];

    pub const fn normal(self) -> [i32; 3] {
        match self {
            Dir::Down => [0, -1, 0],
            Dir::Up => [0, 1, 0],
            Dir::North => [0, 0, -1],
            Dir::South => [0, 0, 1],
            Dir::West => [-1, 0, 0],
            Dir::East => [1, 0, 0],
        }
    }

    pub const fn opposite(self) -> Dir {
        match self {
            Dir::Down => Dir::Up,
            Dir::Up => Dir::Down,
            Dir::North => Dir::South,
            Dir::South => Dir::North,
            Dir::West => Dir::East,
            Dir::East => Dir::West,
        }
    }

    pub const fn axis(self) -> Axis {
        match self {
            Dir::Down | Dir::Up => Axis::Y,
            Dir::North | Dir::South => Axis::Z,
            Dir::West | Dir::East => Axis::X,
        }
    }

    pub const fn is_horizontal(self) -> bool {
        !matches!(self, Dir::Down | Dir::Up)
    }

    /// Giro de 90° a la derecha visto desde arriba (`getClockWise`); las verticales no cambian.
    pub const fn cw(self) -> Dir {
        match self {
            Dir::North => Dir::East,
            Dir::East => Dir::South,
            Dir::South => Dir::West,
            Dir::West => Dir::North,
            other => other,
        }
    }

    /// Giro de 90° a la izquierda (`getCounterClockWise`).
    pub const fn ccw(self) -> Dir {
        match self {
            Dir::North => Dir::West,
            Dir::West => Dir::South,
            Dir::South => Dir::East,
            Dir::East => Dir::North,
            other => other,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Dir::Down => "down",
            Dir::Up => "up",
            Dir::North => "north",
            Dir::South => "south",
            Dir::West => "west",
            Dir::East => "east",
        }
    }

    pub fn parse(name: &str) -> Option<Dir> {
        Dir::ALL.into_iter().find(|d| d.name() == name)
    }

    pub fn from_normal(n: [i32; 3]) -> Option<Dir> {
        Dir::ALL.into_iter().find(|d| d.normal() == n)
    }

    /// Hacia dónde mira un jugador con ese giro horizontal (`Direction.fromYRot`).
    pub fn from_yaw(yaw: f32) -> Dir {
        match ((yaw / 90.0 + 0.5).floor() as i64).rem_euclid(4) {
            0 => Dir::South,
            1 => Dir::West,
            2 => Dir::North,
            _ => Dir::East,
        }
    }

    pub fn offset(self, pos: [i32; 3]) -> [i32; 3] {
        let n = self.normal();
        [pos[0] + n[0], pos[1] + n[1], pos[2] + n[2]]
    }
}

/// Las seis direcciones por cercanía a la mirada, la más alineada primero
/// (`Direction.orderedByNearest`). `yaw` y `pitch` en grados, como los da el juego.
pub fn ordered_by_nearest(yaw: f32, pitch: f32) -> [Dir; 6] {
    let f = pitch.to_radians();
    let f1 = (-yaw).to_radians();
    let (f2, f3, f4, f5) = (f.sin(), f.cos(), f1.sin(), f1.cos());
    let east = f4 > 0.0;
    let up = f2 < 0.0;
    let south = f5 > 0.0;
    let f6 = if east { f4 } else { -f4 };
    let f7 = if up { -f2 } else { f2 };
    let f8 = if south { f5 } else { -f5 };
    let f9 = f6 * f3;
    let f10 = f8 * f3;
    let d0 = if east { Dir::East } else { Dir::West };
    let d1 = if up { Dir::Up } else { Dir::Down };
    let d2 = if south { Dir::South } else { Dir::North };
    let make = |a: Dir, b: Dir, c: Dir| [a, b, c, c.opposite(), b.opposite(), a.opposite()];
    if f6 > f8 {
        if f7 > f9 {
            make(d1, d0, d2)
        } else if f10 > f7 {
            make(d0, d2, d1)
        } else {
            make(d0, d1, d2)
        }
    } else if f7 > f10 {
        make(d1, d2, d0)
    } else if f9 > f7 {
        make(d2, d0, d1)
    } else {
        make(d2, d1, d0)
    }
}

/// La dirección más cercana a la mirada (`getNearestLookingDirection`).
pub fn nearest_looking(yaw: f32, pitch: f32) -> Dir {
    ordered_by_nearest(yaw, pitch)[0]
}

/// Giro de un cartel o estandarte de pie, de 0 a 15 (`RotationSegment.convertToSegment`).
pub fn rotation_segment(yaw: f32) -> u8 {
    (((yaw + 180.0) * 16.0 / 360.0 + 0.5).floor() as i64).rem_euclid(16) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaw_to_horizontal_direction() {
        // Yaw 0 mira al sur, 90 al oeste, 180 al norte, -90 al este.
        assert_eq!(Dir::from_yaw(0.0), Dir::South);
        assert_eq!(Dir::from_yaw(90.0), Dir::West);
        assert_eq!(Dir::from_yaw(180.0), Dir::North);
        assert_eq!(Dir::from_yaw(-90.0), Dir::East);
        assert_eq!(Dir::from_yaw(44.0), Dir::South);
        assert_eq!(Dir::from_yaw(46.0), Dir::West);
        assert_eq!(Dir::from_yaw(-400.0), Dir::South); // -400° = -40°
        assert_eq!(Dir::from_yaw(-300.0), Dir::West); // -300° = 60°
    }

    #[test]
    fn clockwise_turns() {
        assert_eq!(Dir::North.cw(), Dir::East);
        assert_eq!(Dir::North.ccw(), Dir::West);
        for d in Dir::HORIZONTAL {
            assert_eq!(d.cw().ccw(), d);
            assert_eq!(d.cw().cw(), d.opposite());
        }
        assert_eq!(Dir::Up.cw(), Dir::Up);
    }

    #[test]
    fn nearest_looking_follows_the_gaze() {
        assert_eq!(nearest_looking(0.0, 0.0), Dir::South);
        assert_eq!(nearest_looking(180.0, 0.0), Dir::North);
        assert_eq!(nearest_looking(90.0, 0.0), Dir::West);
        assert_eq!(nearest_looking(0.0, 90.0), Dir::Down);
        assert_eq!(nearest_looking(0.0, -90.0), Dir::Up);
    }

    #[test]
    fn ordered_by_nearest_has_every_direction_once() {
        for yaw in [-170.0, -45.0, 0.0, 33.0, 135.0] {
            for pitch in [-80.0, -20.0, 0.0, 40.0, 85.0] {
                let order = ordered_by_nearest(yaw, pitch);
                for d in Dir::ALL {
                    assert_eq!(
                        order.iter().filter(|x| **x == d).count(),
                        1,
                        "{yaw} {pitch}"
                    );
                }
                assert_eq!(order[5], order[0].opposite());
            }
        }
    }

    #[test]
    fn rotation_segments() {
        assert_eq!(rotation_segment(0.0), 8); // mirando al sur el cartel queda al norte
        assert_eq!(rotation_segment(180.0), 0);
        assert_eq!(rotation_segment(-90.0), 4);
        assert_eq!(rotation_segment(90.0), 12);
    }

    #[test]
    fn parse_names() {
        for d in Dir::ALL {
            assert_eq!(Dir::parse(d.name()), Some(d));
            assert_eq!(Dir::from_normal(d.normal()), Some(d));
        }
        assert_eq!(Dir::parse("up_left"), None);
    }
}
