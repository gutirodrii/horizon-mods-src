//! Ajustes en `config/oniricraft-common.toml` (se releen al guardarlo).
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const DEFAULT: &str = "\
# Oniricraft
# Segundos reales con los que empieza cada sueño.
tiempo_inicial = 60
# Segundos que suma cada anomalía encontrada.
tiempo_por_anomalia = 30
# Jornadas de juego que recuerda el Inconsciente.
dias_registrados = 3
# Radio en bloques de la isla del sueño alrededor de la cama (12 a 52).
radio_sueno = 40
";

static DURATION_SECS: AtomicU32 = AtomicU32::new(60);
static BONUS_SECS: AtomicU32 = AtomicU32::new(30);
static DAYS: AtomicU32 = AtomicU32::new(3);
static RADIUS: AtomicU32 = AtomicU32::new(40);

/// Valor entero de `key = valor` en el texto, o `default`.
pub fn parse(text: &str, key: &str, default: u32) -> u32 {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(default)
}

pub fn apply(text: &str) {
    DURATION_SECS.store(parse(text, "tiempo_inicial", 60).clamp(20, 3600), Relaxed);
    BONUS_SECS.store(parse(text, "tiempo_por_anomalia", 30).clamp(0, 600), Relaxed);
    DAYS.store(parse(text, "dias_registrados", 3).clamp(1, 30), Relaxed);
    RADIUS.store(parse(text, "radio_sueno", 40).clamp(12, 52), Relaxed);
}

/// Tiempo inicial del sueño en ticks.
pub fn dream_ticks() -> u32 {
    DURATION_SECS.load(Relaxed) * 20
}

/// Ticks que suma cada anomalía encontrada.
pub fn bonus_ticks() -> u32 {
    BONUS_SECS.load(Relaxed) * 20
}

pub fn days_kept() -> usize {
    DAYS.load(Relaxed) as usize
}

pub fn radius() -> i32 {
    RADIUS.load(Relaxed) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys() {
        assert_eq!(parse(DEFAULT, "tiempo_inicial", 1), 60);
        assert_eq!(parse(DEFAULT, "tiempo_por_anomalia", 1), 30);
        assert_eq!(parse("radio_sueno = 20\n", "radio_sueno", 40), 20);
        assert_eq!(parse("# radio_sueno = 20\n", "radio_sueno", 40), 40);
        assert_eq!(parse("radio_sueno = x", "radio_sueno", 40), 40);
    }
}
