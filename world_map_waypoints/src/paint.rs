//! Pinta el mapa: de regiones a teselas de 128×128 texeles. De cerca se usan las columnas; de lejos,
//! un resumen de cada región a 4 bloques por texel. Puro: lo ejecuta el hilo trabajador.
use crate::colors;
use crate::region::{Column, Region, SIZE, VOID};
use std::sync::Arc;

/// Texeles por lado de una tesela.
pub const TILE: i32 = 128;
/// Texeles por lado del resumen de una región.
pub const OVERVIEW: i32 = 64;
/// Desde este nivel (4 bloques por texel) se pinta con los resúmenes.
pub const OVERVIEW_LEVEL: u8 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    Terrain,
    Biomes,
}

/// Una región con sus ocho vecinas (fila a fila, la 4 es la central): el relieve de los bordes mira al
/// otro lado. El segundo campo marca con bits las que existen pero no están en memoria.
#[derive(Clone, Default)]
pub struct Hood(pub [Option<Arc<Region>>; 9], pub u16);

impl Hood {
    fn index(x: i32, z: i32) -> usize {
        ((x.div_euclid(SIZE) + 1) + (z.div_euclid(SIZE) + 1) * 3) as usize
    }

    fn region(&self, x: i32, z: i32) -> Option<&Region> {
        self.0[Self::index(x, z)].as_deref()
    }

    /// ¿Se sabe seguro que esa columna está sin explorar?
    fn unknown(&self, x: i32, z: i32) -> bool {
        self.1 >> Self::index(x, z) & 1 == 0 && self.column(x, z).is_none()
    }

    /// Columna respecto a la esquina de la región central, de `-SIZE` a `2 * SIZE`.
    fn column(&self, x: i32, z: i32) -> Option<Column> {
        self.region(x, z)?.column(x & (SIZE - 1), z & (SIZE - 1))
    }

    fn color(&self, x: i32, z: i32, mode: Mode) -> u32 {
        let Some(c) = self.column(x, z) else { return 0 };
        if c.height == VOID {
            return colors::VOID;
        }
        // Un cambio de chunk es el único sitio donde puede empezar lo desconocido.
        let edge = (x & 15 == 0 && self.unknown(x - 1, z))
            || (x & 15 == 15 && self.unknown(x + 1, z))
            || (z & 15 == 0 && self.unknown(x, z - 1))
            || (z & 15 == 15 && self.unknown(x, z + 1));
        let ground = |c: Column| i32::from(c.height) - i32::from(c.depth);
        let rise = |n: Option<Column>| n.filter(|n| n.height != VOID).map_or(0, |n| ground(c) - ground(n));
        let slope = rise(self.column(x, z - 1)) + rise(self.column(x - 1, z));
        let wet = c.depth > 0;
        // Bajo el agua el relieve del fondo apenas se insinúa.
        let relief = 1.0 + (colors::hillshade(slope) - 1.0) * if wet { 0.28 } else { 1.0 };
        let base = match mode {
            Mode::Terrain => colors::argb(c.rgb),
            Mode::Biomes => {
                let b = colors::biome_color(self.region(x, z).map_or("", |r| r.biome_id(c.biome)));
                if wet { colors::mix(b, colors::argb(c.rgb), 0.45) } else { b }
            }
        };
        let relief = if mode == Mode::Biomes { 1.0 + (relief - 1.0) * 0.6 } else { relief };
        let out = colors::shade(base, relief);
        if edge { colors::mix(out, 0xFF_2A_1E_12, 0.45) } else { out }
    }
}

/// El resumen de una región en los dos modos. ARGB; 0 es sin explorar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overview {
    terrain: Vec<u32>,
    biomes: Vec<u32>,
}

impl Overview {
    pub fn of(hood: &Hood) -> Overview {
        let step = SIZE / OVERVIEW;
        let make = |mode: Mode| {
            let mut v = Vec::with_capacity((OVERVIEW * OVERVIEW) as usize);
            for z in 0..OVERVIEW {
                for x in 0..OVERVIEW {
                    v.push(colors::average((0..step * step).map(|i| hood.color(x * step + i % step, z * step + i / step, mode))));
                }
            }
            v
        };
        Overview { terrain: make(Mode::Terrain), biomes: make(Mode::Biomes) }
    }

    fn pixels(&self, mode: Mode) -> &[u32] {
        match mode {
            Mode::Terrain => &self.terrain,
            Mode::Biomes => &self.biomes,
        }
    }
}

/// Bloques por lado de una tesela.
pub fn tile_blocks(level: u8) -> i32 {
    TILE << level
}

/// Regiones por lado que toca una tesela.
pub fn regions_across(level: u8) -> i32 {
    (tile_blocks(level) / SIZE).max(1)
}

/// Tesela de cerca (niveles 0 y 1): `x`, `z` son su esquina en bloques dentro de la región central.
/// `None` si no hay nada explorado en ella.
pub fn detail_tile(hood: &Hood, mode: Mode, level: u8, x: i32, z: i32) -> Option<Vec<u8>> {
    let step = 1 << level;
    to_rgba((0..TILE * TILE).map(|i| {
        let (bx, bz) = (x + (i % TILE) * step, z + (i / TILE) * step);
        if step == 1 {
            hood.color(bx, bz, mode)
        } else {
            colors::average((0..step * step).map(|k| hood.color(bx + k % step, bz + k / step, mode)))
        }
    }))
}

/// Tesela de lejos: los resúmenes de sus regiones, fila a fila.
pub fn overview_tile(parts: &[Option<Arc<Overview>>], mode: Mode, level: u8) -> Option<Vec<u8>> {
    let across = regions_across(level);
    let px = TILE / across; // texeles por región
    let step = OVERVIEW / px;
    to_rgba((0..TILE * TILE).map(|i| {
        let (tx, tz) = (i % TILE, i / TILE);
        let Some(o) = &parts[((tx / px) + (tz / px) * across) as usize] else { return 0 };
        let (ox, oz) = (tx % px * step, tz % px * step);
        let p = o.pixels(mode);
        colors::average((0..step * step).map(|k| p[((ox + k % step) + (oz + k / step) * OVERVIEW) as usize]))
    }))
}

fn to_rgba(colors: impl Iterator<Item = u32>) -> Option<Vec<u8>> {
    let mut any = false;
    let mut out = Vec::with_capacity((TILE * TILE * 4) as usize);
    for c in colors {
        any |= c >> 24 != 0;
        out.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8]);
    }
    any.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::tests::flat;

    fn px(t: &[u8], x: i32, z: i32) -> [u8; 4] {
        let i = ((x + z * TILE) * 4) as usize;
        [t[i], t[i + 1], t[i + 2], t[i + 3]]
    }

    fn hood(r: Region) -> Hood {
        let mut h = Hood::default();
        h.0[4] = Some(Arc::new(r));
        h
    }

    #[test]
    fn only_explored_chunks_are_painted() {
        let mut r = Region::default();
        r.put(1, 0, &flat(0x40_80_20, 70, 0, "minecraft:plains"));
        let h = hood(r);
        let t = detail_tile(&h, Mode::Terrain, 0, 0, 0).unwrap();
        assert_eq!(px(&t, 24, 8), [0x40, 0x80, 0x20, 0xFF], "en llano, el color tal cual");
        assert_eq!(px(&t, 8, 8)[3], 0, "sin explorar: transparente");
        assert!(px(&t, 16, 8)[1] < 0x80, "borde de lo explorado marcado");
        assert_eq!(detail_tile(&h, Mode::Terrain, 0, 128, 128), None);
    }

    #[test]
    fn relief_crosses_region_borders() {
        let (mut a, mut b) = (Region::default(), Region::default());
        for i in 0..16 {
            a.put(15, i, &flat(0x808080, 64, 0, "p"));
            b.put(0, i, &flat(0x808080, 74, 0, "p"));
        }
        let mut h = hood(b);
        h.0[3] = Some(Arc::new(a));
        assert!(px(&detail_tile(&h, Mode::Terrain, 0, 0, 0).unwrap(), 0, 40)[0] > 0x95, "la ladera del oeste recibe la luz");
    }

    #[test]
    fn a_neighbour_that_is_not_loaded_is_not_an_edge() {
        let mut r = Region::default();
        r.put(0, 0, &flat(0x808080, 64, 0, "p"));
        let mut h = hood(r);
        assert!(px(&detail_tile(&h, Mode::Terrain, 0, 0, 0).unwrap(), 0, 8)[0] < 0x70);
        h.1 = 1 << 3;
        assert_eq!(px(&detail_tile(&h, Mode::Terrain, 0, 0, 0).unwrap(), 0, 8)[0], 0x80);
    }

    #[test]
    fn far_tiles_come_from_overviews() {
        let mut r = Region::default();
        for i in 0..256 {
            r.put(i % 16, i / 16, &flat(0x20_40_60, 64, 0, "minecraft:desert"));
        }
        let o = Arc::new(Overview::of(&hood(r)));
        for level in 2..=5u8 {
            let n = regions_across(level);
            let mut parts = vec![None; (n * n) as usize];
            parts[(n + 1) as usize] = Some(o.clone());
            let t = overview_tile(&parts, Mode::Terrain, level).unwrap();
            let p = TILE / n;
            assert_eq!(px(&t, p + p / 2, p + p / 2), [0x20, 0x40, 0x60, 0xFF], "nivel {level}");
            assert_eq!(px(&t, p / 2, p / 2)[3], 0);
            let b = overview_tile(&parts, Mode::Biomes, level).unwrap();
            assert_ne!(px(&b, p + p / 2, p + p / 2), px(&t, p + p / 2, p + p / 2));
            assert_eq!(overview_tile(&vec![None; (n * n) as usize], Mode::Terrain, level), None);
        }
    }
}
