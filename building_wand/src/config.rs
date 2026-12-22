//! Los límites de la varita, configurables en `config/building_wand.toml`.
//!
//! El servidor es quien manda: aplica sus propios límites aunque el cliente anuncie otros. El
//! cliente usa los suyos solo para la previsualización.
use std::sync::Mutex;

/// Nombre del fichero dentro de `config/`.
pub const FILE: &str = "building_wand.toml";

/// Tope duro de cada límite: lo configurado se recorta a esto.
pub const HARD_MAX_BLOCKS: u32 = 4096;
pub const HARD_MAX_DISTANCE: u32 = 64;

/// El texto que se escribe si el fichero no existe.
pub const DEFAULT_TOML: &str = "\
# Building Wand: límites de la varita. El servidor aplica los suyos.

# Máximo de bloques por operación (1 a 4096).
max_blocks = 64

# Distancia máxima, en bloques, entre el jugador y cada bloque a colocar (1 a 64).
max_distance = 16

# Si se permite activar la opción «reemplazar bloques» (siempre empieza desactivada).
allow_replace = true
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_blocks: u32,
    pub max_distance: u32,
    pub allow_replace: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_blocks: 64,
            max_distance: 16,
            allow_replace: true,
        }
    }
}

impl Limits {
    /// Lee un TOML plano `clave = valor`. Lo que falta o no se entiende queda con su valor por
    /// defecto; los números se recortan a su rango.
    pub fn parse(text: &str) -> Limits {
        let mut out = Limits::default();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim().trim_matches('"'));
            match key {
                "max_blocks" => {
                    if let Ok(v) = value.parse::<u32>() {
                        out.max_blocks = v.clamp(1, HARD_MAX_BLOCKS);
                    }
                }
                "max_distance" => {
                    if let Ok(v) = value.parse::<u32>() {
                        out.max_distance = v.clamp(1, HARD_MAX_DISTANCE);
                    }
                }
                "allow_replace" => match value {
                    "true" => out.allow_replace = true,
                    "false" => out.allow_replace = false,
                    _ => {}
                },
                _ => {}
            }
        }
        out
    }
}

static CURRENT: Mutex<Option<Limits>> = Mutex::new(None);

/// Los límites en vigor.
pub fn limits() -> Limits {
    CURRENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .unwrap_or_default()
}

/// Guarda los límites leídos del fichero.
pub fn set(text: &str) {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Limits::parse(text));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_file_gives_the_default_limits() {
        assert_eq!(Limits::parse(DEFAULT_TOML), Limits::default());
        let l = Limits::default();
        assert_eq!((l.max_blocks, l.max_distance, l.allow_replace), (64, 16, true));
    }

    #[test]
    fn values_are_read_and_clamped() {
        let l = Limits::parse("max_blocks = 128\nmax_distance = 8 # cerca\nallow_replace = false");
        assert_eq!(
            l,
            Limits {
                max_blocks: 128,
                max_distance: 8,
                allow_replace: false
            }
        );
        let big = Limits::parse("max_blocks = 99999999\nmax_distance = 5000");
        assert_eq!(big.max_blocks, HARD_MAX_BLOCKS);
        assert_eq!(big.max_distance, HARD_MAX_DISTANCE);
        let zero = Limits::parse("max_blocks = 0\nmax_distance = 0");
        assert_eq!((zero.max_blocks, zero.max_distance), (1, 1));
    }

    #[test]
    fn garbage_keeps_the_defaults() {
        let l = Limits::parse("max_blocks = muchos\nloquesea\n= 4\nallow_replace = quizá");
        assert_eq!(l, Limits::default());
    }
}
