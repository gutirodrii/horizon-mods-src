//! Una región del mapa (256×256 bloques): el color, la altura, el agua y el bioma de cada columna que
//! el jugador ha visto, y su archivo. Puro: no llama al juego ni toca el disco.
use crate::lz;

/// Bloques por lado.
pub const SIZE: i32 = 256;
/// Chunks por lado.
pub const CHUNKS: i32 = SIZE / 16;
const AREA: usize = (SIZE * SIZE) as usize;
/// Altura de una columna sin suelo (el vacío del End).
pub const VOID: i16 = i16::MIN;

pub type Key = (i32, i32);

/// Región de un chunk.
pub fn of_chunk(chunk: (i32, i32)) -> Key {
    (chunk.0.div_euclid(CHUNKS), chunk.1.div_euclid(CHUNKS))
}

/// Región de un bloque.
pub fn of_block(x: i32, z: i32) -> Key {
    (x.div_euclid(SIZE), z.div_euclid(SIZE))
}

pub fn file_name(key: Key) -> String {
    format!("r.{}.{}.wmw", key.0, key.1)
}

/// `r.-1.2.wmw` → `(-1, 2)`.
pub fn parse_file_name(name: &str) -> Option<Key> {
    let (a, b) = name.strip_prefix("r.")?.strip_suffix(".wmw")?.split_once('.')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// Lo que se ha leído de un chunk; las columnas van en orden `x + z * 16`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkScan {
    /// `0x00RRGGBB`, sin sombrear.
    pub rgb: [u32; 256],
    /// Bloques de agua sobre el fondo (0 en tierra).
    pub depth: [u8; 256],
    /// Altura del bloque que se ve, o `VOID`.
    pub height: [i16; 256],
    /// Índice en `biomes`.
    pub biome: [u8; 256],
    pub biomes: Vec<String>,
}

/// Una columna ya guardada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub rgb: u32,
    pub depth: u8,
    pub height: i16,
    pub biome: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    /// `0xDDRRGGBB`: la profundidad del agua va en el byte alto.
    color: Vec<u32>,
    height: Vec<i16>,
    biome: Vec<u16>,
    pub biomes: Vec<String>,
    /// Un bit por chunk explorado: fila `z`, bit `x`.
    explored: [u16; CHUNKS as usize],
}

impl Default for Region {
    fn default() -> Self {
        Region { color: vec![0; AREA], height: vec![0; AREA], biome: vec![0; AREA], biomes: Vec::new(), explored: [0; CHUNKS as usize] }
    }
}

impl Region {
    pub fn is_explored(&self, cx: i32, cz: i32) -> bool {
        (0..CHUNKS).contains(&cx) && (0..CHUNKS).contains(&cz) && self.explored[cz as usize] >> cx & 1 == 1
    }

    /// La columna `(x, z)` dentro de la región, si su chunk está explorado.
    pub fn column(&self, x: i32, z: i32) -> Option<Column> {
        if !self.is_explored(x >> 4, z >> 4) {
            return None;
        }
        let i = (x + z * SIZE) as usize;
        Some(Column { rgb: self.color[i] & 0x00FF_FFFF, depth: (self.color[i] >> 24) as u8, height: self.height[i], biome: self.biome[i] })
    }

    pub fn biome_id(&self, ix: u16) -> &str {
        self.biomes.get(usize::from(ix)).map_or("minecraft:plains", String::as_str)
    }

    /// Apunta un chunk (coordenadas dentro de la región). `false` si ya estaba igual.
    pub fn put(&mut self, cx: i32, cz: i32, scan: &ChunkScan) -> bool {
        let map: Vec<u16> = scan
            .biomes
            .iter()
            .map(|b| match self.biomes.iter().position(|o| o == b) {
                Some(i) => i as u16,
                None => {
                    self.biomes.push(b.clone());
                    (self.biomes.len() - 1) as u16
                }
            })
            .collect();
        let mut changed = !self.is_explored(cx, cz);
        self.explored[cz as usize] |= 1 << cx;
        for lz in 0..16 {
            for lx in 0..16 {
                let from = (lx + lz * 16) as usize;
                let to = ((cx * 16 + lx) + (cz * 16 + lz) * SIZE) as usize;
                let color = scan.rgb[from] & 0x00FF_FFFF | u32::from(scan.depth[from]) << 24;
                let biome = map.get(usize::from(scan.biome[from])).copied().unwrap_or(0);
                if self.color[to] != color || self.height[to] != scan.height[from] || self.biome[to] != biome {
                    changed = true;
                    self.color[to] = color;
                    self.height[to] = scan.height[from];
                    self.biome[to] = biome;
                }
            }
        }
        changed
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity(AREA * 8 + 1024);
        for row in self.explored {
            raw.extend_from_slice(&row.to_le_bytes());
        }
        raw.extend_from_slice(&(self.biomes.len() as u16).to_le_bytes());
        for b in &self.biomes {
            let b = b.as_bytes();
            let b = &b[..b.len().min(255)];
            raw.push(b.len() as u8);
            raw.extend_from_slice(b);
        }
        // Por planos: los bytes parecidos quedan juntos y se comprimen mucho mejor.
        for shift in [0, 8, 16, 24] {
            raw.extend(self.color.iter().map(|c| (c >> shift) as u8));
        }
        let mut last = 0i16;
        let deltas: Vec<i16> = self
            .height
            .iter()
            .map(|h| {
                let d = h.wrapping_sub(last);
                last = *h;
                d
            })
            .collect();
        raw.extend(deltas.iter().map(|d| *d as u8));
        raw.extend(deltas.iter().map(|d| (*d >> 8) as u8));
        raw.extend(self.biome.iter().map(|b| *b as u8));
        raw.extend(self.biome.iter().map(|b| (*b >> 8) as u8));

        let packed = lz::compress(&raw);
        let mut out = Vec::with_capacity(packed.len() + 16);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        out.extend_from_slice(&checksum(&raw).to_le_bytes());
        out.extend_from_slice(&packed);
        out
    }

    /// `None` si el archivo está dañado o no es de este formato.
    pub fn decode(bytes: &[u8]) -> Option<Region> {
        if bytes.get(..4)? != MAGIC {
            return None;
        }
        let len = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
        let sum = u64::from_le_bytes(bytes.get(8..16)?.try_into().ok()?);
        if len > AREA * 8 + 32 + 2 + 65_536 * 256 {
            return None;
        }
        let raw = lz::decompress(&bytes[16..], len)?;
        if checksum(&raw) != sum {
            return None;
        }
        let mut at = 0usize;
        let mut take = |n: usize| {
            let s = raw.get(at..at.checked_add(n)?)?;
            at += n;
            Some(s)
        };
        let mut r = Region::default();
        for row in r.explored.iter_mut() {
            *row = u16::from_le_bytes(take(2)?.try_into().ok()?);
        }
        let names = u16::from_le_bytes(take(2)?.try_into().ok()?);
        for _ in 0..names {
            let n = usize::from(take(1)?[0]);
            r.biomes.push(String::from_utf8_lossy(take(n)?).into_owned());
        }
        for shift in [0, 8, 16, 24] {
            for (c, b) in r.color.iter_mut().zip(take(AREA)?) {
                *c |= u32::from(*b) << shift;
            }
        }
        let (lo, hi) = (take(AREA)?, take(AREA)?);
        let mut last = 0i16;
        for (i, h) in r.height.iter_mut().enumerate() {
            last = last.wrapping_add(i16::from_le_bytes([lo[i], hi[i]]));
            *h = last;
        }
        let (lo, hi) = (take(AREA)?, take(AREA)?);
        for (i, b) in r.biome.iter_mut().enumerate() {
            *b = u16::from_le_bytes([lo[i], hi[i]]);
        }
        Some(r)
    }
}

const MAGIC: &[u8; 4] = b"WMW2";

/// FNV-1a de 64 bits: detecta un archivo a medias o tocado.
pub fn checksum(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn flat(rgb: u32, height: i16, depth: u8, biome: &str) -> ChunkScan {
        ChunkScan { rgb: [rgb; 256], depth: [depth; 256], height: [height; 256], biome: [0; 256], biomes: vec![biome.into()] }
    }

    #[test]
    fn names_and_coordinates() {
        assert_eq!(of_chunk((-1, 17)), (-1, 1));
        assert_eq!(of_block(-1, 256), (-1, 1));
        assert_eq!(parse_file_name(&file_name((-3, 12))), Some((-3, 12)));
        assert_eq!(parse_file_name("r.1.2.wmw.tmp"), None);
        assert_eq!(parse_file_name("r.1.2.bin"), None);
    }

    #[test]
    fn a_chunk_is_stored_once_and_read_back() {
        let mut r = Region::default();
        assert_eq!(r.column(20, 35), None, "sin explorar");
        let s = flat(0x11_22_33, 70, 0, "minecraft:desert");
        assert!(r.put(1, 2, &s));
        assert!(!r.put(1, 2, &s), "sin cambios");
        assert!(r.put(3, 3, &flat(0x40_80_FF, 62, 9, "minecraft:ocean")));
        let c = r.column(20, 35).unwrap();
        assert_eq!((c.rgb, c.height, c.depth, r.biome_id(c.biome)), (0x11_22_33, 70, 0, "minecraft:desert"));
        assert_eq!(r.biome_id(r.column(50, 50).unwrap().biome), "minecraft:ocean");
        assert_eq!(r.column(-1, 0), None);
    }

    #[test]
    fn files_round_trip_small_and_detect_damage() {
        let mut r = Region::default();
        for cz in 0..CHUNKS {
            for cx in 0..CHUNKS - 1 {
                let mut s = flat(0x50_90_30, 64, 0, if cx % 2 == 0 { "minecraft:plains" } else { "minecraft:forest" });
                for i in 0..256 {
                    s.height[i] = (60 + (i as i32 * 7 + cx * 3) % 11) as i16;
                    s.rgb[i] ^= ((i as u32 * 13) % 5) << 8;
                }
                s.height[9] = VOID;
                r.put(cx, cz, &s);
            }
        }
        let bytes = r.encode();
        assert!(bytes.len() < AREA, "comprimido: {} bytes", bytes.len());
        assert_eq!(Region::decode(&bytes).as_ref(), Some(&r));
        for at in [0, 5, 10, 40, bytes.len() / 2, bytes.len() - 1] {
            let mut bad = bytes.clone();
            bad[at] ^= 1;
            // Un cambio puede dar por casualidad el mismo contenido, pero nunca otro.
            assert!(Region::decode(&bad).is_none_or(|d| d == r), "byte {at}");
        }
        assert_eq!(Region::decode(&bytes[..bytes.len() - 7]), None, "archivo a medias");
        assert_eq!(Region::decode(b"WMW1"), None);
    }
}
