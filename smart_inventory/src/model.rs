//! Lógica pura de Smart Inventory: no toca el juego. Describe un inventario como una lista de
//! casillas con pilas ya clasificadas por tipo (`Kind`) y calcula el contenido FINAL de cada
//! casilla para cada operación (ordenar, Quick Stack, Restock, Deposit All).
//!
//! Garantías que cubren los tests de este fichero:
//! - nunca se crea ni se pierde ningún objeto (los totales por tipo se conservan),
//! - ninguna casilla supera el máximo que admite,
//! - las casillas bloqueadas (o fijas, según la operación) no se tocan,
//! - el resultado solo depende del contenido, no del orden en que estaba (determinista).
use std::cmp::Ordering;

/// Identificador de un tipo de pila dentro de un `Inventory` (objeto + componentes + daño).
pub type Kind = usize;

/// Contenido de una casilla: tipo y cantidad.
pub type Cell = Option<(Kind, u32)>;

/// Categorías del encargo, en el orden en que salen al ordenar por categoría.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Blocks,
    Minerals,
    Tools,
    Weapons,
    Armor,
    Food,
    Potions,
    Materials,
    Other,
}

/// Datos del juego que hacen falta para clasificar un objeto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Existe un bloque con el mismo id que el objeto.
    pub block: bool,
    /// Tiene el componente de comida.
    pub food: bool,
    /// Tiene el componente de herramienta.
    pub tool: bool,
    /// Se equipa en una pieza de armadura (cabeza, torso, piernas, pies).
    pub armor: bool,
    /// Tiene contenido de poción.
    pub potion: bool,
}

const MINERAL_WORDS: [&str; 18] = [
    "ingot",
    "nugget",
    "diamond",
    "emerald",
    "lapis_lazuli",
    "coal",
    "charcoal",
    "redstone",
    "quartz",
    "amethyst_shard",
    "netherite_scrap",
    "raw_iron",
    "raw_gold",
    "raw_copper",
    "glowstone_dust",
    "copper",
    "iron",
    "gold",
];

const MATERIALS: [&str; 34] = [
    "stick",
    "string",
    "leather",
    "feather",
    "paper",
    "bone",
    "bone_meal",
    "slime_ball",
    "gunpowder",
    "blaze_rod",
    "blaze_powder",
    "ender_pearl",
    "ender_eye",
    "clay_ball",
    "brick",
    "nether_brick",
    "flint",
    "ink_sac",
    "glow_ink_sac",
    "rabbit_hide",
    "rabbit_foot",
    "phantom_membrane",
    "prismarine_shard",
    "prismarine_crystals",
    "shulker_shell",
    "nautilus_shell",
    "scute",
    "armadillo_scute",
    "breeze_rod",
    "heavy_core",
    "ghast_tear",
    "magma_cream",
    "spider_eye",
    "fermented_spider_eye",
];

fn path_of(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, path)| path)
}

/// Última palabra del id (`iron_sword` -> `sword`): agrupa por tipo de objeto sea cual sea el material.
pub fn type_token(id: &str) -> &str {
    let path = path_of(id);
    path.rsplit('_').next().unwrap_or(path)
}

fn ends_with_any(path: &str, words: &[&str]) -> bool {
    words.iter().any(|w| path == *w || path.ends_with(&format!("_{w}")))
}

/// Categoría de un objeto por su id y lo que el juego dice de él.
pub fn categorize(id: &str, facts: &Facts) -> Category {
    let path = path_of(id);
    if facts.potion || ends_with_any(path, &["potion"]) {
        return Category::Potions;
    }
    if facts.armor || ends_with_any(path, &["helmet", "chestplate", "leggings", "boots", "elytra", "shield"]) {
        return Category::Armor;
    }
    if ends_with_any(path, &["sword", "bow", "crossbow", "trident", "mace", "arrow", "spear"]) {
        return Category::Weapons;
    }
    if facts.tool
        || ends_with_any(
            path,
            &["pickaxe", "shovel", "hoe", "axe", "shears", "fishing_rod", "flint_and_steel", "brush", "spyglass"],
        )
    {
        return Category::Tools;
    }
    if facts.food {
        return Category::Food;
    }
    let mineral_stem = path.strip_suffix("_block").unwrap_or(path);
    let is_ore = path.ends_with("_ore") || path.starts_with("raw_");
    if is_ore || MINERAL_WORDS.iter().any(|w| mineral_stem == *w || mineral_stem.ends_with(&format!("_{w}"))) {
        // "iron_ingot", "raw_gold", "coal_ore", "gold_block"; pero no "iron_bars" ni "copper_door".
        if !facts.block || is_ore || path.ends_with("_block") {
            return Category::Minerals;
        }
    }
    if facts.block {
        return Category::Blocks;
    }
    if MATERIALS.contains(&path) || ends_with_any(path, &["dye", "powder", "shard", "template"]) {
        return Category::Materials;
    }
    Category::Other
}

/// Criterio de ordenación.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Criterion {
    Category,
    Name,
    Type,
    Count,
    Durability,
}

impl Criterion {
    pub const ALL: [Criterion; 5] =
        [Criterion::Category, Criterion::Name, Criterion::Type, Criterion::Count, Criterion::Durability];

    pub fn from_index(index: i32) -> Criterion {
        usize::try_from(index).ok().and_then(|i| Self::ALL.get(i).copied()).unwrap_or(Criterion::Category)
    }

    pub fn index(self) -> i32 {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0) as i32
    }

    pub fn next(self) -> Criterion {
        Self::ALL[(self.index() as usize + 1) % Self::ALL.len()]
    }
}

/// Un tipo de pila: lo que hace que dos pilas puedan juntarse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindInfo {
    /// `minecraft:iron_ingot`.
    pub id: String,
    /// Daño y componentes en forma canónica: distingue pilas del mismo objeto que no se apilan.
    pub variant: String,
    pub max_stack: u32,
    pub category: Category,
    pub damage: u32,
    /// 0 si el objeto no tiene durabilidad.
    pub max_damage: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    /// Inventario del jugador (principal y barra de acceso).
    Player,
    /// Casillas de almacenamiento del contenedor abierto.
    Container,
    /// Armadura, mano secundaria, crafteo...: nunca se tocan.
    Fixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotModel {
    pub region: Region,
    /// Bloqueada: ninguna operación automática la modifica.
    pub locked: bool,
    /// Su posición no cambia (barra de acceso fija, favoritos fijos): no se ordena ni se vacía,
    /// pero Restock puede completar su pila.
    pub pinned: bool,
    pub cell: Cell,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    pub kinds: Vec<KindInfo>,
    pub slots: Vec<SlotModel>,
    /// `cap[slot][kind]`: cuánto admite la casilla de ese tipo (0 = lo rechaza).
    pub cap: Vec<Vec<u32>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// No cambiaría nada.
    Nothing,
    /// Algo no cabe: no se hace nada.
    NoRoom,
}

/// Contenido final de cada casilla.
pub type Layout = Vec<Cell>;

impl Inventory {
    fn current(&self) -> Layout {
        self.slots.iter().map(|s| s.cell).collect()
    }

    fn limit(&self, slot: usize, kind: Kind) -> u32 {
        self.cap.get(slot).and_then(|row| row.get(kind)).copied().unwrap_or(0).min(self.kinds[kind].max_stack)
    }

    fn movable(&self, slot: usize, region: Region) -> bool {
        let s = &self.slots[slot];
        s.region == region && !s.locked && !s.pinned
    }

    fn finish(&self, layout: Layout) -> Result<Layout, PlanError> {
        if layout == self.current() { Err(PlanError::Nothing) } else { Ok(layout) }
    }

    /// Orden total de los tipos para un criterio. `total` es la cantidad que hay de cada uno.
    fn compare(&self, a: Kind, b: Kind, total: &[u32], crit: Criterion) -> Ordering {
        let (ka, kb) = (&self.kinds[a], &self.kinds[b]);
        let by_name = || {
            path_of(&ka.id)
                .cmp(path_of(&kb.id))
                .then_with(|| ka.id.cmp(&kb.id))
                .then_with(|| ka.variant.cmp(&kb.variant))
        };
        match crit {
            Criterion::Category => ka.category.cmp(&kb.category).then_with(by_name),
            Criterion::Name => by_name(),
            Criterion::Type => type_token(&ka.id)
                .cmp(type_token(&kb.id))
                .then_with(|| ka.category.cmp(&kb.category))
                .then_with(by_name),
            Criterion::Count => total[b].cmp(&total[a]).then_with(by_name),
            Criterion::Durability => {
                let left = |k: &KindInfo| k.max_damage.saturating_sub(k.damage);
                (ka.max_damage == 0)
                    .cmp(&(kb.max_damage == 0))
                    .then_with(|| ka.category.cmp(&kb.category))
                    .then_with(|| type_token(&ka.id).cmp(type_token(&kb.id)))
                    .then_with(|| ka.id.cmp(&kb.id))
                    .then_with(|| left(kb).cmp(&left(ka)))
                    .then_with(|| ka.variant.cmp(&kb.variant))
            }
        }
    }

    /// Ordena las casillas libres de `region`: agrupa por tipo, completa pilas y deja los huecos al final.
    pub fn sort(&self, region: Region, crit: Criterion) -> Result<Layout, PlanError> {
        let targets: Vec<usize> = (0..self.slots.len()).filter(|&i| self.movable(i, region)).collect();
        let mut total = vec![0u32; self.kinds.len()];
        for &i in &targets {
            if let Some((kind, count)) = self.slots[i].cell {
                total[kind] += count;
            }
        }
        let mut order: Vec<Kind> = (0..self.kinds.len()).filter(|&k| total[k] > 0).collect();
        order.sort_by(|&a, &b| self.compare(a, b, &total, crit));

        let mut layout = self.current();
        for &i in &targets {
            layout[i] = None;
        }
        let mut queue = order.into_iter().map(|k| (k, total[k]));
        let mut left = queue.next();
        for &i in &targets {
            let Some((kind, remaining)) = left else { break };
            let put = remaining.min(self.limit(i, kind));
            if put == 0 {
                continue;
            }
            layout[i] = Some((kind, put));
            left = if remaining > put { Some((kind, remaining - put)) } else { queue.next() };
        }
        if left.is_some() {
            return Err(PlanError::NoRoom);
        }
        self.finish(layout)
    }

    /// Mete `count` de `kind` en las casillas de `region` (primero pilas incompletas, luego huecos).
    /// Devuelve lo que sobra.
    fn put_into(&self, layout: &mut Layout, region: Region, kind: Kind, mut count: u32) -> u32 {
        for pass in 0..2 {
            for i in 0..self.slots.len() {
                if count == 0 {
                    return 0;
                }
                let s = &self.slots[i];
                if s.region != region || s.locked {
                    continue;
                }
                match (pass, layout[i]) {
                    (0, Some((k, have))) if k == kind => {
                        let room = self.limit(i, kind).saturating_sub(have);
                        let put = room.min(count);
                        if put > 0 {
                            layout[i] = Some((kind, have + put));
                            count -= put;
                        }
                    }
                    (1, None) => {
                        let put = self.limit(i, kind).min(count);
                        if put > 0 {
                            layout[i] = Some((kind, put));
                            count -= put;
                        }
                    }
                    _ => {}
                }
            }
        }
        count
    }

    fn deposit(&self, only_known: bool) -> Result<Layout, PlanError> {
        let mut layout = self.current();
        for i in 0..self.slots.len() {
            if !self.movable(i, Region::Player) {
                continue;
            }
            let Some((kind, count)) = layout[i] else { continue };
            if only_known && !layout.iter().enumerate().any(|(j, c)| {
                self.slots[j].region == Region::Container && matches!(c, Some((k, _)) if *k == kind)
            }) {
                continue;
            }
            let left = self.put_into(&mut layout, Region::Container, kind, count);
            layout[i] = (left > 0).then_some((kind, left));
        }
        self.finish(layout)
    }

    /// Quick Stack: lo que ya hay en el contenedor se deposita en él.
    pub fn quick_stack(&self) -> Result<Layout, PlanError> {
        self.deposit(true)
    }

    /// Deposit All: todo lo que se pueda guardar.
    pub fn deposit_all(&self) -> Result<Layout, PlanError> {
        self.deposit(false)
    }

    /// Restock: completa las pilas incompletas del jugador con lo que hay en el contenedor.
    pub fn restock(&self) -> Result<Layout, PlanError> {
        let mut layout = self.current();
        for i in 0..self.slots.len() {
            let s = &self.slots[i];
            if s.region != Region::Player || s.locked {
                continue;
            }
            let Some((kind, mut have)) = layout[i] else { continue };
            let limit = self.limit(i, kind);
            for j in 0..self.slots.len() {
                if have >= limit {
                    break;
                }
                let c = &self.slots[j];
                if c.region != Region::Container || c.locked {
                    continue;
                }
                if let Some((k, there)) = layout[j]
                    && k == kind
                {
                    let take = (limit - have).min(there);
                    layout[j] = (there > take).then_some((kind, there - take));
                    have += take;
                }
            }
            layout[i] = Some((kind, have));
        }
        self.finish(layout)
    }

    /// Comprueba que `layout` es una operación legal sobre este inventario: lo que se conserva y lo que no se toca.
    pub fn check(&self, layout: &Layout) -> Result<(), String> {
        if layout.len() != self.slots.len() {
            return Err("longitud distinta".into());
        }
        let mut before = vec![0u64; self.kinds.len()];
        let mut after = vec![0u64; self.kinds.len()];
        for (i, slot) in self.slots.iter().enumerate() {
            if let Some((k, n)) = slot.cell {
                before[k] += u64::from(n);
            }
            if let Some((k, n)) = layout[i] {
                after[k] += u64::from(n);
                if n == 0 || n > self.limit(i, k) {
                    return Err(format!("casilla {i}: {n} supera el límite {}", self.limit(i, k)));
                }
            }
            if (slot.locked || slot.region == Region::Fixed) && layout[i] != slot.cell {
                return Err(format!("casilla {i} bloqueada o fija modificada"));
            }
        }
        if before != after {
            return Err("los totales por tipo cambian".into());
        }
        Ok(())
    }
}

/// Texto canónico (independiente del orden de inserción) de un valor NBT, para distinguir variantes.
pub fn canon_tag(tag: &mod_api::Tag, out: &mut String) {
    use mod_api::Tag;
    match tag {
        Tag::Compound(map) => {
            let mut entries: Vec<(String, &Tag)> = map.iter().map(|(k, v)| (String::from_utf16_lossy(&k.0), v)).collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            out.push('{');
            for (key, value) in entries {
                out.push_str(&key);
                out.push('=');
                canon_tag(value, out);
                out.push(',');
            }
            out.push('}');
        }
        Tag::List(values) => {
            out.push('[');
            for value in values {
                canon_tag(value, out);
                out.push(',');
            }
            out.push(']');
        }
        Tag::String(s) => {
            out.push('"');
            out.push_str(&String::from_utf16_lossy(&s.0));
            out.push('"');
        }
        other => out.push_str(&format!("{other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(id: &str, max_stack: u32) -> KindInfo {
        let facts = Facts { block: !id.contains("ingot") && !id.contains("sword") && !id.contains("torch"), ..Facts::default() };
        KindInfo {
            id: id.into(),
            variant: String::new(),
            max_stack,
            category: categorize(id, &facts),
            damage: 0,
            max_damage: if id.contains("sword") { 1561 } else { 0 },
        }
    }

    /// Inventario de prueba: `player` casillas del jugador y `container` del contenedor.
    fn inv(kinds: &[(&str, u32)], player: &[Cell], container: &[Cell]) -> Inventory {
        let mut slots = Vec::new();
        let mut cap = Vec::new();
        for (region, cells) in [(Region::Container, container), (Region::Player, player)] {
            for cell in cells {
                slots.push(SlotModel { region, locked: false, pinned: false, cell: *cell });
                cap.push(kinds.iter().map(|(_, m)| *m).collect());
            }
        }
        Inventory { kinds: kinds.iter().map(|(id, m)| kind(id, *m)).collect(), slots, cap }
    }

    fn apply(inv: &Inventory, layout: &Layout) -> Inventory {
        let mut next = inv.clone();
        for (slot, cell) in next.slots.iter_mut().zip(layout) {
            slot.cell = *cell;
        }
        next
    }

    const IRON: Kind = 0;
    const TORCH: Kind = 1;
    const SWORD: Kind = 2;
    const DIRT: Kind = 3;
    const KINDS: [(&str, u32); 4] =
        [("minecraft:iron_ingot", 64), ("minecraft:torch", 64), ("minecraft:iron_sword", 1), ("minecraft:dirt", 64)];

    #[test]
    fn quick_stack_example_from_the_brief() {
        // Cofre con 32 lingotes; el jugador lleva 15: pasan todos al cofre.
        let i = inv(&KINDS, &[Some((IRON, 15)), Some((DIRT, 10)), None], &[Some((IRON, 32)), None]);
        let layout = i.quick_stack().unwrap();
        i.check(&layout).unwrap();
        assert_eq!(layout[0], Some((IRON, 47)), "se completa la pila del cofre");
        assert_eq!(layout[2], None, "los lingotes salen del inventario");
        assert_eq!(layout[3], Some((DIRT, 10)), "lo que no existe en el cofre se queda");
    }

    #[test]
    fn quick_stack_fills_partial_stacks_before_empty_slots() {
        let i = inv(&KINDS, &[Some((IRON, 60))], &[None, Some((IRON, 60)), Some((IRON, 62))]);
        let layout = i.quick_stack().unwrap();
        i.check(&layout).unwrap();
        // 60 -> cofre: +4 a la segunda, +2 a la tercera, 54 a la primera vacía.
        assert_eq!(&layout[..3], &[Some((IRON, 54)), Some((IRON, 64)), Some((IRON, 64))]);
        assert_eq!(layout[3], None);
    }

    #[test]
    fn quick_stack_leaves_what_does_not_fit() {
        let i = inv(&KINDS, &[Some((IRON, 30))], &[Some((IRON, 60)), Some((DIRT, 64))]);
        let layout = i.quick_stack().unwrap();
        i.check(&layout).unwrap();
        assert_eq!(layout[0], Some((IRON, 64)));
        assert_eq!(layout[2], Some((IRON, 26)), "el resto vuelve a la casilla de origen");
    }

    #[test]
    fn restock_example_from_the_brief() {
        // 32 antorchas en mano, 40 en el cofre: se recuperan 32 (hasta 64) o, con tope 56, 24.
        let kinds = [("minecraft:iron_ingot", 64), ("minecraft:torch", 56)];
        let i = inv(&kinds, &[Some((TORCH, 32))], &[Some((TORCH, 40))]);
        let layout = i.restock().unwrap();
        i.check(&layout).unwrap();
        assert_eq!(layout[1], Some((TORCH, 56)));
        assert_eq!(layout[0], Some((TORCH, 16)), "quedan 40 - 24 en el cofre");
    }

    #[test]
    fn restock_takes_from_several_chest_stacks() {
        let i = inv(&KINDS, &[Some((TORCH, 10))], &[Some((TORCH, 20)), Some((TORCH, 40)), Some((IRON, 5))]);
        let layout = i.restock().unwrap();
        i.check(&layout).unwrap();
        assert_eq!(layout[3], Some((TORCH, 64)));
        assert_eq!(layout[0], None);
        assert_eq!(layout[1], Some((TORCH, 6)));
        assert_eq!(layout[2], Some((IRON, 5)));
    }

    #[test]
    fn restock_skips_locked_slots_but_not_pinned_ones() {
        let mut i = inv(&KINDS, &[Some((TORCH, 10)), Some((TORCH, 10))], &[Some((TORCH, 200 - 100))]);
        i.slots[1].locked = true;
        i.slots[2].pinned = true;
        let layout = i.restock().unwrap();
        i.check(&layout).unwrap();
        assert_eq!(layout[1], Some((TORCH, 10)), "bloqueada: intacta");
        assert_eq!(layout[2], Some((TORCH, 64)), "fija: se completa sin moverla");
    }

    #[test]
    fn nothing_to_do_is_reported() {
        let i = inv(&KINDS, &[Some((DIRT, 3))], &[Some((IRON, 3))]);
        assert_eq!(i.quick_stack(), Err(PlanError::Nothing));
        assert_eq!(i.restock(), Err(PlanError::Nothing));
        let nothing = inv(&KINDS, &[None], &[None]);
        assert_eq!(nothing.deposit_all(), Err(PlanError::Nothing));
        assert_eq!(nothing.sort(Region::Player, Criterion::Name), Err(PlanError::Nothing));
    }

    #[test]
    fn deposit_all_moves_everything_that_fits() {
        let i = inv(&KINDS, &[Some((IRON, 5)), Some((DIRT, 64)), Some((SWORD, 1))], &[Some((DIRT, 30)), None]);
        let layout = i.deposit_all().unwrap();
        i.check(&layout).unwrap();
        // Solo caben 2 casillas: 34 de tierra completan la pila y el resto + lingotes ocupan el hueco.
        assert_eq!(layout[0], Some((DIRT, 64)));
        assert_eq!(layout[1], Some((IRON, 5)));
        assert_eq!(layout[2], None);
        assert_eq!(layout[3], Some((DIRT, 30)), "30 de tierra no caben: se quedan");
        assert_eq!(layout[4], Some((SWORD, 1)));
    }

    #[test]
    fn locked_and_pinned_slots_do_not_move() {
        let four = [Some((IRON, 5)), Some((IRON, 5)), Some((IRON, 5)), Some((IRON, 5))];
        let mut i = inv(&KINDS, &four, &[None, None]);
        i.slots[4].locked = true;
        i.slots[5].pinned = true;
        let layout = i.deposit_all().unwrap();
        i.check(&layout).unwrap();
        assert_eq!(layout[4], Some((IRON, 5)));
        assert_eq!(layout[5], Some((IRON, 5)));
        assert_eq!(layout[0], Some((IRON, 10)), "lo suelto se agrupa en el cofre");
        let layout = i.sort(Region::Player, Criterion::Name).unwrap();
        i.check(&layout).unwrap();
        assert_eq!(&layout[2..], &[Some((IRON, 10)), None, Some((IRON, 5)), Some((IRON, 5))]);
    }

    #[test]
    fn sort_merges_partial_stacks_before_using_empty_slots() {
        let i = inv(&KINDS, &[], &[Some((IRON, 20)), None, Some((DIRT, 5)), Some((IRON, 50)), Some((DIRT, 5))]);
        let layout = i.sort(Region::Container, Criterion::Name).unwrap();
        i.check(&layout).unwrap();
        assert_eq!(layout, vec![Some((DIRT, 10)), Some((IRON, 64)), Some((IRON, 6)), None, None]);
    }

    #[test]
    fn sort_by_every_criterion_is_idempotent_and_conserving() {
        let cells = [
            Some((SWORD, 1)),
            Some((IRON, 17)),
            None,
            Some((DIRT, 64)),
            Some((TORCH, 3)),
            Some((IRON, 60)),
            Some((DIRT, 2)),
        ];
        let i = inv(&KINDS, &cells, &[]);
        for crit in Criterion::ALL {
            let layout = i.sort(Region::Player, crit).unwrap();
            i.check(&layout).unwrap();
            let again = apply(&i, &layout);
            assert_eq!(again.sort(Region::Player, crit), Err(PlanError::Nothing), "{crit:?}: ordenar dos veces no cambia nada");
        }
    }

    #[test]
    fn sort_order_by_category_and_count() {
        let i = inv(&KINDS, &[Some((SWORD, 1)), Some((IRON, 10)), Some((DIRT, 3)), Some((TORCH, 7))], &[]);
        let by_cat = i.sort(Region::Player, Criterion::Category).unwrap();
        // bloques (tierra) < minerales (lingote) < armas (espada) < otros (antorcha del helper)
        let kinds: Vec<Kind> = by_cat.iter().flatten().map(|(k, _)| *k).collect();
        assert_eq!(kinds, vec![DIRT, IRON, SWORD, TORCH]);
        let by_count = i.sort(Region::Player, Criterion::Count).unwrap();
        let counts: Vec<u32> = by_count.iter().flatten().map(|(_, n)| *n).collect();
        assert_eq!(counts, vec![10, 7, 3, 1]);
    }

    #[test]
    fn same_content_in_any_order_gives_the_same_layout() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..200 {
            let mut cells: Vec<Cell> = (0..12)
                .map(|_| match rnd(5) {
                    0 => None,
                    k => {
                        let kind = (k - 1) as usize;
                        Some((kind, if kind == SWORD { 1 } else { 1 + rnd(64) as u32 }))
                    }
                })
                .collect();
            let a = inv(&KINDS, &cells, &[]);
            for i in (1..cells.len()).rev() {
                cells.swap(i, rnd(i as u64 + 1) as usize);
            }
            let b = inv(&KINDS, &cells, &[]);
            for crit in Criterion::ALL {
                let (la, lb) = (a.sort(Region::Player, crit), b.sort(Region::Player, crit));
                match (la, lb) {
                    (Ok(la), Ok(lb)) => {
                        a.check(&la).unwrap();
                        assert_eq!(la, lb, "{crit:?}");
                    }
                    (Err(_), Err(_)) => {}
                    // Uno de los dos ya estaba ordenado: el otro debe dar el mismo resultado final.
                    (Ok(l), Err(_)) => assert_eq!(l, b.current(), "{crit:?}"),
                    (Err(_), Ok(l)) => assert_eq!(l, a.current(), "{crit:?}"),
                }
            }
        }
    }

    #[test]
    fn random_operations_never_create_or_lose_items() {
        let mut seed = 0xD1B5_4A32_D192_ED03u64;
        let mut rnd = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..500 {
            let cell = |rnd: &mut dyn FnMut(u64) -> u64| -> Cell {
                match rnd(4) {
                    0 => None,
                    k => {
                        let kind = (k - 1 + rnd(2)) as usize % 4;
                        Some((kind, if kind == SWORD { 1 } else { 1 + rnd(64) as u32 }))
                    }
                }
            };
            let player: Vec<Cell> = (0..10).map(|_| cell(&mut rnd)).collect();
            let container: Vec<Cell> = (0..8).map(|_| cell(&mut rnd)).collect();
            let mut i = inv(&KINDS, &player, &container);
            for s in &mut i.slots {
                s.locked = rnd(6) == 0;
                s.pinned = rnd(6) == 0;
            }
            let plans = [
                i.quick_stack(),
                i.deposit_all(),
                i.restock(),
                i.sort(Region::Player, Criterion::Count),
                i.sort(Region::Container, Criterion::Durability),
            ];
            for layout in plans.into_iter().flatten() {
                i.check(&layout).unwrap_or_else(|e| panic!("{e}\n{i:?}\n{layout:?}"));
            }
        }
    }

    #[test]
    fn slots_that_refuse_a_kind_are_never_given_it() {
        // Una casilla de contenedor que rechaza la espada (como una shulker box rechaza shulkers).
        let mut i = inv(&KINDS, &[Some((SWORD, 1)), Some((IRON, 4))], &[None, None]);
        i.cap[0][SWORD] = 0;
        let layout = i.deposit_all().unwrap();
        i.check(&layout).unwrap();
        assert_eq!(layout[0], Some((IRON, 4)), "la que rechaza la espada admite lo demás");
        assert_eq!(layout[1], Some((SWORD, 1)));
        // Si no cabe en ningún sitio, ordenar el contenedor no inventa huecos.
        let mut full = inv(&KINDS, &[], &[Some((SWORD, 1))]);
        full.cap[0][SWORD] = 0;
        assert_eq!(full.sort(Region::Container, Criterion::Name), Err(PlanError::NoRoom));
    }

    #[test]
    fn categories_cover_the_brief() {
        let f = |block, food| Facts { block, food, ..Facts::default() };
        assert_eq!(categorize("minecraft:stone", &f(true, false)), Category::Blocks);
        assert_eq!(categorize("minecraft:iron_ore", &f(true, false)), Category::Minerals);
        assert_eq!(categorize("minecraft:iron_ingot", &f(false, false)), Category::Minerals);
        assert_eq!(categorize("minecraft:diamond", &f(false, false)), Category::Minerals);
        assert_eq!(categorize("minecraft:gold_block", &f(true, false)), Category::Minerals);
        assert_eq!(categorize("minecraft:iron_bars", &f(true, false)), Category::Blocks);
        assert_eq!(categorize("minecraft:diamond_pickaxe", &f(false, false)), Category::Tools);
        assert_eq!(categorize("minecraft:diamond_axe", &f(false, false)), Category::Tools);
        assert_eq!(categorize("minecraft:diamond_sword", &f(false, false)), Category::Weapons);
        assert_eq!(categorize("minecraft:bow", &f(false, false)), Category::Weapons);
        assert_eq!(categorize("minecraft:iron_chestplate", &f(false, false)), Category::Armor);
        assert_eq!(categorize("minecraft:bread", &f(false, true)), Category::Food);
        assert_eq!(categorize("minecraft:cake", &f(true, true)), Category::Food);
        assert_eq!(categorize("minecraft:splash_potion", &f(false, false)), Category::Potions);
        assert_eq!(categorize("minecraft:stick", &f(false, false)), Category::Materials);
        assert_eq!(categorize("minecraft:red_dye", &f(false, false)), Category::Materials);
        assert_eq!(categorize("minecraft:name_tag", &f(false, false)), Category::Other);
        let armor = Facts { armor: true, ..Facts::default() };
        assert_eq!(categorize("mod:wings", &armor), Category::Armor);
    }

    #[test]
    fn type_groups_across_materials() {
        assert_eq!(type_token("minecraft:iron_sword"), "sword");
        assert_eq!(type_token("minecraft:diamond_sword"), "sword");
        assert_eq!(type_token("minecraft:stone"), "stone");
        let i = inv(
            &[("minecraft:iron_sword", 1), ("minecraft:dirt", 64), ("minecraft:diamond_sword", 1)],
            &[Some((0, 1)), Some((1, 1)), Some((2, 1))],
            &[],
        );
        let layout = i.sort(Region::Player, Criterion::Type).unwrap();
        let ids: Vec<&str> = layout.iter().flatten().map(|(k, _)| i.kinds[*k].id.as_str()).collect();
        assert_eq!(ids, vec!["minecraft:dirt", "minecraft:diamond_sword", "minecraft:iron_sword"]);
    }

    #[test]
    fn durability_puts_the_least_worn_first() {
        let mut worn = kind("minecraft:iron_sword", 1);
        worn.damage = 1000;
        worn.variant = "d=1000".into();
        let mut fresh = kind("minecraft:iron_sword", 1);
        fresh.variant = "d=0".into();
        let i = Inventory {
            kinds: vec![worn, fresh],
            slots: vec![
                SlotModel { region: Region::Player, locked: false, pinned: false, cell: Some((0, 1)) },
                SlotModel { region: Region::Player, locked: false, pinned: false, cell: Some((1, 1)) },
            ],
            cap: vec![vec![1, 1], vec![1, 1]],
        };
        assert_eq!(i.sort(Region::Player, Criterion::Durability).unwrap(), vec![Some((1, 1)), Some((0, 1))]);
    }

    #[test]
    fn criterion_cycles_through_all() {
        let mut c = Criterion::Category;
        for _ in 0..Criterion::ALL.len() {
            c = c.next();
        }
        assert_eq!(c, Criterion::Category);
        assert_eq!(Criterion::from_index(99), Criterion::Category);
        assert_eq!(Criterion::from_index(-1), Criterion::Category);
        assert_eq!(Criterion::from_index(3), Criterion::Count);
    }

    #[test]
    fn canon_tag_ignores_insertion_order() {
        use mod_api::{Compound, Tag};
        let a = Compound::from_iter([("b".into(), Tag::Int(1)), ("a".into(), Tag::String("x".into()))]);
        let b = Compound::from_iter([("a".into(), Tag::String("x".into())), ("b".into(), Tag::Int(1))]);
        let (mut sa, mut sb) = (String::new(), String::new());
        canon_tag(&Tag::Compound(a), &mut sa);
        canon_tag(&Tag::Compound(b), &mut sb);
        assert_eq!(sa, sb);
    }
}
