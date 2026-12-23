//! Tree Feller: el encantamiento «Leñador» para hachas.
//!
//! El encantamiento en sí es un dato (`data/tree_feller/enchantment/lenador.json`): sale en la mesa de
//! encantamientos, en libros y en el yunque. Este código le da el efecto: al romper la base de un
//! árbol con un hacha que lo lleve, se talan todos sus troncos y se caen sus hojas (ver [`tree`]).
mod tree;

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::{
    self, BlockDropsEvent, BreakBlockEvent, Compound, EntityRef, EquipmentSlot, Flow, GameMode, Hooks, Host, ItemStack,
    LevelHost, LevelRef, LivingRef, PlayerRef, ServerHost, Tag,
};

use crate::tree::{Canopy, Cell, Leaf, Pos, Terrain};

/// Id del encantamiento (`data/tree_feller/enchantment/lenador.json`).
const ENCHANTMENT: &str = "tree_feller:lenador";

/// Lo que se recoge mientras dura una tala.
#[derive(Default)]
struct Felling {
    player: u128,
    logs: Vec<Pos>,
    stacks: Vec<ItemStack>,
    experience: u32,
}

#[derive(Default)]
struct Mod {
    /// Hay una tala en marcha: nuestras propias roturas no deben activar otra.
    busy: AtomicBool,
    felling: Mutex<Felling>,
}

/// Quita la marca de «tala en marcha» pase lo que pase.
struct BusyGuard<'a>(&'a AtomicBool);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

fn find<'a>(compound: &'a Compound, key: &str) -> Option<&'a Tag> {
    compound.iter().find(|(name, _)| name.to_string_lossy() == key).map(|(_, tag)| tag)
}

/// Nivel de `id` en los encantamientos de la pila (0 si no lo tiene).
fn enchantment_level(stack: &ItemStack, id: &str) -> u32 {
    let Some(components) = stack.components() else { return 0 };
    let Some(Tag::Compound(enchantments)) = find(components.as_nbt(), "minecraft:enchantments") else { return 0 };
    // El componente guarda los niveles directamente; se acepta también la forma antigua con "levels".
    let levels = match find(enchantments, "levels") {
        Some(Tag::Compound(inner)) => inner,
        _ => enchantments,
    };
    match find(levels, id) {
        Some(Tag::Byte(v)) => (*v).max(0) as u32,
        Some(Tag::Short(v)) => (*v).max(0) as u32,
        Some(Tag::Int(v)) => (*v).max(0) as u32,
        Some(Tag::Long(v)) => (*v).max(0) as u32,
        _ => 0,
    }
}

/// Lo que el detector necesita saber de cada bloque, leído del nivel.
struct World<'a> {
    host: &'a dyn Host,
    level: LevelRef,
    kinds: HashMap<mod_api::BlockKey, Kind>,
}

#[derive(Clone, Copy)]
enum Kind {
    Log,
    Leaves,
    Other,
}

impl World<'_> {
    fn kind(&mut self, block: mod_api::BlockKey) -> Kind {
        let host = self.host;
        *self.kinds.entry(block).or_insert_with(|| {
            if host.block_in_tag(block, "minecraft:leaves").unwrap_or(false) {
                return Kind::Leaves;
            }
            if host.block_in_tag(block, "minecraft:logs").unwrap_or(false) && is_natural_log(&block.id(host)) {
                return Kind::Log;
            }
            Kind::Other
        })
    }
}

/// Los árboles naturales usan troncos de corteza y de interior; la madera «de corteza completa» y los troncos pelados
/// son de construcción.
fn is_natural_log(id: &str) -> bool {
    let name = id.rsplit(':').next().unwrap_or(id);
    !(name.starts_with("stripped_") || name.ends_with("_wood") || name.ends_with("_hyphae"))
}

impl Terrain for World<'_> {
    fn cell(&mut self, pos: Pos) -> Cell {
        let Some(block) = self.level.block(self.host, pos) else { return Cell::Other };
        match self.kind(block) {
            Kind::Log => Cell::Log,
            // Las hojas que puso un jugador no se caen solas: no cuentan como parte del árbol.
            Kind::Leaves => match self.level.block_property(self.host, pos, "persistent").as_deref() {
                Some("true") => Cell::Other,
                _ => Cell::Leaves,
            },
            Kind::Other => Cell::Other,
        }
    }
}

/// Las hojas, con la misma regla que usa el juego para dejarlas caer.
struct Leaves<'a> {
    host: &'a dyn Host,
    level: LevelRef,
    kinds: HashMap<mod_api::BlockKey, Leaf>,
}

impl Canopy for Leaves<'_> {
    fn leaf(&mut self, pos: Pos) -> Leaf {
        let host = self.host;
        let Some(block) = self.level.block(host, pos) else { return Leaf::Other };
        let kind = *self.kinds.entry(block).or_insert_with(|| {
            let tagged = |tag| host.block_in_tag(block, tag).unwrap_or(false);
            if tagged("minecraft:prevents_nearby_leaf_decay") || tagged("minecraft:logs") {
                Leaf::Support
            } else if tagged("minecraft:leaves") {
                Leaf::Natural
            } else {
                Leaf::Other
            }
        });
        match kind {
            Leaf::Natural if self.level.block_property(host, pos, "persistent").as_deref() == Some("true") => Leaf::Placed,
            kind => kind,
        }
    }
}

/// Une las pilas que se pueden apilar, hasta el máximo de cada objeto, en el orden en que llegaron.
fn merge(host: &dyn Host, stacks: Vec<ItemStack>) -> Vec<ItemStack> {
    let mut merged: Vec<ItemStack> = Vec::new();
    for stack in stacks {
        let max = host.max_stack_size(stack.item()).unwrap_or(64).max(1);
        let mut left = stack.count();
        for existing in merged.iter_mut().filter(|e| e.is_stackable_with(&stack)) {
            let room = max.saturating_sub(existing.count()).min(left);
            if room > 0 && existing.grow(room).is_ok() {
                left -= room;
            }
            if left == 0 {
                break;
            }
        }
        if left > 0 {
            let mut rest = stack;
            if rest.set_count(left).is_ok() {
                merged.push(rest);
            }
        }
    }
    merged
}

fn main_hand(host: &dyn Host, player: PlayerRef) -> Option<ItemStack> {
    LivingRef::new(EntityRef::from(player)).equipment(host, EquipmentSlot::MainHand)
}

impl Mod {
    /// Hacha con Leñador en la mano de un jugador en supervivencia.
    fn lumberjack_axe(&self, host: &dyn Host, player: PlayerRef) -> Option<ItemStack> {
        if player.game_mode(host)? != GameMode::Survival {
            return None;
        }
        let stack = main_hand(host, player)?;
        if enchantment_level(&stack, ENCHANTMENT) == 0 {
            return None;
        }
        let tags = host.tags();
        let axes = tags.key(&mod_api::Identifier::parse("minecraft:axes").ok()?)?;
        tags.is_in_tag(stack.item(), axes).unwrap_or(false).then_some(stack)
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Un jugador rompe un bloque: si es la base de un árbol y su hacha lleva Leñador, se tala entero.
    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        // Nuestras propias roturas (y las de otros mods) pasan por aquí: una tala no activa otra.
        if self.busy.load(Ordering::Relaxed) {
            return Flow::Continue;
        }
        let Some(player) = host.players().acting_player() else { return Flow::Continue };
        if self.lumberjack_axe(&*host, player).is_none() {
            return Flow::Continue;
        }
        let Some(level) = player.level(&*host) else { return Flow::Continue };
        let Some(uuid) = EntityRef::from(player).uuid(&mut *host) else { return Flow::Continue };

        let origin = event.pos;
        let logs = {
            let mut world = World { host: &*host, level, kinds: HashMap::new() };
            match tree::detect(&mut world, origin) {
                Some(logs) => logs,
                None => return Flow::Continue,
            }
        };

        self.busy.store(true, Ordering::Relaxed);
        let _guard = BusyGuard(&self.busy);
        *self.felling.lock().unwrap() = Felling { player: uuid, logs: logs.clone(), ..Felling::default() };

        let mut felled = Vec::with_capacity(logs.len());
        for pos in logs {
            // Si el hacha se rompe, la tala se detiene aquí: ya no hay herramienta con la que seguir.
            if main_hand(&*host, player).is_none_or(|stack| stack.count() == 0) {
                break;
            }
            if player.destroy_block(host, pos, false) {
                felled.push(pos);
            }
        }

        // Las hojas que se han quedado sin tronco caen ya, sin esperar. Su botín es el de la caída natural: sin
        // herramienta ni jugador, así que ni Fortuna ni Toque de Seda lo cambian y el hacha no se gasta.
        let orphans = tree::orphan_leaves(&mut Leaves { host: &*host, level, kinds: HashMap::new() }, &felled);
        let mut leaf_stacks = Vec::new();
        for pos in orphans {
            if let Ok(Some(drops)) = level.destroy_block(host, pos, true, None, true) {
                leaf_stacks.extend(drops);
            }
        }
        drop(_guard);

        // Todos los drops, juntos y fusionados, en la base del árbol; así no llueven objetos desde la copa.
        let Felling { mut stacks, experience, .. } = std::mem::take(&mut *self.felling.lock().unwrap());
        stacks.extend(leaf_stacks);
        for stack in merge(&*host, stacks) {
            let _ = level.pop_resource(host, origin, stack);
        }
        if experience > 0 {
            let [x, y, z] = origin.map(|v| f64::from(v) + 0.5);
            level.award_experience(host, x, y, z, experience);
        }
        // El bloque de la base ya lo hemos roto nosotros, el primero de la lista.
        Flow::Cancel
    }

    /// Recoge los drops de los troncos de la tala en marcha, sin cancelar: el resto de efectos de cada rotura sigue.
    fn block_drops(&self, _host: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        if !self.busy.load(Ordering::Relaxed) {
            return Flow::Continue;
        }
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let mut felling = self.felling.lock().unwrap();
        if event.breaker == Some(felling.player) && felling.logs.contains(&pos) {
            felling.stacks.extend(event.drops.drain(..).map(|drop| drop.stack));
            felling.experience += std::mem::take(&mut event.experience);
        }
        Flow::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::is_natural_log;

    #[test]
    fn only_natural_logs_count_as_tree_trunks() {
        for id in ["minecraft:oak_log", "minecraft:mangrove_log", "minecraft:cherry_log", "minecraft:pale_oak_log", "oak_log"] {
            assert!(is_natural_log(id), "{id}");
        }
        for id in ["minecraft:stripped_oak_log", "minecraft:oak_wood", "minecraft:stripped_cherry_wood", "minecraft:crimson_hyphae"] {
            assert!(!is_natural_log(id), "{id}");
        }
    }

    #[test]
    fn the_enchantment_data_matches_the_code() {
        let json = include_str!("../data/tree_feller/enchantment/lenador.json");
        for needle in ["\"max_level\": 1", "\"supported_items\": \"#minecraft:axes\"", "enchantment.tree_feller.lenador"] {
            assert!(json.contains(needle), "{needle}");
        }
        assert_eq!(super::ENCHANTMENT, "tree_feller:lenador");
        for tag in [
            include_str!("../data/minecraft/tags/enchantment/in_enchanting_table.json"),
            include_str!("../data/minecraft/tags/enchantment/tradeable.json"),
            include_str!("../data/minecraft/tags/enchantment/non_treasure.json"),
            include_str!("../data/minecraft/tags/enchantment/on_random_loot.json"),
        ] {
            assert!(tag.contains(super::ENCHANTMENT));
        }
        assert!(include_str!("../assets/tree_feller/lang/es_es.json").contains("Leñador"));
    }
}
