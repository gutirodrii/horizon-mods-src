//! Qué enseña cada bloque visto desde arriba: el color medio de su cara superior con las texturas que
//! usa el jugador (packs incluidos). Se calcula una vez, repartido en varios ticks.
use mod_api::{BlockMetadata, BlockState, ClientHost, HostBlockStates, SpriteRef};
use std::collections::HashMap;

/// Una cara que tapa menos que esto (cristal, vías finas) deja ver lo de abajo.
const MIN_COVER: f32 = 0.35;
/// Estados que se consultan por tick mientras se prepara la tabla.
const STATES_PER_STEP: usize = 3000;
/// La lava, en las dos dimensiones, en un naranja que no quema.
pub const LAVA: u32 = 0xD9_6415;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Aire, plantas, cristal: se mira lo de abajo.
    Skip,
    Solid,
    Water,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub kind: Kind,
    pub rgb: u32,
    /// Índice de tinte del modelo, -1 si no se tiñe.
    pub tint: i32,
    /// El bloque, para compartir el tinte entre sus estados.
    pub block: u32,
}

const NOTHING: Look = Look { kind: Kind::Skip, rgb: 0, tint: -1, block: 0 };

/// Parte de una cara superior.
struct Part {
    sprite: SpriteRef,
    area: f32,
    tint: i32,
}

enum Raw {
    Done(Look),
    /// A falta de los píxeles; el color es el de `MapColor`, por si no los hay.
    Faces(Vec<Part>, u32, u32),
}

#[derive(Default)]
pub struct Blocks {
    version: Option<u64>,
    todo: Vec<(BlockState, u32)>,
    raw: Vec<(BlockState, Raw)>,
    looks: HashMap<BlockState, Look>,
    ready: bool,
}

fn kind_by_name(name: &str) -> Option<(Kind, u32)> {
    match name.rsplit(':').next().unwrap_or(name) {
        "water" | "bubble_column" | "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass" => Some((Kind::Water, 0)),
        "lava" => Some((Kind::Solid, LAVA)),
        "air" | "cave_air" | "void_air" | "barrier" | "light" | "structure_void" => Some((Kind::Skip, 0)),
        _ => None,
    }
}

/// Píxel de mapa de un `MapColor`: el id y el tono 2, que es el color sin oscurecer.
fn packed(id: u8) -> u8 {
    id << 2 | 2
}

/// El color que da el juego para un bloque sin textura; gris si no tiene.
fn map_rgb(rgba: Option<[u8; 4]>) -> u32 {
    match rgba {
        Some([r, g, b, a]) if a > 0 => u32::from_be_bytes([0, r, g, b]),
        _ => 0x808080,
    }
}

/// Color medio de un sprite RGBA sin contar lo transparente, y cuánto tapa (0 a 1).
pub fn average_rgba(px: &[u8]) -> ([f32; 3], f32) {
    let (mut sum, mut weight) = ([0f64; 3], 0f64);
    for p in px.chunks_exact(4) {
        let a = f64::from(p[3]) / 255.0;
        for i in 0..3 {
            sum[i] += f64::from(p[i]) * a;
        }
        weight += a;
    }
    if weight == 0.0 {
        return ([0.0; 3], 0.0);
    }
    (sum.map(|s| (s / weight) as f32), (weight / (px.len() / 4) as f64) as f32)
}

/// Junta las partes de la cara: `(color, cobertura, área, tinte)`.
pub fn blend(parts: &[([f32; 3], f32, f32, i32)]) -> Option<(u32, i32)> {
    let weight: f32 = parts.iter().map(|(_, c, a, _)| c * a).sum();
    if weight < MIN_COVER {
        return None;
    }
    let mut rgb = 0u32;
    for i in 0..3 {
        let v: f32 = parts.iter().map(|(p, c, a, _)| p[i] * c * a).sum::<f32>() / weight;
        rgb = rgb << 8 | v.round().clamp(0.0, 255.0) as u32;
    }
    let tint = parts.iter().max_by(|a, b| (a.1 * a.2).total_cmp(&(b.1 * b.2))).map_or(-1, |p| p.3);
    Some((rgb, tint))
}

impl Blocks {
    /// Con qué recursos se hizo la tabla de colores.
    pub fn version(&self) -> Option<u64> {
        self.version
    }

    /// Avanza un poco la preparación. `true` cuando la tabla está lista.
    pub fn step(&mut self, host: &dyn ClientHost) -> bool {
        let version = host.block_sprites_version();
        if self.version != Some(version) {
            *self = Blocks { version: Some(version), ..Blocks::default() };
            let states = host.block_states();
            for (ix, key) in host.block_keys().into_iter().enumerate() {
                self.todo.extend(states.states_of(key).into_iter().flat_map(|r| r.iter()).map(|s| (s, ix as u32)));
            }
        }
        if self.ready {
            return true;
        }
        if !self.todo.is_empty() {
            let from = self.todo.len().saturating_sub(STATES_PER_STEP);
            let part = self.todo.split_off(from);
            self.read_models(host, &part);
        } else if !self.raw.is_empty() {
            self.finish(host);
            self.ready = true;
        }
        self.ready
    }

    fn read_models(&mut self, host: &dyn ClientHost, part: &[(BlockState, u32)]) {
        let meta = host.block_states();
        let states: Vec<BlockState> = part.iter().map(|p| p.0).collect();
        for ((state, block), sprites) in part.iter().zip(host.block_sprites(&states)) {
            let name = BlockMetadata::name(&meta, state.block()).unwrap_or("");
            if let Some((kind, rgb)) = kind_by_name(name) {
                self.raw.push((*state, Raw::Done(Look { kind, rgb, tint: -1, block: *block })));
                continue;
            }
            let fallback = map_rgb(meta.map_color(*state).and_then(|id| meta.map_color_rgba(packed(id))));
            let parts: Vec<Part> = sprites
                .as_ref()
                .map(|s| {
                    s.sides[1]
                        .iter()
                        .map(|f| Part {
                            sprite: f.sprite,
                            area: ((f.rect[2] - f.rect[0]) * (f.rect[3] - f.rect[1])).abs(),
                            tint: f.tint_index,
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !parts.is_empty() {
                self.raw.push((*state, Raw::Faces(parts, *block, fallback)));
                continue;
            }
            // Sin cara de arriba: una planta... o algo que pinta su propia entidad (cofres, camas).
            let own_model = meta.has_block_entity(*state).unwrap_or(false)
                && !["sign", "banner", "head", "skull"].iter().any(|w| name.contains(w));
            let look = Look { kind: if own_model { Kind::Solid } else { Kind::Skip }, rgb: fallback, tint: -1, block: *block };
            self.raw.push((*state, Raw::Done(look)));
        }
    }

    fn finish(&mut self, host: &dyn ClientHost) {
        let mut wanted: Vec<SpriteRef> = Vec::new();
        let mut at: HashMap<(u32, u32), usize> = HashMap::new();
        for (_, raw) in &self.raw {
            if let Raw::Faces(parts, ..) = raw {
                for p in parts {
                    at.entry((p.sprite.array, p.sprite.layer)).or_insert_with(|| {
                        wanted.push(p.sprite);
                        wanted.len() - 1
                    });
                }
            }
        }
        let means: Vec<Option<([f32; 3], f32)>> = match host.sprite_pixels(&wanted) {
            Ok(px) => px.into_iter().map(|p| p.map(|p| average_rgba(&p))).collect(),
            Err(e) => {
                eprintln!("[world_map_waypoints] sin texturas para el mapa, se usa la paleta: {e}");
                Vec::new()
            }
        };
        for (state, raw) in std::mem::take(&mut self.raw) {
            let look = match raw {
                Raw::Done(l) => l,
                Raw::Faces(parts, block, fallback) => {
                    let known: Option<Vec<_>> = parts
                        .iter()
                        .map(|p| {
                            let (rgb, cover) = means.get(at[&(p.sprite.array, p.sprite.layer)]).copied().flatten()?;
                            Some((rgb, cover, p.area, p.tint))
                        })
                        .collect();
                    match known {
                        Some(k) => match blend(&k) {
                            Some((rgb, tint)) => Look { kind: Kind::Solid, rgb, tint, block },
                            None => NOTHING,
                        },
                        None => Look { kind: Kind::Solid, rgb: fallback, tint: -1, block },
                    }
                }
            };
            self.looks.insert(state, look);
        }
    }

    pub fn look(&self, state: BlockState) -> Look {
        self.looks.get(&state).copied().unwrap_or(NOTHING)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_is_the_average_of_what_can_be_seen() {
        let half = [200, 100, 0, 255, 9, 9, 9, 0];
        let (rgb, cover) = average_rgba(&half);
        assert_eq!((rgb, cover), ([200.0, 100.0, 0.0], 0.5));
        assert_eq!(average_rgba(&[1, 2, 3, 0]).1, 0.0);
        assert_eq!(blend(&[(rgb, cover, 1.0, 0)]), Some((0xC8_64_00, 0)));
        assert_eq!(blend(&[(rgb, cover, 0.25, 0)]), None, "casi todo agujero: se ve lo de abajo");
        assert_eq!(blend(&[([0.0; 3], 1.0, 0.25, -1), ([100.0; 3], 1.0, 0.75, 1)]), Some((0x4B_4B_4B, 1)));
        assert_eq!(blend(&[]), None);
    }

    #[test]
    fn fluids_and_air_are_known_by_name() {
        assert_eq!(kind_by_name("minecraft:kelp").unwrap().0, Kind::Water);
        assert_eq!(kind_by_name("minecraft:cave_air").unwrap().0, Kind::Skip);
        assert_eq!(kind_by_name("minecraft:stone"), None);
    }

    #[test]
    fn a_block_without_texture_uses_the_games_map_color() {
        assert_eq!((packed(0), packed(1), packed(61)), (2, 6, 246));
        assert_eq!(map_rgb(Some([1, 2, 3, 255])), 0x01_02_03);
        assert_eq!(map_rgb(Some([0; 4])), 0x808080);
        assert_eq!(map_rgb(None), 0x808080);
    }
}
