//! La configuración de jugabilidad del imán, en `config/magnet_inventory.toml`.
//!
//! El servidor es quien mueve los objetos, así que aplica *su* fichero. El cliente lee el suyo solo
//! para el indicador del HUD y las chispas. Lo que falta o no se entiende queda con su valor por
//! defecto y los números se recortan a su rango.
use std::sync::Mutex;

/// Nombre del fichero dentro de `config/`.
pub const FILE: &str = "magnet_inventory.toml";

pub const MIN_RADIUS: u32 = 2;
pub const MAX_RADIUS: u32 = 12;
pub const DEFAULT_RADIUS: u32 = 6;

/// Velocidad base de atracción, en bloques por tick.
pub const MIN_SPEED: f64 = 0.05;
pub const MAX_SPEED: f64 = 1.0;
pub const DEFAULT_SPEED: f64 = 0.2;

/// El texto que se escribe si el fichero no existe.
pub const DEFAULT_TOML: &str = "\
# Magnet Inventory: configuracion del iman. El servidor aplica la suya.

# Activacion: \"manual\" (clic derecho para encender y apagar) o \"auto\" (siempre activo mientras
# el iman esta en la mano principal o secundaria).
activation = \"manual\"

# Radio de atraccion en bloques (2 a 12).
radius = 6

# Velocidad base de atraccion en bloques por tick (0.05 a 1.0). Aumenta algo al acercarse.
speed = 0.2

# Si tambien se atraen los orbes de experiencia.
attract_xp = false

# Si suena un tintineo suave al recoger objetos con el iman activo.
pickup_sound = true
";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// `true`: activo siempre que esté en una mano. `false`: se enciende con clic derecho.
    pub auto_activate: bool,
    pub radius: u32,
    pub speed: f64,
    pub attract_xp: bool,
    pub pickup_sound: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            auto_activate: false,
            radius: DEFAULT_RADIUS,
            speed: DEFAULT_SPEED,
            attract_xp: false,
            pickup_sound: true,
        }
    }
}

impl Config {
    /// Lee un TOML plano `clave = valor`.
    pub fn parse(text: &str) -> Config {
        let mut out = Config::default();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim().trim_matches('"'));
            match key {
                "activation" => match value.to_ascii_lowercase().as_str() {
                    "auto" | "automatic" | "automatico" => out.auto_activate = true,
                    "manual" => out.auto_activate = false,
                    _ => {}
                },
                "radius" => {
                    if let Ok(v) = value.parse::<f64>()
                        && v.is_finite()
                    {
                        out.radius = (v.round().max(0.0) as u32).clamp(MIN_RADIUS, MAX_RADIUS);
                    }
                }
                "speed" => {
                    if let Ok(v) = value.parse::<f64>()
                        && v.is_finite()
                    {
                        out.speed = v.clamp(MIN_SPEED, MAX_SPEED);
                    }
                }
                "attract_xp" => parse_bool(value, &mut out.attract_xp),
                "pickup_sound" => parse_bool(value, &mut out.pickup_sound),
                _ => {}
            }
        }
        out
    }
}

fn parse_bool(value: &str, slot: &mut bool) {
    match value {
        "true" => *slot = true,
        "false" => *slot = false,
        _ => {}
    }
}

static CURRENT: Mutex<Option<Config>> = Mutex::new(None);

/// La configuración en vigor.
pub fn current() -> Config {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_default()
}

/// Guarda la configuración leída del fichero.
pub fn set(text: &str) {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Config::parse(text));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_file_gives_the_default_config() {
        assert_eq!(Config::parse(DEFAULT_TOML), Config::default());
        let c = Config::default();
        assert_eq!(c.radius, 6, "radio por defecto del encargo");
        assert!(!c.attract_xp, "la experiencia empieza desactivada");
        assert!(!c.auto_activate, "por defecto es manual");
    }

    #[test]
    fn values_are_read() {
        let c = Config::parse(
            "activation = \"auto\"\nradius = 9\nspeed = 0.5 # rapido\nattract_xp = true\npickup_sound = false",
        );
        assert_eq!(
            c,
            Config { auto_activate: true, radius: 9, speed: 0.5, attract_xp: true, pickup_sound: false }
        );
    }

    #[test]
    fn radius_is_clamped_between_2_and_12() {
        assert_eq!(Config::parse("radius = 1").radius, 2);
        assert_eq!(Config::parse("radius = 0").radius, 2);
        assert_eq!(Config::parse("radius = -5").radius, 2);
        assert_eq!(Config::parse("radius = 2").radius, 2);
        assert_eq!(Config::parse("radius = 12").radius, 12);
        assert_eq!(Config::parse("radius = 13").radius, 12);
        assert_eq!(Config::parse("radius = 99999").radius, 12);
        assert_eq!(Config::parse("radius = 7.4").radius, 7);
    }

    #[test]
    fn speed_is_clamped() {
        assert_eq!(Config::parse("speed = 0").speed, MIN_SPEED);
        assert_eq!(Config::parse("speed = 50").speed, MAX_SPEED);
        assert_eq!(Config::parse("speed = 0.3").speed, 0.3);
    }

    #[test]
    fn garbage_keeps_the_defaults() {
        let c = Config::parse(
            "radius = muchos\nspeed = NaN\nloquesea\n= 4\nattract_xp = quizá\nactivation = \"raro\"",
        );
        assert_eq!(c, Config::default());
    }
}
