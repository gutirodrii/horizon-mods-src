//! Las teselas que están en la tarjeta gráfica: qué nivel de detalle toca, cuáles se ven y qué hueco
//! ocupa cada una. Puro: subir los píxeles lo hace `client.rs`.
use crate::paint::{self, Mode};
use std::collections::HashMap;

/// Huecos como mucho, 24 MiB de textura. Da para un texel por píxel en 1080p; solo se crean los que
/// hacen falta.
pub const MAX_SLOTS: usize = 380;
pub const MAX_LEVEL: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileKey {
    pub dim: u16,
    pub mode: Mode,
    /// Un texel son `2^level` bloques.
    pub level: u8,
    pub x: i32,
    pub z: i32,
}

impl TileKey {
    /// Esquina y lado en bloques.
    pub fn blocks(&self) -> ([f64; 2], f64) {
        let s = f64::from(paint::tile_blocks(self.level));
        ([f64::from(self.x) * s, f64::from(self.z) * s], s)
    }
}

/// Teselas que cubren el rectángulo de bloques `lo`..`hi`, de dentro afuera.
pub fn covering(dim: u16, mode: Mode, level: u8, lo: [f64; 2], hi: [f64; 2]) -> Vec<TileKey> {
    let s = f64::from(paint::tile_blocks(level));
    let range = |a: f64, b: f64| ((a / s).floor() as i32)..=(((b / s).ceil() as i32) - 1).max((a / s).floor() as i32);
    let mut v: Vec<TileKey> =
        range(lo[1], hi[1]).flat_map(|z| range(lo[0], hi[0]).map(move |x| TileKey { dim, mode, level, x, z })).collect();
    let c = [(lo[0] + hi[0]) / 2.0 / s - 0.5, (lo[1] + hi[1]) / 2.0 / s - 0.5];
    v.sort_by(|a, b| {
        let d = |k: &TileKey| (f64::from(k.x) - c[0]).powi(2) + (f64::from(k.z) - c[1]).powi(2);
        d(a).total_cmp(&d(b))
    });
    v
}

/// El nivel más fino que no baja de un píxel de pantalla por texel y cuyas teselas caben en dos
/// tercios de los huecos (el resto guarda lo anterior mientras llega lo nuevo).
pub fn pick_level(ppb: f64, gui_scale: f64, size: [f32; 2], slots: usize) -> u8 {
    let room = (slots * 2 / 3).max(1);
    (0..MAX_LEVEL)
        .find(|&level| {
            let side = f64::from(paint::tile_blocks(level)) * ppb;
            let across = |len: f32| (f64::from(len) / side).ceil() as usize + 1;
            ppb * f64::from(1u32 << level) * gui_scale >= 0.75 && across(size[0]) * across(size[1]) <= room
        })
        .unwrap_or(MAX_LEVEL)
}

#[derive(Clone, Debug, Default)]
struct Slot {
    key: Option<TileKey>,
    used: u64,
}

/// Lo que se sabe de una tesela pintada o pedida.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// Huella de los datos con los que se pintó.
    pub sig: u64,
    pub at: u64,
    /// Huella de lo que se está pintando ahora.
    pub pending: Option<u64>,
    /// `None` si no tenía nada que enseñar.
    pub slot: Option<usize>,
}

pub struct Tiles {
    slots: Vec<Slot>,
    /// Baja si el juego no tiene sitio para más.
    pub cap: usize,
    pub known: HashMap<TileKey, Known>,
}

impl Default for Tiles {
    fn default() -> Self {
        Tiles { slots: Vec::new(), cap: MAX_SLOTS, known: HashMap::new() }
    }
}

impl Tiles {
    /// Olvida el contenido pero no los huecos: las texturas ya creadas se reutilizan.
    pub fn clear(&mut self) {
        for s in &mut self.slots {
            *s = Slot::default();
        }
        self.known.clear();
    }

    pub fn touch(&mut self, key: &TileKey, now: u64) {
        if let Some(i) = self.known.get(key).and_then(|k| k.slot) {
            self.slots[i].used = now;
        }
    }

    /// ¿Hay que (re)pintarla? Lo ya pintado se refresca como mucho cada `every` ticks.
    pub fn wants(&self, key: &TileKey, sig: u64, now: u64, every: u64) -> bool {
        match self.known.get(key) {
            None => true,
            Some(k) => k.pending.is_none() && k.sig != sig && (k.at == 0 || now.saturating_sub(k.at) >= every),
        }
    }

    pub fn requested(&mut self, key: TileKey, sig: u64) {
        self.known.entry(key).or_default().pending = Some(sig);
    }

    /// Terminó sin nada que enseñar.
    pub fn painted_empty(&mut self, key: TileKey, sig: u64, now: u64) {
        let old = self.known.insert(key, Known { sig, at: now, pending: None, slot: None });
        if let Some(i) = old.and_then(|k| k.slot) {
            self.slots[i] = Slot::default();
        }
    }

    /// Hueco para una tesela recién pintada: el suyo, uno libre, uno nuevo o el que más tiempo lleva
    /// sin verse. El segundo valor dice si la textura aún no existe.
    pub fn place(&mut self, key: TileKey, sig: u64, now: u64) -> Option<(usize, bool)> {
        let mut fresh = false;
        let slot = match self.known.get(&key).and_then(|k| k.slot) {
            Some(i) => i,
            None => {
                if let Some(i) = self.slots.iter().position(|s| s.key.is_none()) {
                    i
                } else if self.slots.len() < self.cap {
                    fresh = true;
                    self.slots.push(Slot::default());
                    self.slots.len() - 1
                } else {
                    let i = (0..self.slots.len()).filter(|&i| self.slots[i].used < now).min_by_key(|&i| self.slots[i].used);
                    let Some(i) = i else {
                        self.known.remove(&key);
                        return None;
                    };
                    i
                }
            }
        };
        if let Some(old) = self.slots[slot].key.filter(|k| *k != key) {
            self.known.remove(&old);
        }
        self.slots[slot] = Slot { key: Some(key), used: now };
        self.known.insert(key, Known { sig, at: now, pending: None, slot: Some(slot) });
        Some((slot, fresh))
    }

    /// El juego no aceptó crear la textura del último hueco: no se piden más.
    pub fn refused(&mut self, slot: usize) {
        if let Some(k) = self.slots[slot].key.take() {
            self.known.remove(&k);
        }
        if slot + 1 == self.slots.len() {
            self.slots.pop();
            self.cap = self.slots.len();
        }
    }

    /// Teselas a dibujar para `level`: primero las de otros niveles que tapan huecos (de la más basta
    /// a la más fina) y encima las del nivel justo.
    pub fn to_draw(&self, dim: u16, mode: Mode, level: u8, lo: [f64; 2], hi: [f64; 2]) -> Vec<(TileKey, usize)> {
        let mut v: Vec<(TileKey, usize)> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| Some((s.key?, i)))
            .filter(|(k, _)| {
                let (at, s) = k.blocks();
                k.dim == dim && k.mode == mode && at[0] < hi[0] && at[1] < hi[1] && at[0] + s > lo[0] && at[1] + s > lo[1]
            })
            .collect();
        v.sort_by_key(|(k, _)| (k.level == level, std::cmp::Reverse(k.level), k.z, k.x));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(level: u8, x: i32, z: i32) -> TileKey {
        TileKey { dim: 0, mode: Mode::Terrain, level, x, z }
    }

    #[test]
    fn the_visible_tiles_always_fit() {
        for scale in [1.0, 2.0, 4.0] {
            for z in -16..=12 {
                let ppb = (f64::from(z) / 4.0).exp2();
                for size in [[480.0f32, 270.0f32], [208.0, 240.0], [960.0, 540.0]] {
                    let level = pick_level(ppb, scale, size, MAX_SLOTS);
                    let half = [f64::from(size[0]) / ppb / 2.0, f64::from(size[1]) / ppb / 2.0];
                    let v = covering(0, Mode::Terrain, level, [77.0 - half[0], 13.0 - half[1]], [77.0 + half[0], 13.0 + half[1]]);
                    assert!(v.len() <= MAX_SLOTS * 2 / 3, "{} teselas a {ppb} con {size:?}", v.len());
                }
            }
        }
        assert_eq!(pick_level(4.0, 4.0, [480.0, 270.0], MAX_SLOTS), 0);
        // En 1080p el detalle lo manda la pantalla, no los huecos.
        for (scale, size) in [(4.0, [328.0f32, 270.0f32]), (2.0, [790.0, 540.0])] {
            for z in 0..=12 {
                let ppb = (f64::from(z) / 4.0 - 4.0).exp2();
                let level = pick_level(ppb, scale, size, MAX_SLOTS);
                assert!(level == 0 || ppb * scale * f64::from(1 << level) < 1.5 + 1e-9, "nivel {level} a {ppb} y escala {scale}");
            }
        }
    }

    #[test]
    fn covering_starts_in_the_middle() {
        let v = covering(0, Mode::Terrain, 0, [-10.0, -10.0], [300.0, 10.0]);
        assert_eq!(v.len(), 8);
        assert_eq!(v[0].x, 1);
        assert_eq!(covering(0, Mode::Terrain, 0, [0.0, 0.0], [128.0, 128.0]).len(), 1);
    }

    #[test]
    fn slots_are_reused_from_the_least_seen() {
        let mut t = Tiles { cap: 2, ..Tiles::default() };
        assert_eq!(t.place(key(0, 0, 0), 1, 1), Some((0, true)));
        assert_eq!(t.place(key(0, 1, 0), 1, 2), Some((1, true)));
        t.touch(&key(0, 0, 0), 5);
        assert_eq!(t.place(key(0, 2, 0), 1, 5), Some((1, false)), "la que no se ve deja su hueco");
        assert!(!t.known.contains_key(&key(0, 1, 0)));
        assert_eq!(t.place(key(0, 3, 0), 1, 5), None, "todo a la vista: no se quita nada");
        assert_eq!(t.place(key(0, 0, 0), 2, 6), Some((0, false)), "repintar usa el mismo hueco");
    }

    #[test]
    fn repaints_wait_and_do_not_pile_up() {
        let mut t = Tiles::default();
        let k = key(0, 0, 0);
        assert!(t.wants(&k, 1, 10, 10));
        t.requested(k, 1);
        assert!(!t.wants(&k, 2, 10, 10), "ya hay una en camino");
        t.place(k, 1, 11);
        assert!(!t.wants(&k, 1, 100, 10), "nada nuevo");
        assert!(!t.wants(&k, 2, 15, 10));
        assert!(t.wants(&k, 2, 21, 10));
        t.painted_empty(k, 2, 30);
        assert_eq!(t.to_draw(0, Mode::Terrain, 0, [0.0; 2], [9.0; 2]), vec![]);
        assert_eq!(t.place(key(0, 5, 5), 1, 31), Some((0, false)), "su hueco quedó libre");
    }

    #[test]
    fn a_refused_texture_lowers_the_cap() {
        let mut t = Tiles::default();
        t.place(key(0, 0, 0), 1, 1);
        let (slot, _) = t.place(key(0, 1, 0), 1, 1).unwrap();
        t.refused(slot);
        assert_eq!(t.cap, 1);
        assert!(!t.known.contains_key(&key(0, 1, 0)));
    }

    #[test]
    fn the_right_level_is_drawn_last() {
        let mut t = Tiles::default();
        for k in [key(1, 0, 0), key(0, 0, 0), key(3, 0, 0), key(0, 9, 9)] {
            t.place(k, 1, 1);
        }
        let v: Vec<u8> = t.to_draw(0, Mode::Terrain, 1, [0.0; 2], [100.0; 2]).iter().map(|(k, _)| k.level).collect();
        assert_eq!(v, vec![3, 0, 1]);
    }
}
