//! Reglas del sistema de fases (secciones 3, 4 y 6 del encargo), sin depender del juego.

/// Número de días (fases) de cada criatura; el quinto es el jefe.
pub const DAYS: u8 = 5;

/// Estadísticas de un enemigo en un día concreto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DayStats {
    pub health: f32,
    pub damage: f32,
    /// Escala respecto al tamaño original (1.0 = 100 %).
    pub scale: f32,
}

/// Descripción de una criatura: estadísticas base de los días 1-4, jefe y N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreatureSpec {
    pub id: &'static str,
    pub n: u32,
    pub base_health: f32,
    pub base_damage: f32,
    pub boss_health: f32,
    pub boss_damage: f32,
    pub boss_scale: f32,
    /// ¿Lleva bebés la oleada? (Zombie sí; Esqueleto no tiene).
    pub babies: bool,
}

pub const ZOMBIE: CreatureSpec = CreatureSpec {
    id: "zombie",
    n: 10,
    base_health: 20.0,
    base_damage: 2.0,
    boss_health: 200.0,
    boss_damage: 15.0,
    boss_scale: 3.0,
    babies: true,
};

/// Esqueleto: N = 10, la mitad con espada de hueso y la otra mitad con arco, sin bebés.
/// Jefe de 400 PV y 18 de daño con un hueso gigante.
pub const SKELETON: CreatureSpec = CreatureSpec {
    id: "skeleton",
    n: 10,
    base_health: 20.0,
    base_damage: 2.0,
    boss_health: 400.0,
    boss_damage: 18.0,
    boss_scale: 3.0,
    babies: false,
};

/// Criaturas con arenas jugables, en el orden del roadmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Creature {
    Zombie,
    Skeleton,
}

impl Creature {
    pub const ALL: [Creature; 2] = [Creature::Zombie, Creature::Skeleton];

    pub fn id(self) -> &'static str {
        match self {
            Creature::Zombie => "zombie",
            Creature::Skeleton => "skeleton",
        }
    }

    pub fn from_id(id: &str) -> Option<Creature> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }

    /// Índice para los paquetes de red.
    pub fn index(self) -> i32 {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0) as i32
    }

    pub fn from_index(i: i32) -> Creature {
        Self::ALL.get(i.max(0) as usize).copied().unwrap_or(Creature::Zombie)
    }

    /// Nombre visible.
    pub fn name(self) -> &'static str {
        match self {
            Creature::Zombie => "Zombie",
            Creature::Skeleton => "Esqueleto",
        }
    }

    /// Nombre del jefe del día 5.
    pub fn boss_name(self) -> &'static str {
        match self {
            Creature::Zombie => "Zombie colosal",
            Creature::Skeleton => "Esqueleto colosal",
        }
    }

    /// Entidad vanilla de sus enemigos.
    pub fn entity(self) -> &'static str {
        match self {
            Creature::Zombie => "minecraft:zombie",
            Creature::Skeleton => "minecraft:skeleton",
        }
    }

    /// Letra de sus niveles de arena (`mobs_arena:<letra>_d<día>_...`).
    pub fn letter(self) -> char {
        match self {
            Creature::Zombie => 'z',
            Creature::Skeleton => 's',
        }
    }

    pub fn from_letter(c: char) -> Option<Creature> {
        Self::ALL.into_iter().find(|k| k.letter() == c)
    }

    /// Bloque-objeto del trofeo.
    pub fn trophy(self) -> &'static str {
        match self {
            Creature::Zombie => "mobs_arena:trofeo_zombie",
            Creature::Skeleton => "mobs_arena:trofeo_esqueleto",
        }
    }

    /// Especificación con la N del fichero de configuración.
    pub fn spec(self) -> CreatureSpec {
        let (base, n) = match self {
            Creature::Zombie => (ZOMBIE, &ZOMBIE_N),
            Creature::Skeleton => (SKELETON, &SKELETON_N),
        };
        CreatureSpec { n: n.load(std::sync::atomic::Ordering::Relaxed), ..base }
    }
}

/// N de cada criatura leída del fichero de configuración.
static ZOMBIE_N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(ZOMBIE.n);
static SKELETON_N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(SKELETON.n);

/// Límites de N: con 30, el día 4 ya son 120 zombis.
pub const N_RANGE: (u32, u32) = (1, 30);

/// Fichero `config/mobs_arena-common.toml` que se crea si no existe.
pub const CONFIG_DEFAULT: &str = "# Mobs Arena\n\
# N: enemigos del día 1 de cada criatura. Los días 2, 3 y 4 traen 2N, 3N y 4N.\n\
# Entre 1 y 30. Se aplica al guardar el fichero, desde la siguiente oleada.\n\
zombie_n = 10\n\
skeleton_n = 10\n";

/// El Zombie con la N configurada.
pub fn zombie() -> CreatureSpec {
    Creature::Zombie.spec()
}

/// Lee `clave = N` del texto del fichero (TOML sencillo); si falta o no es válido, vale `default`.
pub fn parse_n(text: &str, key: &str, default: u32) -> u32 {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .and_then(|(_, v)| v.trim().parse::<u32>().ok())
        .map_or(default, |n| n.clamp(N_RANGE.0, N_RANGE.1))
}

pub fn parse_zombie_n(text: &str) -> u32 {
    parse_n(text, "zombie_n", ZOMBIE.n)
}

/// Aplica el texto del fichero de configuración.
pub fn apply_config(text: &str) {
    use std::sync::atomic::Ordering::Relaxed;
    ZOMBIE_N.store(parse_n(text, "zombie_n", ZOMBIE.n), Relaxed);
    SKELETON_N.store(parse_n(text, "skeleton_n", SKELETON.n), Relaxed);
}

/// Orden secuencial de criaturas; de momento solo se define el Zombie y se desbloquea el Skeleton.
pub const ORDER: [&str; 2] = ["zombie", "skeleton"];

/// Experiencia del jefe de la criatura `id`: 1000 la del primer jefe y 500 más por cada
/// criatura siguiente del orden (Esqueleto 1500, la tercera 2000...). La primera victoria
/// da la cantidad completa; las repeticiones, un 10 %.
pub fn boss_xp(id: &str, first_win: bool) -> u32 {
    let index = ORDER.iter().position(|c| *c == id).unwrap_or(0) as u32;
    let full = 1000 + 500 * index;
    if first_win { full } else { full / 10 }
}

/// Multiplicador de estadísticas respecto al día 1 (no acumulativo).
pub fn stat_multiplier(day: u8) -> f32 {
    match day {
        2 => 1.2,
        3 | 4 => 1.5,
        _ => 1.0,
    }
}

/// Escala de tamaño de los enemigos normales del día.
pub fn size_scale(day: u8) -> f32 {
    match day {
        3 | 4 => 1.2,
        _ => 1.0,
    }
}

/// Número de lados (puntos de aparición) del día; el jefe aparece de forma individual.
pub fn spawn_sides(day: u8) -> u8 {
    match day {
        1..=4 => day,
        _ => 1,
    }
}

impl CreatureSpec {
    /// Cantidad de enemigos del día: N, 2N, 3N, 4N y 1 jefe.
    pub fn enemy_count(&self, day: u8) -> u32 {
        match day {
            1..=4 => self.n * day as u32,
            5 => 1,
            _ => 0,
        }
    }

    /// Estadísticas de los enemigos normales (días 1-4) o del jefe (día 5).
    pub fn stats(&self, day: u8) -> DayStats {
        if day >= DAYS {
            return DayStats { health: self.boss_health, damage: self.boss_damage, scale: self.boss_scale };
        }
        let m = stat_multiplier(day);
        DayStats { health: self.base_health * m, damage: self.base_damage * m, scale: size_scale(day) }
    }

    /// Daño natural mínimo que debe garantizar el arma del día 4 (el del día 3).
    pub fn weapon_damage_floor(&self) -> f32 {
        self.stats(3).damage
    }
}

/// Baby Zombies del día: día × 10 % del total, sin añadir enemigos (día 5: ninguno).
pub fn baby_count(total: u32, day: u8) -> u32 {
    if !(1..=4).contains(&day) {
        return 0;
    }
    total * (day as u32 * 10) / 100
}

/// Reparte `total` enemigos entre `sides` puntos de aparición (los primeros lados reciben el resto).
pub fn split_among_sides(total: u32, sides: u8) -> Vec<u32> {
    let sides = sides.max(1) as u32;
    (0..sides).map(|i| total / sides + u32::from(i < total % sides)).collect()
}

/// Intervalo aleatorio del pisotón del jefe, en segundos.
pub const STOMP_INTERVAL_SECS: (u32, u32) = (12, 16);
pub const STOMP_RADIUS: f64 = 5.0;
pub const STOMP_DAMAGE: f32 = 6.0;
pub const STOMP_SLOWNESS_SECS: u32 = 2;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boss_xp_grows_per_creature_and_drops_on_replays() {
        assert_eq!(boss_xp("zombie", true), 1000);
        assert_eq!(boss_xp("zombie", false), 100);
        assert_eq!(boss_xp("skeleton", true), 1500);
        assert_eq!(boss_xp("skeleton", false), 150);
    }

    #[test]
    fn zombie_table_matches_the_brief() {
        let z = ZOMBIE;
        let counts: Vec<_> = (1..=5).map(|d| z.enemy_count(d)).collect();
        assert_eq!(counts, [10, 20, 30, 40, 1]);
        let hp: Vec<_> = (1..=5).map(|d| z.stats(d).health).collect();
        assert_eq!(hp, [20.0, 24.0, 30.0, 30.0, 200.0]);
        assert!((z.stats(2).damage - 2.4).abs() < 1e-6);
        assert_eq!(z.stats(3).damage, 3.0);
        assert_eq!(z.stats(5).damage, 15.0);
        let scale: Vec<_> = (1..=5).map(|d| z.stats(d).scale).collect();
        assert_eq!(scale, [1.0, 1.0, 1.2, 1.2, 3.0]);
        assert_eq!(z.weapon_damage_floor(), 3.0);
    }

    #[test]
    fn babies_are_part_of_the_wave() {
        let babies: Vec<_> = (1..=5).map(|d| baby_count(ZOMBIE.enemy_count(d), d)).collect();
        assert_eq!(babies, [1, 4, 9, 16, 0]);
    }

    #[test]
    fn spawn_split_keeps_the_total() {
        for day in 1..=4u8 {
            let total = ZOMBIE.enemy_count(day);
            let parts = split_among_sides(total, spawn_sides(day));
            assert_eq!(parts.len(), day as usize);
            assert_eq!(parts.iter().sum::<u32>(), total);
        }
    }

    #[test]
    fn zombie_n_from_the_config_file() {
        assert_eq!(parse_zombie_n(CONFIG_DEFAULT), 10);
        assert_eq!(parse_zombie_n("zombie_n = 15 # más"), 15);
        assert_eq!(parse_zombie_n("zombie_n=500"), 30);
        assert_eq!(parse_zombie_n("zombie_n = 0"), 1);
        assert_eq!(parse_zombie_n("zombie_n = muchos"), 10);
        assert_eq!(parse_zombie_n(""), 10);
        assert_eq!(parse_n(CONFIG_DEFAULT, "skeleton_n", 1), 10);
    }

    #[test]
    fn skeleton_table() {
        let s = SKELETON;
        let counts: Vec<_> = (1..=5).map(|d| s.enemy_count(d)).collect();
        assert_eq!(counts, [10, 20, 30, 40, 1]);
        assert_eq!(s.stats(5).health, 400.0);
        assert_eq!(s.stats(5).damage, 18.0);
        assert!(!s.babies);
    }

    #[test]
    fn creatures_round_trip() {
        for c in Creature::ALL {
            assert_eq!(Creature::from_id(c.id()), Some(c));
            assert_eq!(Creature::from_letter(c.letter()), Some(c));
            assert_eq!(Creature::from_index(c.index()), c);
            assert!(ORDER.contains(&c.id()));
        }
    }
}
