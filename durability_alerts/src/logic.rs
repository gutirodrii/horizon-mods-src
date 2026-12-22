//! Reglas puras del mod (sin host): categorías de objetos, umbrales y sistema antispam.
//! Todo lo que decide *cuándo* avisar vive aquí para poder probarlo sin arrancar el juego.

/// Los sitios que se vigilan: lo que llevas en las manos y puesto. Cada uno es una «identidad»
/// del antispam (hueco + tipo de objeto).
pub const SLOT_COUNT: usize = 6;
/// Los índices de los huecos de armadura (cabeza, pecho, piernas, pies).
pub const ARMOR_SLOTS: [usize; 4] = [2, 3, 4, 5];

/// Tipo de alerta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Se ha cruzado el umbral preventivo.
    Preventive,
    /// Se ha cruzado el umbral crítico.
    Critical,
}

/// Categoría de objeto que se puede activar o desactivar en los ajustes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Tools,
    Weapons,
    Ranged,
    Armor,
    ShieldElytra,
    Other,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::Tools,
        Category::Weapons,
        Category::Ranged,
        Category::Armor,
        Category::ShieldElytra,
        Category::Other,
    ];

    /// Clave del ajuste que la activa o desactiva.
    pub fn setting_key(self) -> &'static str {
        match self {
            Category::Tools => "cat_tools",
            Category::Weapons => "cat_weapons",
            Category::Ranged => "cat_ranged",
            Category::Armor => "cat_armor",
            Category::ShieldElytra => "cat_shield_elytra",
            Category::Other => "cat_other",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }
}

/// Categoría de un objeto por su id (`minecraft:diamond_pickaxe`). `in_armor_slot` dice que está
/// en un hueco de armadura: un objeto desconocido ahí cuenta como armadura (cascos de mods, etc.).
pub fn classify(id: &str, in_armor_slot: bool) -> Category {
    let path = id.rsplit(':').next().unwrap_or(id);
    let ends = |suffixes: &[&str]| suffixes.iter().any(|s| path.ends_with(s));
    let is = |names: &[&str]| names.contains(&path);
    if is(&["elytra", "shield"]) || path.ends_with("_shield") {
        Category::ShieldElytra
    } else if ends(&["_helmet", "_chestplate", "_leggings", "_boots"]) {
        Category::Armor
    } else if is(&["bow", "crossbow"]) || path.ends_with("_bow") {
        Category::Ranged
    } else if is(&["trident", "mace"]) || ends(&["_sword", "_spear"]) {
        Category::Weapons
    } else if is(&[
        "shears",
        "flint_and_steel",
        "fishing_rod",
        "brush",
        "carrot_on_a_stick",
        "warped_fungus_on_a_stick",
    ]) || ends(&["_pickaxe", "_axe", "_shovel", "_hoe"])
    {
        Category::Tools
    } else if in_armor_slot {
        Category::Armor
    } else {
        Category::Other
    }
}

/// Lo que dicen los ajustes, leído una vez por revisión.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub preventive_on: bool,
    pub critical_on: bool,
    /// Porcentaje de durabilidad restante en el que salta cada alerta (0 a 100).
    pub preventive_pct: f64,
    pub critical_pct: f64,
    /// Una casilla por `Category::ALL`.
    pub categories: [bool; 6],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            preventive_on: true,
            critical_on: true,
            preventive_pct: 20.0,
            critical_pct: 5.0,
            categories: [true; 6],
        }
    }
}

impl Config {
    pub fn category_on(&self, category: Category) -> bool {
        self.categories[category.index()]
    }
}

/// Lo que se ve de un objeto con durabilidad en un hueco.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// Id del objeto: junto con el hueco, su identidad.
    pub item: String,
    /// Durabilidad máxima del objeto (con los cambios de su pila).
    pub max: u32,
    /// Durabilidad que le queda.
    pub remaining: u32,
}

impl Reading {
    /// Durabilidad restante, de 0 a 100.
    pub fn percent(&self) -> f64 {
        if self.max == 0 {
            return 100.0;
        }
        f64::from(self.remaining.min(self.max)) * 100.0 / f64::from(self.max)
    }

    /// El porcentaje como se enseña: entero.
    pub fn percent_shown(&self) -> u32 {
        self.percent().round() as u32
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    item: String,
    max: u32,
    preventive_fired: bool,
    critical_fired: bool,
}

/// Memoria del antispam: por hueco, qué objeto había y qué alertas ya dio.
#[derive(Clone, Debug, Default)]
pub struct Tracker {
    entries: [Option<Entry>; SLOT_COUNT],
}

impl Tracker {
    /// Olvida todo (al salir de un mundo): al volver a entrar, cada objeto gastado avisa una vez.
    pub fn clear(&mut self) {
        self.entries = Default::default();
    }

    /// Mira el hueco `slot`: `None` si está vacío, su objeto no tiene durabilidad o su categoría
    /// está desactivada. Devuelve la alerta que acaba de saltar, si salta una.
    ///
    /// - Una alerta salta una vez cuando el objeto cruza su umbral (o al verlo ya por debajo).
    /// - Se rearma cuando el porcentaje vuelve a quedar por encima de ese umbral, o cuando el
    ///   hueco pasa a tener otro objeto (otro tipo o otra durabilidad máxima).
    /// - Cruzar el umbral crítico da solo la crítica, no también la preventiva.
    pub fn observe(&mut self, slot: usize, reading: Option<Reading>, config: &Config) -> Option<Level> {
        let Some(reading) = reading else {
            self.entries[slot] = None;
            return None;
        };
        let mut entry = match self.entries[slot].take() {
            Some(e) if e.item == reading.item && e.max == reading.max => e,
            _ => Entry {
                item: reading.item.clone(),
                max: reading.max,
                preventive_fired: false,
                critical_fired: false,
            },
        };
        let pct = reading.percent();
        if pct > config.preventive_pct {
            entry.preventive_fired = false;
        }
        if pct > config.critical_pct {
            entry.critical_fired = false;
        }
        let mut fired = None;
        if config.critical_on && pct <= config.critical_pct {
            if !entry.critical_fired {
                fired = Some(Level::Critical);
            }
            entry.critical_fired = true;
            // Estar en crítico es estar más allá de lo preventivo: no avisa luego por él.
            entry.preventive_fired = true;
        } else if config.preventive_on && pct <= config.preventive_pct && !entry.preventive_fired {
            entry.preventive_fired = true;
            fired = Some(Level::Preventive);
        }
        self.entries[slot] = Some(entry);
        fired
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(item: &str, max: u32, remaining: u32) -> Option<Reading> {
        Some(Reading { item: item.to_owned(), max, remaining })
    }

    const PICK: &str = "minecraft:diamond_pickaxe";

    #[test]
    fn classifies_the_listed_items() {
        let cases = [
            ("minecraft:diamond_pickaxe", Category::Tools),
            ("minecraft:iron_axe", Category::Tools),
            ("minecraft:stone_shovel", Category::Tools),
            ("minecraft:netherite_hoe", Category::Tools),
            ("minecraft:fishing_rod", Category::Tools),
            ("minecraft:shears", Category::Tools),
            ("minecraft:netherite_sword", Category::Weapons),
            ("minecraft:trident", Category::Weapons),
            ("minecraft:mace", Category::Weapons),
            ("minecraft:bow", Category::Ranged),
            ("minecraft:crossbow", Category::Ranged),
            ("minecraft:shield", Category::ShieldElytra),
            ("minecraft:elytra", Category::ShieldElytra),
            ("minecraft:diamond_helmet", Category::Armor),
            ("minecraft:iron_chestplate", Category::Armor),
            ("minecraft:leather_leggings", Category::Armor),
            ("minecraft:golden_boots", Category::Armor),
            ("minecraft:turtle_helmet", Category::Armor),
            ("minecraft:flint_and_steel", Category::Tools),
            ("minecraft:wolf_armor", Category::Other),
            ("mymod:ruby_pickaxe", Category::Tools),
        ];
        for (id, category) in cases {
            assert_eq!(classify(id, false), category, "{id}");
        }
    }

    #[test]
    fn a_pickaxe_is_not_an_axe_and_both_are_tools() {
        // `pickaxe` termina en `axe`: la regla exige el guion bajo, y los dos son herramientas.
        assert_eq!(classify("minecraft:pickaxe", false), Category::Other);
        assert_eq!(classify("minecraft:copper_axe", false), Category::Tools);
    }

    #[test]
    fn unknown_things_in_an_armor_slot_count_as_armor() {
        assert_eq!(classify("mymod:crown", true), Category::Armor);
        assert_eq!(classify("mymod:crown", false), Category::Other);
        // El elytra en el pecho sigue siendo elytra, no armadura.
        assert_eq!(classify("minecraft:elytra", true), Category::ShieldElytra);
    }

    #[test]
    fn percent_is_rounded_for_display_only() {
        let r = Reading { item: PICK.to_owned(), max: 1561, remaining: 78 };
        assert!((r.percent() - 4.9968).abs() < 0.001);
        assert_eq!(r.percent_shown(), 5);
        assert_eq!(Reading { item: PICK.to_owned(), max: 0, remaining: 0 }.percent(), 100.0);
    }

    #[test]
    fn alerts_once_when_crossing_each_threshold() {
        let cfg = Config::default();
        let mut t = Tracker::default();
        assert_eq!(t.observe(0, reading(PICK, 100, 50), &cfg), None);
        assert_eq!(t.observe(0, reading(PICK, 100, 21), &cfg), None);
        assert_eq!(t.observe(0, reading(PICK, 100, 20), &cfg), Some(Level::Preventive));
        // Sigue por debajo: no repite.
        assert_eq!(t.observe(0, reading(PICK, 100, 19), &cfg), None);
        assert_eq!(t.observe(0, reading(PICK, 100, 6), &cfg), None);
        assert_eq!(t.observe(0, reading(PICK, 100, 5), &cfg), Some(Level::Critical));
        assert_eq!(t.observe(0, reading(PICK, 100, 4), &cfg), None);
        assert_eq!(t.observe(0, reading(PICK, 100, 1), &cfg), None);
    }

    #[test]
    fn a_jump_straight_to_critical_gives_only_the_critical_alert() {
        let cfg = Config::default();
        let mut t = Tracker::default();
        assert_eq!(t.observe(0, reading(PICK, 100, 90), &cfg), None);
        assert_eq!(t.observe(0, reading(PICK, 100, 3), &cfg), Some(Level::Critical));
        assert_eq!(t.observe(0, reading(PICK, 100, 2), &cfg), None);
    }

    #[test]
    fn an_item_already_below_a_threshold_alerts_once_when_first_seen() {
        let cfg = Config::default();
        let mut t = Tracker::default();
        assert_eq!(t.observe(0, reading(PICK, 100, 10), &cfg), Some(Level::Preventive));
        assert_eq!(t.observe(0, reading(PICK, 100, 10), &cfg), None);
        let mut t = Tracker::default();
        assert_eq!(t.observe(0, reading(PICK, 100, 2), &cfg), Some(Level::Critical));
    }

    #[test]
    fn repairing_above_the_threshold_rearms_it() {
        let cfg = Config::default();
        let mut t = Tracker::default();
        assert_eq!(t.observe(0, reading(PICK, 100, 4), &cfg), Some(Level::Critical));
        // Reparada por encima de lo crítico pero aún en lo preventivo: ni avisa ni se olvida.
        assert_eq!(t.observe(0, reading(PICK, 100, 15), &cfg), None);
        assert_eq!(t.observe(0, reading(PICK, 100, 4), &cfg), Some(Level::Critical));
        // Reparada del todo: las dos se rearman.
        assert_eq!(t.observe(0, reading(PICK, 100, 90), &cfg), None);
        assert_eq!(t.observe(0, reading(PICK, 100, 19), &cfg), Some(Level::Preventive));
        assert_eq!(t.observe(0, reading(PICK, 100, 5), &cfg), Some(Level::Critical));
    }

    #[test]
    fn replacing_the_item_rearms_the_slot() {
        let cfg = Config::default();
        let mut t = Tracker::default();
        assert_eq!(t.observe(0, reading(PICK, 100, 4), &cfg), Some(Level::Critical));
        // Otro tipo de objeto, también gastado: avisa.
        assert_eq!(
            t.observe(0, reading("minecraft:iron_pickaxe", 250, 10), &cfg),
            Some(Level::Critical)
        );
        // Mismo tipo pero otra durabilidad máxima (otro objeto): avisa.
        assert_eq!(t.observe(0, reading("minecraft:iron_pickaxe", 500, 10), &cfg), Some(Level::Critical));
        // El hueco se vacía y se rellena con el mismo objeto gastado: avisa otra vez.
        assert_eq!(t.observe(0, None, &cfg), None);
        assert_eq!(t.observe(0, reading("minecraft:iron_pickaxe", 500, 10), &cfg), Some(Level::Critical));
    }

    #[test]
    fn two_slots_never_share_their_alerts() {
        let cfg = Config::default();
        let mut t = Tracker::default();
        assert_eq!(t.observe(0, reading(PICK, 100, 4), &cfg), Some(Level::Critical));
        // Otra pala del mismo tipo en la mano secundaria: su propia alerta.
        assert_eq!(t.observe(1, reading(PICK, 100, 4), &cfg), Some(Level::Critical));
        assert_eq!(t.observe(0, reading(PICK, 100, 3), &cfg), None);
        assert_eq!(t.observe(1, reading(PICK, 100, 3), &cfg), None);
        // Reparar una no rearma la otra.
        assert_eq!(t.observe(0, reading(PICK, 100, 100), &cfg), None);
        assert_eq!(t.observe(1, reading(PICK, 100, 3), &cfg), None);
    }

    #[test]
    fn disabled_alerts_stay_silent() {
        let mut cfg = Config { critical_on: false, ..Config::default() };
        let mut t = Tracker::default();
        // Sin crítica, un 3% sigue estando por debajo de lo preventivo.
        assert_eq!(t.observe(0, reading(PICK, 100, 3), &cfg), Some(Level::Preventive));
        cfg.preventive_on = false;
        let mut t = Tracker::default();
        assert_eq!(t.observe(0, reading(PICK, 100, 3), &cfg), None);
        cfg.critical_on = true;
        assert_eq!(t.observe(0, reading(PICK, 100, 3), &cfg), Some(Level::Critical));
    }

    #[test]
    fn thresholds_are_independent_and_editable() {
        let cfg = Config { preventive_pct: 50.0, critical_pct: 10.0, ..Config::default() };
        let mut t = Tracker::default();
        assert_eq!(t.observe(0, reading(PICK, 100, 51), &cfg), None);
        assert_eq!(t.observe(0, reading(PICK, 100, 50), &cfg), Some(Level::Preventive));
        assert_eq!(t.observe(0, reading(PICK, 100, 11), &cfg), None);
        assert_eq!(t.observe(0, reading(PICK, 100, 10), &cfg), Some(Level::Critical));
        // Subir el umbral crítico a mitad de partida no repite lo ya avisado.
        let wider = Config { critical_pct: 30.0, ..cfg };
        assert_eq!(t.observe(0, reading(PICK, 100, 10), &wider), None);
    }

    #[test]
    fn clearing_forgets_everything() {
        let cfg = Config::default();
        let mut t = Tracker::default();
        assert_eq!(t.observe(0, reading(PICK, 100, 4), &cfg), Some(Level::Critical));
        t.clear();
        assert_eq!(t.observe(0, reading(PICK, 100, 4), &cfg), Some(Level::Critical));
    }

    #[test]
    fn category_switches_are_read_by_index() {
        let mut cfg = Config::default();
        cfg.categories[Category::Armor.index()] = false;
        assert!(cfg.category_on(Category::Tools));
        assert!(!cfg.category_on(Category::Armor));
        let mut keys: Vec<_> = Category::ALL.iter().map(|c| c.setting_key()).collect();
        keys.dedup();
        assert_eq!(keys.len(), 6);
    }
}
