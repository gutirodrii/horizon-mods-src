//! La Lucidez (sección 3): fragmentos ganados al detectar anomalías y el nivel que dan.

/// Fragmentos necesarios para cada nivel, del 1 al 5.
pub const THRESHOLDS: [u32; 5] = [1, 3, 5, 8, 11];
/// Nivel máximo.
pub const MAX_LEVEL: u8 = 5;
/// Porcentaje de fragmentos que conserva la Máscara de Morfeo al despertar.
pub const MASK_KEEP_PERCENT: u32 = 20;

/// Nivel de lucidez con `fragments` fragmentos.
pub fn level(fragments: u32) -> u8 {
    THRESHOLDS.iter().filter(|t| fragments >= **t).count() as u8
}

/// Nombre del nivel, como en la tabla del encargo.
pub fn name(level: u8) -> &'static str {
    match level {
        0 => "Durmiente",
        1 => "Despertar",
        2 => "Soñador",
        3 => "Lúcido",
        4 => "Arquitecto",
        _ => "Despierto",
    }
}

/// Habilidad que desbloquea el nivel.
pub fn ability(level: u8) -> &'static str {
    match level {
        0 => "Nada. Eres carne de pesadilla.",
        1 => "Detectas anomalías a 10 bloques: se iluminan sutilmente.",
        2 => "Vuelas dentro del sueño y modificas los bloques a tu paso.",
        3 => "Invocas Recuerdos (aún dormido en esta versión).",
        4 => "Reescribes el terreno del sueño (aún dormido en esta versión).",
        _ => "Desafías al Soñador Despierto (aún dormido en esta versión).",
    }
}

/// Cuánto de la luna está llena: 0 sin fragmentos, 1 al llegar al nivel máximo.
pub fn moon_fill(fragments: u32) -> f32 {
    let max = THRESHOLDS[THRESHOLDS.len() - 1];
    (fragments.min(max) as f32) / (max as f32)
}

/// Fragmentos que se conservan para la noche siguiente.
pub fn carried(fragments: u32, mask: bool) -> u32 {
    if mask { fragments * MASK_KEEP_PERCENT / 100 } else { 0 }
}

/// Fragmentos que faltan para el siguiente nivel, o `None` en el máximo.
pub fn to_next(fragments: u32) -> Option<u32> {
    THRESHOLDS.iter().find(|t| fragments < **t).map(|t| t - fragments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_thresholds() {
        assert_eq!(level(0), 0);
        assert_eq!(level(1), 1);
        assert_eq!(level(2), 1);
        assert_eq!(level(3), 2);
        assert_eq!(level(7), 3);
        assert_eq!(level(8), 4);
        assert_eq!(level(11), 5);
        assert_eq!(level(500), MAX_LEVEL);
    }

    #[test]
    fn mask_keeps_twenty_percent() {
        assert_eq!(carried(10, true), 2);
        assert_eq!(carried(4, true), 0);
        assert_eq!(carried(10, false), 0);
    }

    #[test]
    fn moon_and_next() {
        assert_eq!(moon_fill(0), 0.0);
        assert_eq!(moon_fill(11), 1.0);
        assert_eq!(moon_fill(99), 1.0);
        assert_eq!(to_next(0), Some(1));
        assert_eq!(to_next(4), Some(1));
        assert_eq!(to_next(11), None);
        assert_eq!(name(2), "Soñador");
    }
}
