//! Equipamiento aleatorio del día 4 (sección 4): armas, armaduras y encantamientos compatibles.

/// Daño natural mínimo que debe conservar un enemigo armado: el del día 3 (3 puntos).
pub const MIN_EFFECTIVE_DAMAGE: f32 = 3.0;

/// Arma, con el daño total que da su modificador de ataque sumado a la base de la mano (1).
pub struct Weapon {
    pub item: &'static str,
    pub damage: f32,
    pub enchants: &'static [(&'static str, u8)],
}

const SWORD_ENCHANTS: &[(&str, u8)] = &[
    ("minecraft:sharpness", 5),
    ("minecraft:smite", 5),
    ("minecraft:bane_of_arthropods", 5),
    ("minecraft:knockback", 2),
    ("minecraft:fire_aspect", 2),
    ("minecraft:unbreaking", 3),
];
const AXE_ENCHANTS: &[(&str, u8)] = &[
    ("minecraft:sharpness", 5),
    ("minecraft:smite", 5),
    ("minecraft:bane_of_arthropods", 5),
    ("minecraft:efficiency", 5),
    ("minecraft:unbreaking", 3),
];

pub const WEAPONS: &[Weapon] = &[
    Weapon { item: "minecraft:wooden_sword", damage: 4.0, enchants: SWORD_ENCHANTS },
    Weapon { item: "minecraft:stone_sword", damage: 5.0, enchants: SWORD_ENCHANTS },
    Weapon { item: "minecraft:iron_sword", damage: 6.0, enchants: SWORD_ENCHANTS },
    Weapon { item: "minecraft:golden_sword", damage: 4.0, enchants: SWORD_ENCHANTS },
    Weapon { item: "minecraft:diamond_sword", damage: 7.0, enchants: SWORD_ENCHANTS },
    Weapon { item: "minecraft:wooden_axe", damage: 7.0, enchants: AXE_ENCHANTS },
    Weapon { item: "minecraft:stone_axe", damage: 9.0, enchants: AXE_ENCHANTS },
    Weapon { item: "minecraft:iron_axe", damage: 9.0, enchants: AXE_ENCHANTS },
    Weapon { item: "minecraft:diamond_axe", damage: 9.0, enchants: AXE_ENCHANTS },
];

/// Espada de hueso de los esqueletos de cuerpo a cuerpo: 4 + 1 de la mano = 5 de daño.
pub const BONE_SWORD: Weapon = Weapon { item: "mobs_arena:espada_de_hueso", damage: 5.0, enchants: SWORD_ENCHANTS };
/// Hueso gigante del jefe Esqueleto: solo aspecto, su daño es el del jefe.
pub const GIANT_BONE: &str = "mobs_arena:hueso_gigante";
pub const BOW: &str = "minecraft:bow";
const BOW_ENCHANTS: &[(&str, u8)] = &[
    ("minecraft:power", 5),
    ("minecraft:punch", 2),
    ("minecraft:flame", 1),
    ("minecraft:unbreaking", 3),
];

/// Piezas de armadura por hueco: 0 pies, 1 piernas, 2 pecho, 3 cabeza.
pub const ARMOR_SLOTS: usize = 4;
const MATERIALS: &[&str] = &["leather", "chainmail", "iron", "golden", "diamond"];
const PIECES: [&str; ARMOR_SLOTS] = ["boots", "leggings", "chestplate", "helmet"];

/// Encantamientos de armadura: (id, nivel máximo, familia exclusiva entre sí, huecos válidos).
const ARMOR_ENCHANTS: &[(&str, u8, u8, [bool; ARMOR_SLOTS])] = &[
    ("minecraft:protection", 4, 1, [true; 4]),
    ("minecraft:fire_protection", 4, 1, [true; 4]),
    ("minecraft:blast_protection", 4, 1, [true; 4]),
    ("minecraft:projectile_protection", 4, 1, [true; 4]),
    ("minecraft:unbreaking", 3, 0, [true; 4]),
    ("minecraft:thorns", 3, 0, [true; 4]),
    ("minecraft:feather_falling", 4, 0, [true, false, false, false]),
    ("minecraft:respiration", 3, 0, [false, false, false, true]),
    ("minecraft:aqua_affinity", 1, 0, [false, false, false, true]),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub item: String,
    pub enchants: Vec<(&'static str, u8)>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Loadout {
    pub weapon: Option<Piece>,
    /// Pies, piernas, pecho y cabeza.
    pub armor: [Option<Piece>; ARMOR_SLOTS],
}

/// Generador determinista (splitmix64) para repartir equipos sin depender del azar del juego.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15))
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

fn roll_enchants(rng: &mut Rng, pool: &[(&'static str, u8)]) -> Vec<(&'static str, u8)> {
    let mut chosen: Vec<(&'static str, u8)> = Vec::new();
    for _ in 0..rng.below(3) {
        let (name, max) = pool[rng.below(pool.len())];
        // Sharpness, Smite y Bane of Arthropods son excluyentes entre sí.
        let damage_family = |n: &str| matches!(n, "minecraft:sharpness" | "minecraft:smite" | "minecraft:bane_of_arthropods");
        if chosen.iter().any(|(n, _)| *n == name || (damage_family(n) && damage_family(name))) {
            continue;
        }
        chosen.push((name, 1 + rng.below(max as usize) as u8));
    }
    chosen
}

/// Equipo aleatorio de un enemigo del día 4. Siempre lleva arma; cada pieza de armadura
/// tiene un 50 % de aparecer, así que no todos van igual.
pub fn roll(seed: u64) -> Loadout {
    let mut rng = Rng::new(seed);
    let w = &WEAPONS[rng.below(WEAPONS.len())];
    let weapon = Some(Piece { item: w.item.to_owned(), enchants: roll_enchants(&mut rng, w.enchants) });
    Loadout { weapon, armor: roll_armor(&mut rng) }
}

/// Arma básica de un esqueleto (días 1-3): arco o espada de hueso, sin encantar.
pub fn skeleton_weapon(archer: bool) -> Piece {
    Piece { item: if archer { BOW } else { BONE_SWORD.item }.to_owned(), enchants: Vec::new() }
}

/// Equipo del día 4 de un esqueleto: su arma (arco o espada de hueso) encantada al azar y armadura.
pub fn roll_skeleton(seed: u64, archer: bool) -> Loadout {
    let mut rng = Rng::new(seed);
    let pool = if archer { BOW_ENCHANTS } else { BONE_SWORD.enchants };
    let weapon = Some(Piece { item: skeleton_weapon(archer).item, enchants: roll_enchants(&mut rng, pool) });
    Loadout { weapon, armor: roll_armor(&mut rng) }
}

/// Efectos del día 4 de una araña, que no puede llevar armas ni armadura.
pub const SPIDER_EFFECTS: [&str; 4] = ["minecraft:speed", "minecraft:strength", "minecraft:resistance", "minecraft:invisibility"];

/// Uno o dos efectos distintos al azar para una araña del día 4.
pub fn roll_spider_effects(seed: u64) -> Vec<&'static str> {
    let mut rng = Rng::new(seed);
    let first = rng.below(SPIDER_EFFECTS.len());
    let mut out = vec![SPIDER_EFFECTS[first]];
    if rng.chance(35) {
        out.push(SPIDER_EFFECTS[(first + 1 + rng.below(SPIDER_EFFECTS.len() - 1)) % SPIDER_EFFECTS.len()]);
    }
    out
}

/// Multiplicador del daño de las flechas por el encantamiento Poder (como el vanilla: +25 % por nivel +25 %).
pub fn power_bonus(piece: &Piece) -> f32 {
    piece.enchants.iter().find(|(n, _)| *n == "minecraft:power").map_or(1.0, |(_, l)| 1.0 + 0.25 * f32::from(*l + 1))
}

fn roll_armor(rng: &mut Rng) -> [Option<Piece>; ARMOR_SLOTS] {
    let material = MATERIALS[rng.below(MATERIALS.len())];
    let mut armor: [Option<Piece>; ARMOR_SLOTS] = Default::default();
    for slot in 0..ARMOR_SLOTS {
        if !rng.chance(50) {
            continue;
        }
        // Cada pieza puede ser de un material distinto.
        let material = if rng.chance(60) { material } else { MATERIALS[rng.below(MATERIALS.len())] };
        let pool: Vec<(&'static str, u8)> = ARMOR_ENCHANTS.iter().filter(|e| e.3[slot]).map(|e| (e.0, e.1)).collect();
        let mut enchants = roll_enchants(rng, &pool);
        // Una sola protección por pieza.
        let mut seen_protection = false;
        enchants.retain(|(n, _)| {
            let family = ARMOR_ENCHANTS.iter().find(|e| e.0 == *n).is_some_and(|e| e.2 == 1);
            let keep = !(family && seen_protection);
            seen_protection |= family;
            keep
        });
        armor[slot] = Some(Piece { item: format!("minecraft:{material}_{}", PIECES[slot]), enchants });
    }
    armor
}

/// Daño total del arma del equipo, o 0 si no lleva.
pub fn weapon_damage(piece: &Piece) -> f32 {
    WEAPONS.iter().chain([&BONE_SWORD]).find(|w| w.item == piece.item).map_or(0.0, |w| w.damage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapons_never_fall_below_the_day_three_damage() {
        for seed in 0..2000 {
            let l = roll(seed);
            let w = l.weapon.expect("siempre lleva arma");
            assert!(weapon_damage(&w) >= MIN_EFFECTIVE_DAMAGE, "{}", w.item);
        }
        assert!(WEAPONS.iter().all(|w| w.damage >= MIN_EFFECTIVE_DAMAGE));
    }

    #[test]
    fn enchantments_are_compatible() {
        for seed in 0..5000 {
            let l = roll(seed);
            let w = l.weapon.unwrap();
            let allowed = WEAPONS.iter().find(|x| x.item == w.item).unwrap().enchants;
            let mut dmg_family = 0;
            for (n, lvl) in &w.enchants {
                let max = allowed.iter().find(|(a, _)| a == n).unwrap_or_else(|| panic!("{n} no vale para {}", w.item)).1;
                assert!((1..=max).contains(lvl));
                dmg_family += matches!(*n, "minecraft:sharpness" | "minecraft:smite" | "minecraft:bane_of_arthropods") as u32;
            }
            assert!(dmg_family <= 1);
            for (slot, piece) in l.armor.iter().enumerate() {
                let Some(p) = piece else { continue };
                assert!(p.item.ends_with(PIECES[slot]));
                let protections = p.enchants.iter().filter(|(n, _)| ARMOR_ENCHANTS.iter().any(|e| e.0 == *n && e.2 == 1)).count();
                assert!(protections <= 1);
                for (n, _) in &p.enchants {
                    assert!(ARMOR_ENCHANTS.iter().any(|e| e.0 == *n && e.3[slot]), "{n} en {}", p.item);
                }
            }
        }
    }

    #[test]
    fn skeleton_loadouts() {
        for seed in 0..500 {
            let archer = roll_skeleton(seed, true).weapon.unwrap();
            assert_eq!(archer.item, BOW);
            assert!(archer.enchants.iter().all(|(n, _)| BOW_ENCHANTS.iter().any(|(b, _)| b == n)));
            let melee = roll_skeleton(seed, false).weapon.unwrap();
            assert_eq!(melee.item, BONE_SWORD.item);
            assert!(weapon_damage(&melee) >= MIN_EFFECTIVE_DAMAGE);
        }
        let p = Piece { item: BOW.into(), enchants: vec![("minecraft:power", 3)] };
        assert!((power_bonus(&p) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn spider_effects_are_distinct_and_all_appear() {
        let mut seen = std::collections::HashSet::new();
        for seed in 0..500 {
            let effects = roll_spider_effects(seed);
            assert!((1..=2).contains(&effects.len()));
            assert!(effects.len() == 1 || effects[0] != effects[1]);
            seen.extend(effects);
        }
        assert_eq!(seen.len(), SPIDER_EFFECTS.len());
    }

    #[test]
    fn loadouts_vary() {
        let distinct: std::collections::HashSet<_> = (0..40).map(|s| format!("{:?}", roll(s))).collect();
        assert!(distinct.len() > 20);
    }
}
