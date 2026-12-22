//! Configuración del servidor (`liftcraft-server.toml`): lectura sencilla y tolerante.
use crate::motion;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

/// Texto que se escribe si el archivo no existe.
pub const DEFAULT_TEXT: &str = "# Liftcraft: configuración del servidor.\n\
# Velocidad de crucero de los ascensores, en bloques por segundo (de 1.0 a 8.0).\n\
speed = 3.0\n\
# Movimiento fluido: la cabina se desliza como visualizaciones y los pasajeros viajan sentados.\n\
# Con false se mueve de bloque en bloque (a tirones) y los pasajeros van de pie.\n\
smooth = true\n\
# Altura del asiento sobre el suelo de la cabina (de -1.5 a 1.5). Si los pasajeros quedan hundidos\n\
# en el suelo o flotando durante el viaje, ajústalo (hacia arriba si están hundidos).\n\
seat_rise = 0.6\n";

static SPEED_BITS: AtomicU64 = AtomicU64::new(0);
/// 0: sin leer (fluido por defecto), 1: fluido, 2: por pasos.
static SMOOTH: AtomicU8 = AtomicU8::new(0);
static SEAT_BITS: AtomicU64 = AtomicU64::new(0);
/// Altura del asiento por defecto.
pub const DEFAULT_SEAT_RISE: f64 = 0.6;

/// Velocidad configurada (bloques por segundo); la de fábrica si nunca se leyó el archivo.
pub fn speed() -> f64 {
    match SPEED_BITS.load(Ordering::Relaxed) {
        0 => motion::DEFAULT_SPEED,
        bits => f64::from_bits(bits),
    }
}

/// Altura del asiento sobre el suelo de la cabina.
pub fn seat_rise() -> f64 {
    match SEAT_BITS.load(Ordering::Relaxed) {
        0 => DEFAULT_SEAT_RISE,
        bits => f64::from_bits(bits),
    }
}

/// Valor numérico de `seat_rise = <número>`, ajustado a lo permitido.
pub fn parse_seat_rise(text: &str) -> Option<f64> {
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((key, value)) = line.split_once('=') else { continue };
        if key.trim() != "seat_rise" {
            continue;
        }
        let value: f64 = value.trim().parse().ok()?;
        return value.is_finite().then(|| value.clamp(-1.5, 1.5));
    }
    None
}

/// ¿Movimiento fluido? Por defecto sí.
pub fn smooth() -> bool {
    SMOOTH.load(Ordering::Relaxed) != 2
}

/// Lee el archivo y aplica lo que entienda; lo demás se ignora. Devuelve la velocidad aplicada.
pub fn apply(text: &str) -> f64 {
    let speed = parse_speed(text).unwrap_or(motion::DEFAULT_SPEED);
    SPEED_BITS.store(speed.to_bits(), Ordering::Relaxed);
    // 0.0 tiene bits 0: se guarda como casi cero para distinguirlo de «sin leer».
    let rise = parse_seat_rise(text).unwrap_or(DEFAULT_SEAT_RISE);
    SEAT_BITS.store(if rise == 0.0 { f64::MIN_POSITIVE.to_bits() } else { rise.to_bits() }, Ordering::Relaxed);
    SMOOTH.store(if parse_smooth(text).unwrap_or(true) { 1 } else { 2 }, Ordering::Relaxed);
    speed
}

/// Valor de `smooth = true|false`.
pub fn parse_smooth(text: &str) -> Option<bool> {
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((key, value)) = line.split_once('=') else { continue };
        if key.trim() != "smooth" {
            continue;
        }
        return match value.trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
    }
    None
}

/// Valor de `speed = <número>` (con comentarios `#` y espacios), ajustado a lo permitido.
pub fn parse_speed(text: &str) -> Option<f64> {
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((key, value)) = line.split_once('=') else { continue };
        if key.trim() != "speed" {
            continue;
        }
        let value: f64 = value.trim().parse().ok()?;
        return value.is_finite().then(|| motion::clamp_speed(value));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_text_parses_to_the_default_speed() {
        assert_eq!(parse_speed(DEFAULT_TEXT), Some(motion::DEFAULT_SPEED));
    }

    #[test]
    fn values_are_read_and_clamped() {
        assert_eq!(parse_speed("speed = 5"), Some(5.0));
        assert_eq!(parse_speed("  speed=2.5   # lento"), Some(2.5));
        assert_eq!(parse_speed("speed = 99"), Some(motion::MAX_SPEED));
        assert_eq!(parse_speed("speed = 0.1"), Some(motion::MIN_SPEED));
    }

    #[test]
    fn garbage_is_ignored() {
        assert_eq!(parse_speed(""), None);
        assert_eq!(parse_speed("speed = rapido"), None);
        assert_eq!(parse_speed("speed = NaN"), None);
        assert_eq!(parse_speed("# speed = 7"), None);
        assert_eq!(parse_speed("other = 4"), None);
    }

    #[test]
    fn smooth_is_read_and_defaults_to_on() {
        assert_eq!(parse_smooth(DEFAULT_TEXT), Some(true));
        assert_eq!(parse_smooth("smooth = false"), Some(false));
        assert_eq!(parse_smooth("smooth = quizá"), None);
        assert_eq!(parse_smooth("speed = 3"), None);
        assert_eq!(parse_smooth("# smooth = false"), None);
    }

    #[test]
    fn seat_rise_is_read_and_clamped() {
        assert_eq!(parse_seat_rise(DEFAULT_TEXT), Some(DEFAULT_SEAT_RISE));
        assert_eq!(parse_seat_rise("seat_rise = -0.25"), Some(-0.25));
        assert_eq!(parse_seat_rise("seat_rise = 9"), Some(1.5));
        assert_eq!(parse_seat_rise("seat_rise = alto"), None);
        assert_eq!(parse_seat_rise("speed = 3"), None);
    }

    #[test]
    fn apply_sets_the_global_speed() {
        assert_eq!(apply("speed = 4.0"), 4.0);
        assert_eq!(speed(), 4.0);
        assert_eq!(apply("???"), motion::DEFAULT_SPEED);
        assert_eq!(speed(), motion::DEFAULT_SPEED);
    }
}
