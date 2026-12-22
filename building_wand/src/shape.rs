//! Las formas de la varita: de dos puntos y un modo salen las posiciones que se construirían.
//! Todo es puro (sin juego) y tiene tests.

/// Una posición de bloque.
pub type Pos = [i32; 3];

/// Posiciones que una forma puede tener como mucho antes de rechazarla sin enumerarla.
pub const MAX_SHAPE: u64 = 50_000;

/// Los cuatro modos de construcción.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Línea recta entre dos posiciones.
    #[default]
    Line,
    /// Pared rectangular vertical entre dos esquinas.
    Wall,
    /// Suelo rectangular horizontal a la altura del primer punto.
    Floor,
    /// Volumen relleno entre dos esquinas.
    Cube,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Line, Mode::Wall, Mode::Floor, Mode::Cube];

    /// Código estable para la red y los ajustes.
    pub fn code(self) -> i32 {
        match self {
            Mode::Line => 0,
            Mode::Wall => 1,
            Mode::Floor => 2,
            Mode::Cube => 3,
        }
    }

    pub fn from_code(code: i32) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.code() == code)
    }

    /// Clave de traducción: `building_wand.mode.<key>`.
    pub fn key(self) -> &'static str {
        match self {
            Mode::Line => "line",
            Mode::Wall => "wall",
            Mode::Floor => "floor",
            Mode::Cube => "cube",
        }
    }

    /// El modo siguiente (da la vuelta), para ciclar con una tecla o un botón.
    pub fn next(self) -> Mode {
        Mode::ALL[(self.code() as usize + 1) % Mode::ALL.len()]
    }
}

/// Eje perpendicular a una pared: la pared vive a una coordenada fija de ese eje.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Plane {
    /// Pared en un plano X constante (se extiende por Z e Y).
    X,
    /// Pared en un plano Z constante (se extiende por X e Y).
    #[default]
    Z,
}

impl Plane {
    pub fn code(self) -> i32 {
        match self {
            Plane::X => 0,
            Plane::Z => 1,
        }
    }

    pub fn from_code(code: i32) -> Plane {
        if code == 0 { Plane::X } else { Plane::Z }
    }

    /// El plano de una pared según hacia dónde mira el jugador: la pared queda de cara a él.
    /// `yaw` es el de Minecraft (0 = sur, +Z; 90 = oeste, −X).
    pub fn from_yaw(yaw: f32) -> Plane {
        let rad = yaw.to_radians();
        let (dx, dz) = (-rad.sin(), rad.cos());
        if dz.abs() >= dx.abs() {
            Plane::Z
        } else {
            Plane::X
        }
    }
}

/// Dos puntos, un modo y (para la pared) el plano.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub mode: Mode,
    pub a: Pos,
    pub b: Pos,
    pub plane: Plane,
}

fn span(a: i32, b: i32) -> u64 {
    (i64::from(a) - i64::from(b)).unsigned_abs() + 1
}

impl Shape {
    pub fn new(mode: Mode, a: Pos, b: Pos, plane: Plane) -> Self {
        Self {
            mode,
            a,
            b,
            plane,
        }
    }

    /// Los ejes (0 = X, 1 = Y, 2 = Z) por los que la forma tiene extensión.
    pub fn axes(&self) -> Vec<usize> {
        match self.mode {
            Mode::Line => vec![self.dominant_axis()],
            Mode::Floor => vec![0, 2],
            Mode::Wall => match self.plane {
                Plane::Z => vec![0, 1],
                Plane::X => vec![2, 1],
            },
            Mode::Cube => vec![0, 1, 2],
        }
    }

    /// El eje por el que más se separan los puntos (el de una línea).
    fn dominant_axis(&self) -> usize {
        let d = [
            span(self.a[0], self.b[0]),
            span(self.a[1], self.b[1]),
            span(self.a[2], self.b[2]),
        ];
        (0..3).max_by_key(|&i| (d[i], 3 - i)).unwrap_or(0)
    }

    /// Cuántas posiciones tiene la forma, sin enumerarlas.
    pub fn len(&self) -> u64 {
        let [sx, sy, sz] = [
            span(self.a[0], self.b[0]),
            span(self.a[1], self.b[1]),
            span(self.a[2], self.b[2]),
        ];
        match self.mode {
            Mode::Line => sx.max(sy).max(sz),
            Mode::Floor => sx.saturating_mul(sz),
            Mode::Wall => match self.plane {
                Plane::Z => sx.saturating_mul(sy),
                Plane::X => sz.saturating_mul(sy),
            },
            Mode::Cube => sx.saturating_mul(sy).saturating_mul(sz),
        }
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Cuántos bloques mide la forma por cada eje que usa, en el orden de [`Shape::axes`].
    pub fn dims(&self) -> Vec<u32> {
        self.axes()
            .into_iter()
            .map(|i| span(self.a[i], self.b[i]).min(u64::from(u32::MAX)) as u32)
            .collect()
    }

    /// Cambia en `delta` bloques la medida por el eje `axis` (de `axes()`), sin cambiar el sentido
    /// en que se extiende desde el primer punto. La medida no baja de 1 ni pasa de `max`.
    pub fn resized(&self, axis: usize, delta: i32, max: u32) -> Shape {
        let mut out = *self;
        let Some(&i) = self.axes().get(axis) else {
            return out;
        };
        let extent = span(self.a[i], self.b[i]).min(u64::from(u32::MAX)) as i64;
        let next = (extent + i64::from(delta)).clamp(1, i64::from(max.max(1)));
        let dir = if self.b[i] >= self.a[i] { 1 } else { -1 };
        out.b[i] = (i64::from(self.a[i]) + dir * (next - 1)) as i32;
        out
    }

    /// Todas las posiciones de la forma, en un orden fijo.
    pub fn positions(&self) -> Vec<Pos> {
        if self.len() > MAX_SHAPE {
            return Vec::new();
        }
        let (a, b) = (self.a, self.b);
        let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
        let hi = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
        let mut out = Vec::with_capacity(self.len() as usize);
        match self.mode {
            Mode::Line => {
                let d = [
                    i64::from(b[0]) - i64::from(a[0]),
                    i64::from(b[1]) - i64::from(a[1]),
                    i64::from(b[2]) - i64::from(a[2]),
                ];
                let n = d.iter().map(|v| v.abs()).max().unwrap_or(0);
                for i in 0..=n {
                    let at = |k: usize| -> i32 {
                        if n == 0 {
                            return a[k];
                        }
                        (i64::from(a[k]) + (2 * d[k] * i + n).div_euclid(2 * n)) as i32
                    };
                    out.push([at(0), at(1), at(2)]);
                }
            }
            Mode::Floor => {
                for x in lo[0]..=hi[0] {
                    for z in lo[2]..=hi[2] {
                        out.push([x, a[1], z]);
                    }
                }
            }
            Mode::Wall => match self.plane {
                Plane::Z => {
                    for y in lo[1]..=hi[1] {
                        for x in lo[0]..=hi[0] {
                            out.push([x, y, a[2]]);
                        }
                    }
                }
                Plane::X => {
                    for y in lo[1]..=hi[1] {
                        for z in lo[2]..=hi[2] {
                            out.push([a[0], y, z]);
                        }
                    }
                }
            },
            Mode::Cube => {
                for y in lo[1]..=hi[1] {
                    for x in lo[0]..=hi[0] {
                        for z in lo[2]..=hi[2] {
                            out.push([x, y, z]);
                        }
                    }
                }
            }
        }
        out
    }
}

/// Dónde se pone un punto al hacer clic en `clicked` por la cara `face`: junto a esa cara (donde
/// iría un bloque) o, con «reemplazar», el propio bloque.
pub fn target_of_click(clicked: Pos, face: [i32; 3], replace: bool) -> Pos {
    if replace {
        clicked
    } else {
        [
            clicked[0] + face[0],
            clicked[1] + face[1],
            clicked[2] + face[2],
        ]
    }
}

/// Distancia al cuadrado entre dos posiciones de bloque.
pub fn dist2(a: Pos, b: Pos) -> i64 {
    (0..3)
        .map(|i| {
            let d = i64::from(a[i]) - i64::from(b[i]);
            d * d
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(mode: Mode, a: Pos, b: Pos) -> Shape {
        Shape::new(mode, a, b, Plane::Z)
    }

    #[test]
    fn line_goes_from_a_to_b() {
        let s = shape(Mode::Line, [0, 0, 0], [5, 0, 0]);
        let p = s.positions();
        assert_eq!(p.len(), 6);
        assert_eq!(p[0], [0, 0, 0]);
        assert_eq!(p[5], [5, 0, 0]);
        assert_eq!(s.len(), 6);
    }

    #[test]
    fn line_works_backwards_and_diagonally() {
        let s = shape(Mode::Line, [4, 70, -3], [-2, 64, -3]);
        let p = s.positions();
        assert_eq!(p.len(), 7);
        assert_eq!(p[0], [4, 70, -3]);
        assert_eq!(*p.last().unwrap(), [-2, 64, -3]);
        // Cada paso avanza como mucho un bloque por eje.
        for w in p.windows(2) {
            for k in 0..3 {
                assert!((w[1][k] - w[0][k]).abs() <= 1);
            }
        }
    }

    #[test]
    fn line_of_one_point() {
        let s = shape(Mode::Line, [3, 3, 3], [3, 3, 3]);
        assert_eq!(s.positions(), vec![[3, 3, 3]]);
    }

    #[test]
    fn floor_is_flat_at_the_height_of_the_first_point() {
        let s = shape(Mode::Floor, [0, 64, 0], [3, 90, 2]);
        let p = s.positions();
        assert_eq!(p.len(), 12);
        assert!(p.iter().all(|q| q[1] == 64));
        assert_eq!(s.len(), 12);
    }

    #[test]
    fn wall_follows_the_plane() {
        let z = Shape::new(Mode::Wall, [0, 10, 5], [3, 12, 9], Plane::Z);
        let pz = z.positions();
        assert_eq!(pz.len(), 12);
        assert!(pz.iter().all(|q| q[2] == 5));
        let x = Shape::new(Mode::Wall, [0, 10, 5], [3, 12, 9], Plane::X);
        let px = x.positions();
        assert_eq!(px.len(), 15);
        assert!(px.iter().all(|q| q[0] == 0));
    }

    #[test]
    fn cube_fills_the_volume() {
        let s = shape(Mode::Cube, [1, 1, 1], [-1, 2, 0]);
        let p = s.positions();
        assert_eq!(p.len(), 12);
        let mut sorted = p.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 12, "sin repetidos");
        assert_eq!(s.len(), 12);
    }

    #[test]
    fn huge_shapes_are_refused_without_enumerating() {
        let s = shape(Mode::Cube, [0, 0, 0], [1000, 1000, 1000]);
        assert!(s.len() > MAX_SHAPE);
        assert!(s.positions().is_empty());
        // Y el recuento no se desborda con extremos del rango.
        let e = shape(Mode::Cube, [i32::MIN, i32::MIN, i32::MIN], [i32::MAX; 3]);
        assert!(e.len() > MAX_SHAPE);
    }

    #[test]
    fn plane_from_yaw_faces_the_player() {
        assert_eq!(Plane::from_yaw(0.0), Plane::Z); // mira al sur
        assert_eq!(Plane::from_yaw(180.0), Plane::Z); // al norte
        assert_eq!(Plane::from_yaw(90.0), Plane::X); // al oeste
        assert_eq!(Plane::from_yaw(-90.0), Plane::X); // al este
    }

    #[test]
    fn dims_and_resize_keep_the_direction() {
        let s = shape(Mode::Cube, [10, 5, 10], [7, 8, 10]);
        assert_eq!(s.dims(), vec![4, 4, 1]);
        let r = s.resized(0, 2, 64);
        assert_eq!(r.b, [5, 8, 10], "crece hacia donde ya iba (−X)");
        assert_eq!(r.dims(), vec![6, 4, 1]);
        let min = s.resized(1, -10, 64);
        assert_eq!(min.dims()[1], 1);
        let max = s.resized(2, 500, 20);
        assert_eq!(max.dims()[2], 20);
    }

    #[test]
    fn resize_ignores_unknown_axes() {
        let s = shape(Mode::Floor, [0, 0, 0], [1, 1, 1]);
        assert_eq!(s.axes(), vec![0, 2]);
        assert_eq!(s.resized(2, 1, 64), s);
    }

    #[test]
    fn line_length_resizes_along_the_dominant_axis() {
        let s = shape(Mode::Line, [0, 0, 0], [1, 6, 0]);
        assert_eq!(s.axes(), vec![1]);
        let r = s.resized(0, 1, 64);
        assert_eq!(r.b, [1, 7, 0]);
    }

    #[test]
    fn click_target_is_next_to_the_face_unless_replacing() {
        assert_eq!(target_of_click([2, 63, 2], [0, 1, 0], false), [2, 64, 2]);
        assert_eq!(target_of_click([2, 63, 2], [0, 1, 0], true), [2, 63, 2]);
        assert_eq!(target_of_click([2, 63, 2], [-1, 0, 0], false), [1, 63, 2]);
    }

    #[test]
    fn modes_round_trip_through_their_codes() {
        for m in Mode::ALL {
            assert_eq!(Mode::from_code(m.code()), Some(m));
        }
        assert_eq!(Mode::from_code(9), None);
        assert_eq!(Mode::Cube.next(), Mode::Line);
        for p in [Plane::X, Plane::Z] {
            assert_eq!(Plane::from_code(p.code()), p);
        }
    }
}
