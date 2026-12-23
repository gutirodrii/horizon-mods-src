//! Lee un chunk visto desde arriba. En dimensiones con techo (el Nether) se mira el suelo de la primera
//! cueva por debajo de él: siempre el mismo, esté donde esté el jugador. El juego entra por `Source`.
use crate::blocks::{Kind, Look};
use crate::colors;
use crate::region::{ChunkScan, VOID};
use std::collections::HashMap;

/// Límites de la dimensión.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub min_y: i32,
    /// Primera Y por encima de lo que hay que mirar: en el Nether, del techo.
    pub max_y: i32,
    pub ceiling: bool,
}

/// Hueco mínimo para que cuente como cueva bajo un techo.
const GAP: i32 = 4;
/// Lado de las celdas que comparten tinte de bioma.
const TINT_CELL: i32 = 4;

pub trait Source {
    /// Por cada columna del chunk (`x + z * 16`): primera Y libre, bloque de debajo y bioma. `None` si el
    /// chunk no está.
    fn surface(&mut self, chunk: (i32, i32)) -> Option<Vec<(i32, Look, String)>>;
    /// Primera Y libre sobre el fondo del agua.
    fn floors(&mut self, columns: &[(i32, i32)]) -> Vec<Option<i32>>;
    fn look(&mut self, pos: [i32; 3]) -> Option<Look>;
    fn biome(&mut self, pos: [i32; 3]) -> Option<String>;
    /// Color `0xRRGGBB` del tinte en esa posición.
    fn tint(&mut self, pos: [i32; 3]) -> Option<u32>;
}

/// Lectura de un chunk; con techo se reparte entre varios ticks.
pub struct Scan {
    pub chunk: (i32, i32),
    shape: Shape,
    out: Box<ChunkScan>,
    next: usize,
    tints: HashMap<(u32, i32, i32), u32>,
}

enum Floor {
    At(i32, Look),
    /// Columna maciza: se pinta como roca oscura.
    Rock,
    Empty,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    More,
    Done,
    /// El chunk ya no está.
    Gone,
}

impl Scan {
    pub fn new(chunk: (i32, i32), shape: Shape) -> Scan {
        let out = ChunkScan { rgb: [0; 256], depth: [0; 256], height: [VOID; 256], biome: [0; 256], biomes: Vec::new() };
        Scan { chunk, shape, out: Box::new(out), next: 0, tints: HashMap::new() }
    }

    pub fn finish(self) -> ChunkScan {
        *self.out
    }

    /// Avanza hasta acabar o hasta que `keep_going` diga basta.
    pub fn step(&mut self, src: &mut dyn Source, mut keep_going: impl FnMut() -> bool) -> Step {
        if !self.shape.ceiling {
            return self.surface(src);
        }
        while self.next < 256 {
            let (x, z) = self.column(self.next);
            if !self.below_ceiling(src, x, z) {
                return Step::Gone;
            }
            self.next += 1;
            if self.next < 256 && self.next % 8 == 0 && !keep_going() {
                return Step::More;
            }
        }
        Step::Done
    }

    fn column(&self, i: usize) -> (i32, i32) {
        (self.chunk.0 * 16 + i as i32 % 16, self.chunk.1 * 16 + i as i32 / 16)
    }

    fn surface(&mut self, src: &mut dyn Source) -> Step {
        let Some(columns) = src.surface(self.chunk).filter(|c| c.len() == 256) else { return Step::Gone };
        let mut wet: Vec<(usize, i32, u32)> = Vec::new();
        for (i, (free, look, biome)) in columns.into_iter().enumerate() {
            let (x, z) = self.column(i);
            self.set_biome(i, &biome);
            let Some((y, look)) = self.descend(src, x, z, free - 1, look) else { continue };
            self.out.height[i] = y as i16;
            if look.kind == Kind::Water {
                let tint = self.tint(src, look, [x, y, z]).unwrap_or(0x3F76E4);
                wet.push((i, y, tint));
            } else {
                self.out.rgb[i] = self.solid(src, look, [x, y, z]);
            }
        }
        let floors = src.floors(&wet.iter().map(|(i, ..)| self.column(*i)).collect::<Vec<_>>());
        for ((i, y, water), floor) in wet.into_iter().zip(floors) {
            let (x, z) = self.column(i);
            let bed = floor.filter(|f| *f <= y).unwrap_or(y) - 1;
            let ground = src.look([x, bed, z]).filter(|l| l.kind == Kind::Solid);
            let ground = ground.map_or(0x8A_7F_66, |l| self.solid(src, l, [x, bed, z]));
            let depth = (y - bed).clamp(1, 255) as u8;
            self.out.depth[i] = depth;
            self.out.rgb[i] = colors::water(ground, water, depth);
        }
        Step::Done
    }

    /// Baja desde `y` hasta algo que se vea.
    fn descend(&self, src: &mut dyn Source, x: i32, z: i32, mut y: i32, mut look: Look) -> Option<(i32, Look)> {
        while look.kind == Kind::Skip {
            y -= 1;
            if y < self.shape.min_y {
                return None;
            }
            look = src.look([x, y, z])?;
        }
        Some((y, look))
    }

    fn below_ceiling(&mut self, src: &mut dyn Source, x: i32, z: i32) -> bool {
        let i = self.next;
        let Ok(found) = self.cave_floor(src, x, z) else { return false };
        let biome_y = match found {
            Floor::At(y, look) => {
                self.out.height[i] = y as i16;
                self.out.rgb[i] = self.solid(src, look, [x, y, z]);
                y
            }
            Floor::Rock => {
                self.out.height[i] = self.shape.min_y as i16;
                self.out.rgb[i] = 0x2A_1C_1C;
                self.shape.min_y + 1
            }
            Floor::Empty => self.shape.min_y + 1,
        };
        let biome = src.biome([x, biome_y, z]).unwrap_or_default();
        self.set_biome(i, &biome);
        true
    }

    /// El suelo de la primera cueva bajo el techo. Dentro de la roca se mira un bloque de cada `GAP`: un
    /// hueco más bajo que eso no cuenta, así que no se pierde nada. `Err` si el chunk ya no está.
    fn cave_floor(&self, src: &mut dyn Source, x: i32, z: i32) -> Result<Floor, ()> {
        let min = self.shape.min_y;
        let mut look = |y: i32| src.look([x, y, z]).ok_or(());
        let mut y = self.shape.max_y - 1;
        while look(y)?.kind == Kind::Skip {
            y -= 1;
            if y < min {
                return Ok(Floor::Empty);
            }
        }
        // `y` siempre es roca.
        while y - GAP >= min {
            let probe = y - GAP;
            if look(probe)?.kind != Kind::Skip {
                y = probe;
                continue;
            }
            let mut top = probe;
            while look(top + 1)?.kind == Kind::Skip {
                top += 1;
            }
            let mut floor = probe - 1;
            let ground = loop {
                if floor < min {
                    return Ok(Floor::Rock);
                }
                let l = look(floor)?;
                if l.kind != Kind::Skip {
                    break l;
                }
                floor -= 1;
            };
            if top - floor >= GAP {
                return Ok(Floor::At(floor, ground));
            }
            y = floor;
        }
        Ok(Floor::Rock)
    }

    fn solid(&mut self, src: &mut dyn Source, look: Look, pos: [i32; 3]) -> u32 {
        match self.tint(src, look, pos) {
            Some(t) if look.tint >= 0 => colors::multiply(look.rgb, t),
            _ => look.rgb,
        }
    }

    fn tint(&mut self, src: &mut dyn Source, look: Look, pos: [i32; 3]) -> Option<u32> {
        if look.tint < 0 && look.kind != Kind::Water {
            return None;
        }
        let key = (look.block, pos[0].div_euclid(TINT_CELL), pos[2].div_euclid(TINT_CELL));
        if let Some(t) = self.tints.get(&key) {
            return Some(*t);
        }
        let t = src.tint(pos)?;
        self.tints.insert(key, t);
        Some(t)
    }

    fn set_biome(&mut self, i: usize, id: &str) {
        let list = &mut self.out.biomes;
        let ix = list.iter().position(|b| b == id).unwrap_or_else(|| {
            list.push(id.to_owned());
            list.len() - 1
        });
        self.out.biome[i] = ix.min(255) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STONE: Look = Look { kind: Kind::Solid, rgb: 0x808080, tint: -1, block: 1 };
    const GRASS: Look = Look { kind: Kind::Solid, rgb: 0xFFFFFF, tint: 0, block: 2 };
    const FLOWER: Look = Look { kind: Kind::Skip, rgb: 0, tint: -1, block: 3 };
    const WATER: Look = Look { kind: Kind::Water, rgb: 0, tint: -1, block: 4 };
    const AIR: Look = Look { kind: Kind::Skip, rgb: 0, tint: -1, block: 0 };

    struct World {
        block: fn([i32; 3]) -> Look,
        top: i32,
        floor: i32,
        tints: usize,
        gone: bool,
    }

    impl Source for World {
        fn surface(&mut self, c: (i32, i32)) -> Option<Vec<(i32, Look, String)>> {
            (!self.gone).then(|| {
                (0..256).map(|i| (self.top, (self.block)([c.0 * 16 + i % 16, self.top - 1, c.1 * 16 + i / 16]), "b".into())).collect()
            })
        }
        fn floors(&mut self, c: &[(i32, i32)]) -> Vec<Option<i32>> {
            c.iter().map(|_| Some(self.floor)).collect()
        }
        fn look(&mut self, p: [i32; 3]) -> Option<Look> {
            (!self.gone).then(|| (self.block)(p))
        }
        fn biome(&mut self, _: [i32; 3]) -> Option<String> {
            Some("cueva".into())
        }
        fn tint(&mut self, _: [i32; 3]) -> Option<u32> {
            self.tints += 1;
            Some(0x40_A0_20)
        }
    }

    fn world(block: fn([i32; 3]) -> Look, top: i32) -> World {
        World { block, top, floor: 50, tints: 0, gone: false }
    }

    const OPEN: Shape = Shape { min_y: -64, max_y: 320, ceiling: false };
    const NETHER: Shape = Shape { min_y: 0, max_y: 128, ceiling: true };

    fn run(w: &mut World, shape: Shape) -> ChunkScan {
        let mut s = Scan::new((0, 0), shape);
        while s.step(w, || false) == Step::More {}
        s.finish()
    }

    #[test]
    fn flowers_are_looked_through_and_grass_is_tinted() {
        let mut w = world(|p| if p[1] == 70 { FLOWER } else { GRASS }, 71);
        let s = run(&mut w, OPEN);
        assert_eq!((s.height[5], s.rgb[5], s.depth[5]), (69, 0x40_A0_20, 0));
        assert_eq!(s.biomes, ["b"]);
        assert_eq!(w.tints, 16, "un tinte por celda, no por bloque");
    }

    #[test]
    fn water_keeps_its_depth() {
        let mut w = world(|p| if p[1] < 50 { STONE } else { WATER }, 63);
        let s = run(&mut w, OPEN);
        assert_eq!((s.height[0], s.depth[0]), (62, 13));
        assert_ne!(s.rgb[0], 0x808080);
    }

    #[test]
    fn nothing_below_is_void() {
        assert_eq!(run(&mut world(|_| AIR, -64), OPEN).height[0], VOID);
    }

    #[test]
    fn under_a_ceiling_the_first_cave_floor_is_seen() {
        // Techo hasta 120, un hueco de 2, roca, y una cueva de 60 a 90.
        let block = |p: [i32; 3]| match p[1] {
            121.. | 110..=111 | 60..=90 => AIR,
            _ => STONE,
        };
        let s = run(&mut world(block, 128), NETHER);
        assert_eq!((s.height[77], s.biomes[0].as_str()), (59, "cueva"));
        assert_eq!(run(&mut world(|_| STONE, 128), NETHER).height[0], 0);
    }

    #[test]
    fn every_cave_height_and_position_matches_a_block_by_block_look() {
        thread_local!(static CAVE: std::cell::Cell<(i32, i32)> = const { std::cell::Cell::new((0, 0)) });
        for low in 5..30 {
            for high in low..low + 9 {
                CAVE.set((low, high));
                let block = |p: [i32; 3]| {
                    let (l, h) = CAVE.get();
                    if (l..=h).contains(&p[1]) { AIR } else { STONE }
                };
                let expected = if high - low + 1 >= GAP { low - 1 } else { 0 };
                assert_eq!(run(&mut world(block, 40), Shape { min_y: 0, max_y: 40, ceiling: true }).height[0] as i32, expected, "{low}..{high}");
            }
        }
    }

    #[test]
    fn a_chunk_that_left_is_not_invented() {
        for shape in [OPEN, NETHER] {
            let mut w = world(|_| STONE, 70);
            w.gone = true;
            assert_eq!(Scan::new((0, 0), shape).step(&mut w, || true), Step::Gone);
        }
    }
}
