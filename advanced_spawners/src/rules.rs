//! Reglas puras del spawner (sin dependencias del juego): configuración, mejoras,
//! materiales y probabilidad de Extracción de almas. Todo se prueba con `cargo test`.

pub const RADIUS_START: i32 = 8;
pub const RADIUS_MIN: i32 = 4;
pub const RADIUS_MAX: i32 = 12;
pub const SPEED_MAX_LEVEL: u8 = 7;
pub const CAP_MAX_LEVEL: u8 = 3;
/// Fragmentos de spawn necesarios para fabricar un spawner.
pub const FRAGMENTS_PER_SPAWNER: u32 = 9;
/// Probabilidad base de conseguir un huevo por criatura eliminada.
pub const EGG_BASE_CHANCE: f64 = 0.05;

pub const AMETHYST: &str = "minecraft:amethyst_shard";
pub const FEATHER: &str = "minecraft:feather";
pub const PACKED_ICE: &str = "minecraft:packed_ice";
pub const HONEYCOMB: &str = "minecraft:honeycomb";
pub const ECHO_SHARD: &str = "minecraft:echo_shard";
pub const NETHERITE_INGOT: &str = "minecraft:netherite_ingot";

/// Materiales de cada nivel de velocidad (índice 0 = nivel I).
pub const SPEED_COSTS: [&[(&str, u32)]; 7] = [
    &[("minecraft:blaze_powder", 4)],
    &[("minecraft:blaze_powder", 6)],
    &[("minecraft:blaze_rod", 2)],
    &[("minecraft:blaze_rod", 3)],
    &[("minecraft:blaze_rod", 4)],
    &[("minecraft:magma_cream", 2)],
    &[("minecraft:magma_cream", 4), ("minecraft:netherite_scrap", 1)],
];

/// Materiales de cada nivel de capacidad (índice 0 = nivel I).
pub const CAP_COSTS: [&[(&str, u32)]; 3] = [
    &[("minecraft:emerald", 4)],
    &[("minecraft:diamond", 4)],
    &[(NETHERITE_INGOT, 1)],
];

pub const CHUNK_LOAD_COST: &[(&str, u32)] = &[(ECHO_SHARD, 1), (NETHERITE_INGOT, 1)];
const RADIUS_UP_COST: &[(&str, u32)] = &[(AMETHYST, 1)];
const RADIUS_DOWN_COST: &[(&str, u32)] = &[(FEATHER, 1)];
const FREEZE_COST: &[(&str, u32)] = &[(PACKED_ICE, 1)];
const PEACEFUL_COST: &[(&str, u32)] = &[(HONEYCOMB, 1)];

/// Todos los materiales que usa alguna mejora, sin repetir: lo que la interfaz cuenta en el
/// inventario del jugador. El orden es el del paquete de red (no cambiarlo sin subir versión).
pub const MATERIALS: [&str; 12] = [
    AMETHYST,
    FEATHER,
    "minecraft:blaze_powder",
    "minecraft:blaze_rod",
    "minecraft:magma_cream",
    "minecraft:netherite_scrap",
    "minecraft:emerald",
    "minecraft:diamond",
    NETHERITE_INGOT,
    PACKED_ICE,
    HONEYCOMB,
    ECHO_SHARD,
];

/// Una mejora concreta: lo que hace un material en la mano o un botón de la interfaz.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Upgrade {
    RadiusUp,
    RadiusDown,
    Speed,
    Capacity,
    Freeze,
    Peaceful,
    ChunkLoad,
}

impl Upgrade {
    pub const ALL: [Upgrade; 7] = [
        Upgrade::RadiusUp,
        Upgrade::RadiusDown,
        Upgrade::Speed,
        Upgrade::Capacity,
        Upgrade::Freeze,
        Upgrade::Peaceful,
        Upgrade::ChunkLoad,
    ];

    /// Número en el paquete de red (1..=7; 0 es «solo sincronizar»).
    pub fn code(self) -> i32 {
        Self::ALL.iter().position(|u| *u == self).map_or(0, |i| i as i32 + 1)
    }

    pub fn from_code(code: i32) -> Option<Self> {
        usize::try_from(code - 1).ok().and_then(|i| Self::ALL.get(i).copied())
    }

    /// Materiales de la siguiente aplicación; `None` si ya no se puede (máximo o instalada).
    pub fn cost(self, c: &SpawnerConfig) -> Option<&'static [(&'static str, u32)]> {
        match self {
            Upgrade::RadiusUp => (c.radius < RADIUS_MAX).then_some(RADIUS_UP_COST),
            Upgrade::RadiusDown => (c.radius > RADIUS_MIN).then_some(RADIUS_DOWN_COST),
            Upgrade::Speed => SPEED_COSTS.get(usize::from(c.speed_level)).copied(),
            Upgrade::Capacity => CAP_COSTS.get(usize::from(c.cap_level)).copied(),
            Upgrade::Freeze => (!c.freeze).then_some(FREEZE_COST),
            Upgrade::Peaceful => (!c.peaceful).then_some(PEACEFUL_COST),
            Upgrade::ChunkLoad => (!c.chunk_load).then_some(CHUNK_LOAD_COST),
        }
    }

    fn exhausted(self) -> Refusal {
        match self {
            Upgrade::RadiusUp => Refusal::RadiusAtMax,
            Upgrade::RadiusDown => Refusal::RadiusAtMin,
            Upgrade::Speed | Upgrade::Capacity => Refusal::MaxLevel,
            _ => Refusal::AlreadyInstalled,
        }
    }
}

/// Configuración completa de un spawner. Es lo que se guarda en el bloque y en el objeto
/// obtenido con Toque de Seda.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnerConfig {
    /// Criatura, p. ej. `minecraft:sheep`. `None` = spawner vacío.
    pub mob: Option<String>,
    /// NBT de la variante en SNBT (color de oveja, tipo de gato…); vacío si no hay.
    pub variant: String,
    pub radius: i32,
    pub speed_level: u8,
    pub cap_level: u8,
    pub freeze: bool,
    pub peaceful: bool,
    pub chunk_load: bool,
    /// Estado de activación (el último que tuvo, se conserva con Toque de Seda).
    pub active: bool,
}

impl Default for SpawnerConfig {
    fn default() -> Self {
        Self {
            mob: None,
            variant: String::new(),
            radius: RADIUS_START,
            speed_level: 0,
            cap_level: 0,
            freeze: false,
            peaceful: false,
            chunk_load: false,
            active: true,
        }
    }
}

/// Por qué no se aplicó un material.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// El spawner está vacío y el objeto no es un huevo.
    EmptySpawner,
    /// Ya tiene criatura.
    AlreadyConfigured,
    RadiusAtMax,
    RadiusAtMin,
    AlreadyInstalled,
    MaxLevel,
    /// El material no es el del siguiente nivel.
    WrongMaterial { need: Vec<(&'static str, u32)> },
    /// Faltan unidades en mano/inventario.
    Missing { need: Vec<(&'static str, u32)> },
    NotAMaterial,
}

/// Qué ha cambiado y qué hay que consumir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub consume: Vec<(&'static str, u32)>,
}

impl SpawnerConfig {
    pub fn interval_ticks(&self) -> u32 {
        (20 - 2 * u32::from(self.speed_level)) * 20
    }

    pub fn max_entities(&self) -> u32 {
        6 + 6 * u32::from(self.cap_level)
    }

    pub fn is_configured(&self) -> bool {
        self.mob.is_some()
    }

    /// Configura la criatura una sola vez.
    pub fn set_mob(&mut self, mob: &str, variant: &str) -> Result<(), Refusal> {
        if self.mob.is_some() {
            return Err(Refusal::AlreadyConfigured);
        }
        self.mob = Some(mob.to_owned());
        self.variant = variant.to_owned();
        Ok(())
    }

    /// Aplica el material `item` (con `have(id)` = unidades disponibles en mano + inventario).
    /// No modifica nada si devuelve `Err`.
    pub fn apply_material(&mut self, item: &str, have: &dyn Fn(&str) -> u32) -> Result<Applied, Refusal> {
        if self.mob.is_none() {
            return Err(Refusal::EmptySpawner);
        }
        let upgrade = self.upgrade_for(item)?;
        self.apply_upgrade(upgrade, have)
    }

    /// Qué mejora corresponde al material `item` en la mano.
    fn upgrade_for(&self, item: &str) -> Result<Upgrade, Refusal> {
        match item {
            AMETHYST => return Ok(Upgrade::RadiusUp),
            FEATHER => return Ok(Upgrade::RadiusDown),
            PACKED_ICE => return Ok(Upgrade::Freeze),
            HONEYCOMB => return Ok(Upgrade::Peaceful),
            ECHO_SHARD => return Ok(Upgrade::ChunkLoad),
            // El lingote sirve para capacidad III y para la carga de chunks: va a capacidad
            // solo cuando toca justo ese nivel.
            NETHERITE_INGOT if self.cap_level != CAP_MAX_LEVEL - 1 => return Ok(Upgrade::ChunkLoad),
            _ => {}
        }
        let uses = |costs: &[&[(&str, u32)]]| costs.iter().any(|c| c.iter().any(|(i, _)| *i == item));
        let (in_speed, in_cap) = (uses(&SPEED_COSTS), uses(&CAP_COSTS));
        let next_has = |u: Upgrade| u.cost(self).is_some_and(|c| c.iter().any(|(i, _)| *i == item));
        if in_speed && next_has(Upgrade::Speed) {
            return Ok(Upgrade::Speed);
        }
        if in_cap && next_has(Upgrade::Capacity) {
            return Ok(Upgrade::Capacity);
        }
        // Material de una mejora, pero no el de su siguiente nivel.
        let wrong = |u: Upgrade| match u.cost(self) {
            Some(c) => Refusal::WrongMaterial { need: c.to_vec() },
            None => Refusal::MaxLevel,
        };
        if in_cap {
            Err(wrong(Upgrade::Capacity))
        } else if in_speed {
            Err(wrong(Upgrade::Speed))
        } else {
            Err(Refusal::NotAMaterial)
        }
    }

    /// Aplica `upgrade` si se puede y hay materiales. No modifica nada si devuelve `Err`.
    pub fn apply_upgrade(&mut self, upgrade: Upgrade, have: &dyn Fn(&str) -> u32) -> Result<Applied, Refusal> {
        if self.mob.is_none() {
            return Err(Refusal::EmptySpawner);
        }
        let cost = upgrade.cost(self).ok_or_else(|| upgrade.exhausted())?;
        check_cost(cost, have)?;
        match upgrade {
            Upgrade::RadiusUp => self.radius += 1,
            Upgrade::RadiusDown => self.radius -= 1,
            Upgrade::Speed => self.speed_level += 1,
            Upgrade::Capacity => self.cap_level += 1,
            Upgrade::Freeze => self.freeze = true,
            Upgrade::Peaceful => self.peaceful = true,
            Upgrade::ChunkLoad => self.chunk_load = true,
        }
        Ok(Applied { consume: cost.to_vec() })
    }

    /// Nivel actual y máximo de una mejora, para dibujar sus marcas.
    pub fn level(&self, upgrade: Upgrade) -> (u32, u32) {
        let flag = |b: bool| (u32::from(b), 1);
        match upgrade {
            Upgrade::RadiusUp | Upgrade::RadiusDown => ((self.radius - RADIUS_MIN) as u32, (RADIUS_MAX - RADIUS_MIN) as u32),
            Upgrade::Speed => (u32::from(self.speed_level), u32::from(SPEED_MAX_LEVEL)),
            Upgrade::Capacity => (u32::from(self.cap_level), u32::from(CAP_MAX_LEVEL)),
            Upgrade::Freeze => flag(self.freeze),
            Upgrade::Peaceful => flag(self.peaceful),
            Upgrade::ChunkLoad => flag(self.chunk_load),
        }
    }

    /// Segundos entre generaciones.
    pub fn interval_secs(&self) -> u32 {
        self.interval_ticks() / 20
    }
}

fn check_cost(cost: &[(&'static str, u32)], have: &dyn Fn(&str) -> u32) -> Result<(), Refusal> {
    let missing: Vec<_> = cost.iter().copied().filter(|(i, n)| have(i) < *n).collect();
    if missing.is_empty() { Ok(()) } else { Err(Refusal::Missing { need: cost.to_vec() }) }
}

/// Probabilidad de conseguir el huevo de una criatura que ya dio `previous` huevos.
pub fn egg_chance(previous: u32) -> f64 {
    EGG_BASE_CHANCE / 2f64.powi(previous.min(1000) as i32)
}

/// Clave de contador de una criatura y sus campos de variante: misma clave = mismo huevo.
/// Los campos se ordenan para que no importe el orden en que se lean.
pub fn counter_key(mob: &str, fields: &[(String, String)]) -> String {
    let mut f: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
    f.sort();
    format!("{mob}|{}", f.join(","))
}

/// ¿Puede generar otra criatura? Nunca supera el máximo.
pub fn has_room(current: u32, config: &SpawnerConfig) -> bool {
    current < config.max_entities()
}

/// Avanza el temporizador un tick. Devuelve `true` cuando toca intentar una generación.
/// No acumula ciclos pendientes: al llegar al intervalo se reinicia siempre.
pub fn step_timer(elapsed: &mut u32, config: &SpawnerConfig) -> bool {
    *elapsed += 1;
    if *elapsed >= config.interval_ticks() {
        *elapsed = 0;
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> SpawnerConfig {
        let mut c = SpawnerConfig::default();
        c.set_mob("minecraft:sheep", "{Color:14b}").unwrap();
        c
    }
    fn plenty(_: &str) -> u32 {
        64
    }

    #[test]
    fn defaults_match_spec() {
        let c = cfg();
        assert_eq!((c.radius, c.interval_ticks(), c.max_entities()), (8, 400, 6));
    }

    #[test]
    fn mob_cannot_change() {
        let mut c = cfg();
        assert_eq!(c.set_mob("minecraft:cow", ""), Err(Refusal::AlreadyConfigured));
        assert_eq!(c.mob.as_deref(), Some("minecraft:sheep"));
    }

    #[test]
    fn empty_spawner_accepts_nothing() {
        let mut c = SpawnerConfig::default();
        assert_eq!(c.apply_material(AMETHYST, &plenty), Err(Refusal::EmptySpawner));
    }

    #[test]
    fn radius_clamps_without_consuming() {
        let mut c = cfg();
        for _ in 0..4 {
            assert!(c.apply_material(AMETHYST, &plenty).is_ok());
        }
        assert_eq!(c.radius, 12);
        assert_eq!(c.apply_material(AMETHYST, &plenty), Err(Refusal::RadiusAtMax));
        for _ in 0..8 {
            assert!(c.apply_material(FEATHER, &plenty).is_ok());
        }
        assert_eq!(c.radius, 4);
        assert_eq!(c.apply_material(FEATHER, &plenty), Err(Refusal::RadiusAtMin));
    }

    #[test]
    fn speed_levels_in_order_with_intervals() {
        let mut c = cfg();
        let order = [
            "minecraft:blaze_powder",
            "minecraft:blaze_powder",
            "minecraft:blaze_rod",
            "minecraft:blaze_rod",
            "minecraft:blaze_rod",
            "minecraft:magma_cream",
            "minecraft:magma_cream",
        ];
        let secs = [18, 16, 14, 12, 10, 8, 6];
        for (item, s) in order.iter().zip(secs) {
            c.apply_material(item, &plenty).unwrap();
            assert_eq!(c.interval_ticks(), s * 20);
        }
        assert_eq!(c.apply_material("minecraft:magma_cream", &plenty), Err(Refusal::MaxLevel));
    }

    #[test]
    fn cannot_skip_speed_levels() {
        let mut c = cfg();
        let r = c.apply_material("minecraft:blaze_rod", &plenty);
        assert!(matches!(r, Err(Refusal::WrongMaterial { .. })));
        assert_eq!(c.speed_level, 0);
    }

    #[test]
    fn insufficient_material_is_not_consumed() {
        let mut c = cfg();
        let r = c.apply_material("minecraft:blaze_powder", &|_| 3);
        assert!(matches!(r, Err(Refusal::Missing { .. })));
        assert_eq!(c.speed_level, 0);
    }

    #[test]
    fn level_seven_needs_both_materials() {
        let mut c = cfg();
        c.speed_level = 6;
        let only_cream = |i: &str| if i == "minecraft:magma_cream" { 4 } else { 0 };
        assert!(matches!(c.apply_material("minecraft:magma_cream", &only_cream), Err(Refusal::Missing { .. })));
        assert_eq!(c.speed_level, 6);
        let a = c.apply_material("minecraft:netherite_scrap", &plenty).unwrap();
        assert_eq!(c.speed_level, 7);
        assert_eq!(a.consume.len(), 2);
    }

    #[test]
    fn capacity_levels() {
        let mut c = cfg();
        c.apply_material("minecraft:emerald", &plenty).unwrap();
        assert_eq!(c.max_entities(), 12);
        c.apply_material("minecraft:diamond", &plenty).unwrap();
        assert_eq!(c.max_entities(), 18);
        c.apply_material(NETHERITE_INGOT, &plenty).unwrap();
        assert_eq!(c.max_entities(), 24);
        assert!(!c.chunk_load);
    }

    #[test]
    fn netherite_ingot_goes_to_chunk_load_before_capacity_three() {
        let mut c = cfg();
        // Con capacidad 0 el lingote no es de capacidad: es de carga de chunks.
        let r = c.apply_material(NETHERITE_INGOT, &plenty).unwrap();
        assert!(c.chunk_load);
        assert_eq!(r.consume.len(), 2);
    }

    #[test]
    fn specials_install_once() {
        let mut c = cfg();
        c.apply_material(PACKED_ICE, &plenty).unwrap();
        assert!(c.freeze);
        assert_eq!(c.apply_material(PACKED_ICE, &plenty), Err(Refusal::AlreadyInstalled));
        c.apply_material(HONEYCOMB, &plenty).unwrap();
        assert!(c.peaceful);
        assert_eq!(c.apply_material(HONEYCOMB, &plenty), Err(Refusal::AlreadyInstalled));
    }

    #[test]
    fn chunk_load_needs_both_items() {
        let mut c = cfg();
        let only_echo = |i: &str| if i == ECHO_SHARD { 1 } else { 0 };
        assert!(matches!(c.apply_material(ECHO_SHARD, &only_echo), Err(Refusal::Missing { .. })));
        assert!(!c.chunk_load);
        c.apply_material(ECHO_SHARD, &plenty).unwrap();
        assert!(c.chunk_load);
    }

    #[test]
    fn egg_chance_halves() {
        let expected = [0.05, 0.025, 0.0125, 0.00625, 0.003125, 0.0015625];
        for (n, e) in expected.iter().enumerate() {
            assert!((egg_chance(n as u32) - e).abs() < 1e-12);
        }
    }

    #[test]
    fn counter_keys_separate_variants() {
        let red = counter_key("minecraft:sheep", &[("Color".into(), "14".into())]);
        let white = counter_key("minecraft:sheep", &[("Color".into(), "0".into())]);
        assert_ne!(red, white);
        assert_ne!(red, counter_key("minecraft:zombie", &[]));
        let a = counter_key("m:x", &[("a".into(), "1".into()), ("b".into(), "2".into())]);
        let b = counter_key("m:x", &[("b".into(), "2".into()), ("a".into(), "1".into())]);
        assert_eq!(a, b);
    }

    #[test]
    fn timer_never_accumulates() {
        let c = cfg();
        let mut t = 0;
        let fires = (0..c.interval_ticks() * 3).filter(|_| step_timer(&mut t, &c)).count();
        assert_eq!(fires, 3);
    }

    #[test]
    fn upgrade_codes_roundtrip() {
        for u in Upgrade::ALL {
            assert_eq!(Upgrade::from_code(u.code()), Some(u));
        }
        assert_eq!(Upgrade::from_code(0), None);
        assert_eq!(Upgrade::from_code(8), None);
    }

    #[test]
    fn upgrade_buttons_follow_the_same_rules() {
        let mut c = cfg();
        assert_eq!(Upgrade::Speed.cost(&c), Some(SPEED_COSTS[0]));
        c.apply_upgrade(Upgrade::Speed, &plenty).unwrap();
        assert_eq!(c.speed_level, 1);
        let none = |_: &str| 0;
        assert!(matches!(c.apply_upgrade(Upgrade::Capacity, &none), Err(Refusal::Missing { .. })));
        assert_eq!(c.cap_level, 0);
        c.apply_upgrade(Upgrade::Freeze, &plenty).unwrap();
        assert_eq!(Upgrade::Freeze.cost(&c), None);
        assert_eq!(c.apply_upgrade(Upgrade::Freeze, &plenty), Err(Refusal::AlreadyInstalled));
        c.speed_level = SPEED_MAX_LEVEL;
        assert_eq!(c.apply_upgrade(Upgrade::Speed, &plenty), Err(Refusal::MaxLevel));
        assert_eq!(SpawnerConfig::default().apply_upgrade(Upgrade::Speed, &plenty), Err(Refusal::EmptySpawner));
    }

    #[test]
    fn radius_needs_its_material() {
        let mut c = cfg();
        assert!(matches!(c.apply_upgrade(Upgrade::RadiusUp, &|_| 0), Err(Refusal::Missing { .. })));
        assert_eq!(c.radius, RADIUS_START);
    }

    #[test]
    fn every_cost_uses_listed_materials() {
        let all = SPEED_COSTS.iter().chain(CAP_COSTS.iter()).chain([CHUNK_LOAD_COST, RADIUS_UP_COST, RADIUS_DOWN_COST, FREEZE_COST, PEACEFUL_COST].iter());
        for cost in all {
            for (id, _) in cost.iter() {
                assert!(MATERIALS.contains(id), "{id} no está en MATERIALS");
            }
        }
    }

    #[test]
    fn levels_for_display() {
        let mut c = cfg();
        assert_eq!(c.level(Upgrade::Speed), (0, 7));
        assert_eq!(c.level(Upgrade::RadiusUp), (4, 8));
        c.chunk_load = true;
        assert_eq!(c.level(Upgrade::ChunkLoad), (1, 1));
    }

    #[test]
    fn capacity_limit_is_hard() {
        let c = cfg();
        assert!(has_room(5, &c));
        assert!(!has_room(6, &c));
        assert!(!has_room(7, &c));
    }
}
