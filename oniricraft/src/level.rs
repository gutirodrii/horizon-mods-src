//! El Nivel de Soñador: la progresión entre noches. Cada anomalía detectada da experiencia; con
//! más nivel los sueños traen más anomalías (y más raras) y despiertas en ellos mejor equipado.
use crate::rng::Rng;

pub const MAX_LEVEL: u32 = 30;
/// Experiencia por cada noche soñada, encuentres algo o no.
pub const NIGHT_XP: u32 = 5;
/// Experiencia extra por encontrar todas las anomalías de un sueño.
pub const PERFECT_XP: u32 = 40;
/// Una especie nueva en el Registro vale este múltiplo de su experiencia.
pub const NEW_SPECIES_FACTOR: u32 = 2;

/// Experiencia total necesaria para alcanzar `level` (el nivel 1 no pide nada).
pub fn xp_for(level: u32) -> u32 {
    let l = level.clamp(1, MAX_LEVEL);
    15 * (l - 1) * (l + 2)
}

/// Nivel que da una experiencia total.
pub fn level(xp: u32) -> u32 {
    (1..=MAX_LEVEL).rev().find(|l| xp >= xp_for(*l)).unwrap_or(1)
}

/// Experiencia acumulada dentro del nivel actual y la que pide el siguiente (`None` en el máximo).
pub fn progress(xp: u32) -> (u32, Option<u32>) {
    let l = level(xp);
    if l >= MAX_LEVEL {
        return (xp - xp_for(l), None);
    }
    (xp - xp_for(l), Some(xp_for(l + 1) - xp_for(l)))
}

/// El rango que acompaña al nivel.
pub fn rank(level: u32) -> &'static str {
    match level {
        0..=4 => "Durmiente",
        5..=9 => "Sonámbulo",
        10..=14 => "Soñador",
        15..=19 => "Onironauta",
        20..=24 => "Lúcido",
        25..=29 => "Arquitecto",
        _ => "Despierto",
    }
}

/// Anomalías de un sueño: crecen con el nivel y con las horas sin dormir (sección 2.1).
pub fn anomaly_count(level: u32, awake_hours: u32) -> usize {
    let base = 4 + (level.min(MAX_LEVEL) + 1) / 3;
    let tired = match awake_hours {
        0..=11 => 0,
        12..=23 => 1,
        _ => 2,
    };
    (base.min(10) + tired).min(12) as usize
}

/// Calidad del equipo con el que despiertas en el sueño: 0 madera, 1 piedra, 2 hierro, 3 diamante.
pub fn gear_tier(level: u32) -> usize {
    match level {
        0..=4 => 0,
        5..=11 => 1,
        12..=19 => 2,
        _ => 3,
    }
}

/// Lo que desbloquea cada nivel, para la interfaz.
pub const PERKS: [(u32, &str); 9] = [
    (2, "+1 anomalía en cada sueño"),
    (5, "Rango Sonámbulo · equipo de piedra y malla"),
    (8, "+1 anomalía · más anomalías raras"),
    (10, "Rango Soñador"),
    (12, "Equipo de hierro"),
    (15, "Rango Onironauta · más legendarias"),
    (20, "Rango Lúcido · equipo de diamante"),
    (25, "Rango Arquitecto"),
    (30, "Rango Despierto"),
];

/// El equipo de un sueño: lo que llevas encima al abrir los ojos.
#[derive(Clone, Debug, PartialEq)]
pub struct Gear {
    pub weapon: String,
    /// Casco, pechera, grebas y botas (puede faltar alguna pieza).
    pub armor: [Option<String>; 4],
    pub food: (&'static str, i32),
    pub shield: bool,
}

const WEAPON_TIERS: [&str; 4] = ["wooden", "stone", "iron", "diamond"];
const ARMOR_TIERS: [&str; 4] = ["leather", "chainmail", "iron", "diamond"];
const ARMOR_PIECES: [&str; 4] = ["helmet", "chestplate", "leggings", "boots"];
const FOODS: [(&str, i32); 8] = [
    ("minecraft:bread", 6),
    ("minecraft:cooked_beef", 4),
    ("minecraft:baked_potato", 6),
    ("minecraft:apple", 6),
    ("minecraft:cooked_chicken", 5),
    ("minecraft:pumpkin_pie", 4),
    ("minecraft:golden_carrot", 4),
    ("minecraft:cookie", 12),
];

/// Un arma, una comida y una armadura al azar, de la calidad que toca al nivel (a veces un
/// escalón mejor o peor).
pub fn gear(rng: &mut Rng, level: u32) -> Gear {
    let base = gear_tier(level) as i32;
    let shift = |rng: &mut Rng| match rng.below(100) {
        0..=19 => 1,
        20..=34 => -1,
        _ => 0,
    };
    let weapon_tier = (base + shift(rng)).clamp(0, 3) as usize;
    let armor_tier = (base + shift(rng)).clamp(0, 3) as usize;
    let kind = if rng.chance(0.65) { "sword" } else { "axe" };
    let weapon = format!("minecraft:{}_{kind}", WEAPON_TIERS[weapon_tier]);
    // La armadura de oro aparece de vez en cuando en lugar de la de malla.
    let material = if armor_tier == 1 && rng.chance(0.4) { "golden" } else { ARMOR_TIERS[armor_tier] };
    let mut armor = [None, None, None, None];
    for (i, piece) in ARMOR_PIECES.iter().enumerate() {
        // La pechera nunca falta.
        if i == 1 || rng.chance(0.75) {
            armor[i] = Some(format!("minecraft:{material}_{piece}"));
        }
    }
    let food = FOODS[rng.below(FOODS.len() as u32) as usize];
    Gear { weapon, armor, food, shield: rng.chance(0.3) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_the_curve() {
        assert_eq!(level(0), 1);
        assert_eq!(xp_for(1), 0);
        assert_eq!(xp_for(2), 60);
        assert_eq!(level(59), 1);
        assert_eq!(level(60), 2);
        assert_eq!(level(u32::MAX), MAX_LEVEL);
        for l in 1..MAX_LEVEL {
            assert!(xp_for(l + 1) > xp_for(l));
        }
    }

    #[test]
    fn progress_within_level() {
        assert_eq!(progress(0), (0, Some(60)));
        assert_eq!(progress(70), (10, Some(xp_for(3) - 60)));
        assert_eq!(progress(xp_for(MAX_LEVEL) + 7), (7, None));
    }

    #[test]
    fn more_level_more_anomalies() {
        assert_eq!(anomaly_count(1, 0), 4);
        assert_eq!(anomaly_count(2, 0), 5);
        assert!(anomaly_count(30, 0) > anomaly_count(10, 0));
        assert!(anomaly_count(1, 30) > anomaly_count(1, 0));
        assert!(anomaly_count(30, 100) <= 12);
    }

    #[test]
    fn ranks_and_tiers() {
        assert_eq!(rank(1), "Durmiente");
        assert_eq!(rank(10), "Soñador");
        assert_eq!(rank(30), "Despierto");
        assert_eq!(gear_tier(1), 0);
        assert_eq!(gear_tier(20), 3);
    }

    #[test]
    fn gear_is_complete_and_varied() {
        let mut weapons = std::collections::HashSet::new();
        for seed in 0..60 {
            let g = gear(&mut Rng::new(seed), 1);
            assert!(g.weapon.ends_with("_sword") || g.weapon.ends_with("_axe"));
            assert!(g.armor[1].is_some(), "siempre hay pechera");
            assert!(g.food.1 > 0);
            // A nivel 1 nunca toca hierro ni diamante.
            assert!(g.weapon.contains("wooden") || g.weapon.contains("stone"), "{}", g.weapon);
            weapons.insert(g.weapon);
        }
        assert!(weapons.len() >= 3);
        assert!(gear(&mut Rng::new(1), 30).weapon.contains("diamond") || gear(&mut Rng::new(1), 30).weapon.contains("iron"));
    }
}
