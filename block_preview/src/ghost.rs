//! La malla del bloque fantasma, en Rust puro: convierte las caras con textura de un bloque en
//! pequeñas celdas de color (un cuadrado por texel, o por grupo de texels) que luego se dibujan con
//! transparencia. Así el fantasma usa las texturas originales del bloque sin shader propio.
use crate::geom::Dir;

/// Los píxeles RGBA de un sprite cuadrado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    pub edge: u32,
    pub rgba: Vec<u8>,
}

impl Texture {
    /// `None` si el tamaño no es el de un cuadrado RGBA8.
    pub fn new(rgba: Vec<u8>) -> Option<Self> {
        let texels = rgba.len() / 4;
        let edge = (texels as f64).sqrt().round() as usize;
        (rgba.len().is_multiple_of(4) && edge > 0 && edge * edge == texels).then_some(Self {
            edge: edge as u32,
            rgba,
        })
    }

    /// El texel que cubre el punto `(u, v)` del sprite, de 0 a 1.
    pub fn sample(&self, u: f32, v: f32) -> [u8; 4] {
        let e = self.edge as i64;
        let x = ((u * self.edge as f32).floor() as i64).clamp(0, e - 1);
        let y = ((v * self.edge as f32).floor() as i64).clamp(0, e - 1);
        let at = ((y * e + x) * 4) as usize;
        [
            self.rgba[at],
            self.rgba[at + 1],
            self.rgba[at + 2],
            self.rgba[at + 3],
        ]
    }

    /// Un color liso, para los sprites que no se pueden leer.
    pub fn solid(rgb: [u8; 3]) -> Self {
        Self {
            edge: 1,
            rgba: vec![rgb[0], rgb[1], rgb[2], 255],
        }
    }
}

/// Una cara del modelo de un bloque, tal como la da el juego.
#[derive(Clone, Debug)]
pub struct FaceIn<'a> {
    pub side: Dir,
    /// `[a0, b0, a1, b1]`: dónde cae la cara en su lado, de 0 a 1.
    pub rect: [f32; 4],
    /// Cuánto se hunde la cara desde el plano de su lado.
    pub inset: f32,
    /// `[u0, v0, du_u, du_v, dv_u, dv_v]`: cómo se reparte la textura por la cara.
    pub uv: [f32; 6],
    pub texture: &'a Texture,
    /// Color con el que se multiplica la textura (`0xRRGGBB`); blanco si no hay tinte.
    pub tint: u32,
    /// Sus píxeles transparentes se dejan como agujeros (hojas, cristal, flores).
    pub cutout: bool,
}

/// Un cuadrado de color de la malla, con las esquinas en coordenadas del bloque (0 a 1).
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub corners: [[f32; 3]; 4],
    /// Color y opacidad del texel: `[r, g, b, a]`, sin transparencia general del fantasma.
    pub rgba: [u8; 4],
}

/// Las celdas de una cara.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceMesh {
    pub side: Dir,
    /// Coordenada del plano de la cara en el eje de su normal.
    pub plane: f32,
    pub cells: Vec<Cell>,
}

/// Todo el fantasma de un bloque.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub faces: Vec<FaceMesh>,
    /// `[min_x, min_y, min_z, max_x, max_y, max_z]` de lo que ocupa el modelo.
    pub bounds: [f32; 6],
    /// Cuántas celdas hay en total.
    pub cells: usize,
    /// La malla se sacó de la textura de partículas porque el modelo no tiene caras planas.
    pub fallback: bool,
}

/// Cuánto se oscurece cada lado, como el sombreado direccional de los bloques.
pub fn shade(side: Dir) -> f32 {
    match side {
        Dir::Up => 1.0,
        Dir::Down => 0.55,
        Dir::North | Dir::South => 0.8,
        Dir::West | Dir::East => 0.65,
    }
}

/// Los ejes (a, b) de cada lado dentro del bloque: x/z arriba y abajo, x/y norte y sur, z/y oeste y este.
fn axes(side: Dir) -> (usize, usize, usize) {
    match side {
        Dir::Down | Dir::Up => (0, 2, 1),
        Dir::North | Dir::South => (0, 1, 2),
        Dir::West | Dir::East => (2, 1, 0),
    }
}

fn point(side: Dir, plane: f32, a: f32, b: f32) -> [f32; 3] {
    let (ia, ib, ip) = axes(side);
    let mut p = [0.0; 3];
    p[ia] = a;
    p[ib] = b;
    p[ip] = plane;
    p
}

/// Cuánto vale la coordenada del plano de una cara.
pub fn plane_of(side: Dir, inset: f32) -> f32 {
    if side.normal().iter().any(|n| *n > 0) {
        1.0 - inset
    } else {
        inset
    }
}

fn mul(c: u8, f: f32) -> u8 {
    (f32::from(c) * f).round().clamp(0.0, 255.0) as u8
}

/// La malla de una cara con `res` celdas por lado de bloque como mucho (se juntan las vecinas del
/// mismo color).
pub fn face_mesh(face: &FaceIn, res: u32) -> FaceMesh {
    let [a0, b0, a1, b1] = face.rect;
    let (wa, wb) = ((a1 - a0).max(0.0), (b1 - b0).max(0.0));
    let na = ((wa * res as f32).ceil() as u32).max(1);
    let nb = ((wb * res as f32).ceil() as u32).max(1);
    let plane = plane_of(face.side, face.inset);
    let shade = shade(face.side);
    let tint = [
        (face.tint >> 16) as u8,
        (face.tint >> 8) as u8,
        face.tint as u8,
    ];
    let mut cells = Vec::new();
    for j in 0..nb {
        let (cb0, cb1) = (
            b0 + wb * j as f32 / nb as f32,
            b0 + wb * (j + 1) as f32 / nb as f32,
        );
        let mb = (cb0 + cb1) / 2.0;
        // Una tira de la fila: se va ampliando mientras el color no cambie.
        let mut run: Option<(u32, u32, [u8; 4])> = None;
        let flush = |run: &mut Option<(u32, u32, [u8; 4])>, cells: &mut Vec<Cell>| {
            if let Some((from, to, rgba)) = run.take() {
                let (ca0, ca1) = (
                    a0 + wa * from as f32 / na as f32,
                    a0 + wa * to as f32 / na as f32,
                );
                cells.push(Cell {
                    corners: [
                        point(face.side, plane, ca0, cb1),
                        point(face.side, plane, ca0, cb0),
                        point(face.side, plane, ca1, cb0),
                        point(face.side, plane, ca1, cb1),
                    ],
                    rgba,
                });
            }
        };
        for i in 0..na {
            let (ca0, ca1) = (
                a0 + wa * i as f32 / na as f32,
                a0 + wa * (i + 1) as f32 / na as f32,
            );
            let ma = (ca0 + ca1) / 2.0;
            let [u0, v0, du_u, du_v, dv_u, dv_v] = face.uv;
            let u = u0 + ma * du_u + mb * dv_u;
            let v = v0 + ma * du_v + mb * dv_v;
            let [r, g, b, a] = face.texture.sample(u, v);
            if face.cutout && a < 128 {
                flush(&mut run, &mut cells);
                continue;
            }
            let rgba = [
                mul(mul(r, f32::from(tint[0]) / 255.0), shade),
                mul(mul(g, f32::from(tint[1]) / 255.0), shade),
                mul(mul(b, f32::from(tint[2]) / 255.0), shade),
                a,
            ];
            match &mut run {
                Some((_, to, c)) if *c == rgba && *to == i => *to = i + 1,
                _ => {
                    flush(&mut run, &mut cells);
                    run = Some((i, i + 1, rgba));
                }
            }
        }
        flush(&mut run, &mut cells);
    }
    FaceMesh {
        side: face.side,
        plane,
        cells,
    }
}

/// El espacio que ocupan las caras: unión de sus cajas.
pub fn bounds_of(faces: &[FaceIn]) -> Option<[f32; 6]> {
    let mut out: Option<[f32; 6]> = None;
    for f in faces {
        let plane = plane_of(f.side, f.inset);
        let lo = point(f.side, plane, f.rect[0], f.rect[1]);
        let hi = point(f.side, plane, f.rect[2], f.rect[3]);
        let b = [
            lo[0].min(hi[0]),
            lo[1].min(hi[1]),
            lo[2].min(hi[2]),
            lo[0].max(hi[0]),
            lo[1].max(hi[1]),
            lo[2].max(hi[2]),
        ];
        out = Some(match out {
            None => b,
            Some(o) => [
                o[0].min(b[0]),
                o[1].min(b[1]),
                o[2].min(b[2]),
                o[3].max(b[3]),
                o[4].max(b[4]),
                o[5].max(b[5]),
            ],
        });
    }
    out
}

/// Cuántas celdas hará falta como mucho para estas caras a la resolución `res`.
pub fn estimate(faces: &[FaceIn], res: u32) -> usize {
    faces
        .iter()
        .map(|f| {
            let na = (((f.rect[2] - f.rect[0]).max(0.0) * res as f32).ceil() as usize).max(1);
            let nb = (((f.rect[3] - f.rect[1]).max(0.0) * res as f32).ceil() as usize).max(1);
            na * nb
        })
        .sum()
}

/// Las resoluciones que se prueban, de más a menos fina.
pub const RESOLUTIONS: [u32; 5] = [16, 8, 4, 2, 1];

/// Construye la malla con la mejor resolución que quepa en `budget` celdas.
pub fn build(faces: &[FaceIn], budget: usize) -> Option<Mesh> {
    let bounds = bounds_of(faces)?;
    let res = RESOLUTIONS
        .into_iter()
        .find(|r| estimate(faces, *r) <= budget)
        .unwrap_or(1);
    let meshes: Vec<FaceMesh> = faces.iter().map(|f| face_mesh(f, res)).collect();
    let cells = meshes.iter().map(|m| m.cells.len()).sum();
    Some(Mesh {
        faces: meshes,
        bounds,
        cells,
        fallback: false,
    })
}

/// Para un modelo sin caras planas (una flor, una antorcha torcida): dos planos cruzados con la
/// textura de partículas, que es la imagen entera del bloque.
pub fn cross_fallback(texture: &Texture, tint: u32, res: u32) -> Mesh {
    let mut cells = Vec::new();
    let n = res.max(1);
    let tint = [(tint >> 16) as u8, (tint >> 8) as u8, tint as u8];
    for diagonal in 0..2 {
        for j in 0..n {
            for i in 0..n {
                let (a0, a1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
                let (b0, b1) = (j as f32 / n as f32, (j + 1) as f32 / n as f32);
                let [r, g, b, a] = texture.sample((a0 + a1) / 2.0, 1.0 - (b0 + b1) / 2.0);
                if a < 128 {
                    continue;
                }
                let rgba = [
                    mul(r, f32::from(tint[0]) / 255.0),
                    mul(g, f32::from(tint[1]) / 255.0),
                    mul(b, f32::from(tint[2]) / 255.0),
                    a,
                ];
                let at = |t: f32, y: f32| -> [f32; 3] {
                    if diagonal == 0 {
                        [t, y, t]
                    } else {
                        [t, y, 1.0 - t]
                    }
                };
                cells.push(Cell {
                    corners: [at(a0, b1), at(a0, b0), at(a1, b0), at(a1, b1)],
                    rgba,
                });
            }
        }
    }
    let count = cells.len();
    // Las celdas van en una "cara" de tipo `Up` que no se descarta nunca por orientación.
    Mesh {
        faces: vec![FaceMesh {
            side: Dir::Up,
            plane: f32::NAN,
            cells,
        }],
        bounds: [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        cells: count,
        fallback: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checker() -> Texture {
        // 2×2: rojo, verde / azul, transparente.
        Texture::new(vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 9, 9, 9, 0,
        ])
        .unwrap()
    }

    fn face<'a>(side: Dir, rect: [f32; 4], inset: f32, tex: &'a Texture) -> FaceIn<'a> {
        FaceIn {
            side,
            rect,
            inset,
            uv: [0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
            texture: tex,
            tint: 0xFF_FFFF,
            cutout: false,
        }
    }

    #[test]
    fn texture_requires_a_square() {
        assert!(Texture::new(vec![0; 16]).is_some());
        assert!(Texture::new(vec![0; 12]).is_none());
        assert!(Texture::new(vec![0; 15]).is_none());
        assert!(Texture::new(vec![]).is_none());
    }

    #[test]
    fn sampling_picks_the_covering_texel() {
        let t = checker();
        assert_eq!(t.sample(0.1, 0.1), [255, 0, 0, 255]);
        assert_eq!(t.sample(0.9, 0.1), [0, 255, 0, 255]);
        assert_eq!(t.sample(0.1, 0.9), [0, 0, 255, 255]);
        assert_eq!(t.sample(1.0, 1.0)[3], 0);
        assert_eq!(t.sample(-3.0, 7.0), [0, 0, 255, 255]); // fuera del sprite se queda en el borde
    }

    #[test]
    fn plane_follows_the_side() {
        assert_eq!(plane_of(Dir::Up, 0.0), 1.0);
        assert_eq!(plane_of(Dir::Up, 0.5), 0.5);
        assert_eq!(plane_of(Dir::Down, 0.0), 0.0);
        assert_eq!(plane_of(Dir::Down, 0.5), 0.5);
        assert_eq!(plane_of(Dir::East, 0.25), 0.75);
        assert_eq!(plane_of(Dir::North, 0.25), 0.25);
    }

    #[test]
    fn a_flat_colour_face_collapses_to_one_quad_per_row_run() {
        let t = Texture::solid([10, 20, 30]);
        let m = face_mesh(&face(Dir::Up, [0.0, 0.0, 1.0, 1.0], 0.0, &t), 16);
        // Una tira por fila, no 256 celdas.
        assert_eq!(m.cells.len(), 16);
        assert!(
            m.cells
                .iter()
                .all(|c| c.corners.iter().all(|p| p[1] == 1.0))
        );
        let wide = &m.cells[0];
        let xs: Vec<f32> = wide.corners.iter().map(|p| p[0]).collect();
        assert!(xs.iter().cloned().fold(f32::MAX, f32::min) == 0.0);
        assert!(xs.iter().cloned().fold(f32::MIN, f32::max) == 1.0);
    }

    #[test]
    fn cells_are_shaded_by_side() {
        let t = Texture::solid([200, 100, 50]);
        let up = face_mesh(&face(Dir::Up, [0.0, 0.0, 1.0, 1.0], 0.0, &t), 1);
        let down = face_mesh(&face(Dir::Down, [0.0, 0.0, 1.0, 1.0], 0.0, &t), 1);
        assert_eq!(up.cells[0].rgba, [200, 100, 50, 255]);
        assert!(down.cells[0].rgba[0] < up.cells[0].rgba[0]);
    }

    #[test]
    fn tint_multiplies_the_texture() {
        let t = Texture::solid([200, 200, 200]);
        let mut f = face(Dir::Up, [0.0, 0.0, 1.0, 1.0], 0.0, &t);
        f.tint = 0x80_0000;
        let m = face_mesh(&f, 1);
        assert_eq!(m.cells[0].rgba[1], 0);
        assert!(m.cells[0].rgba[0] > 90 && m.cells[0].rgba[0] < 110);
    }

    #[test]
    fn cutout_leaves_holes_and_translucent_keeps_alpha() {
        let t = checker();
        let mut f = face(Dir::Up, [0.0, 0.0, 1.0, 1.0], 0.0, &t);
        f.cutout = true;
        let holes = face_mesh(&f, 2);
        assert_eq!(holes.cells.len(), 3);
        f.cutout = false;
        let all = face_mesh(&f, 2);
        assert_eq!(all.cells.len(), 4);
        assert!(all.cells.iter().any(|c| c.rgba[3] == 0));
    }

    #[test]
    fn partial_face_only_covers_its_rect() {
        let t = Texture::solid([1, 2, 3]);
        let m = face_mesh(&face(Dir::South, [0.0, 0.0, 1.0, 0.5], 0.0, &t), 16);
        assert_eq!(m.cells.len(), 8);
        let max_y = m
            .cells
            .iter()
            .flat_map(|c| c.corners.iter())
            .map(|p| p[1])
            .fold(f32::MIN, f32::max);
        assert_eq!(max_y, 0.5);
        assert!(
            m.cells
                .iter()
                .all(|c| c.corners.iter().all(|p| p[2] == 1.0))
        );
    }

    #[test]
    fn bounds_cover_a_slab_and_a_stair() {
        let t = Texture::solid([0, 0, 0]);
        let slab = [
            face(Dir::Up, [0.0, 0.0, 1.0, 1.0], 0.5, &t),
            face(Dir::Down, [0.0, 0.0, 1.0, 1.0], 0.0, &t),
            face(Dir::North, [0.0, 0.0, 1.0, 0.5], 0.0, &t),
        ];
        assert_eq!(bounds_of(&slab), Some([0.0, 0.0, 0.0, 1.0, 0.5, 1.0]));
        assert_eq!(bounds_of(&[]), None);
    }

    #[test]
    fn budget_lowers_the_resolution() {
        let t = checker();
        let faces: Vec<FaceIn> = Dir::ALL
            .into_iter()
            .map(|d| face(d, [0.0, 0.0, 1.0, 1.0], 0.0, &t))
            .collect();
        assert_eq!(estimate(&faces, 16), 6 * 256);
        let big = build(&faces, 10_000).unwrap();
        let small = build(&faces, 6 * 16).unwrap();
        assert!(small.cells <= 6 * 16, "{}", small.cells);
        assert!(big.cells >= small.cells);
        assert!(build(&[], 100).is_none());
    }

    #[test]
    fn cross_fallback_draws_two_planes() {
        let t = Texture::solid([5, 200, 5]);
        let m = cross_fallback(&t, 0xFF_FFFF, 4);
        assert!(m.fallback);
        assert_eq!(m.cells, 32);
    }
}
