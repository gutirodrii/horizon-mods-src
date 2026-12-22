//! Del juego al modelo: convierte las pilas de un menú en un `Inventory` que el planificador
//! entiende (tipos, límites por casilla, bloqueos). Lo usan el servidor, que decide de verdad, y el
//! cliente, que solo lo usa para saber qué botones están disponibles.
use crate::model::{Cell, Facts, Inventory, Kind, KindInfo, Region, SlotModel, canon_tag, categorize};
use crate::wire;
use mod_api::{ComponentId, Host, ItemResource, ItemStack, MenuRef, Tag};

/// Lo que se sabe de una casilla del menú antes de clasificarla.
pub struct SlotDesc {
    pub region: Region,
    /// Índice en el inventario del jugador (0..36) si la casilla es suya.
    pub player_index: Option<usize>,
    pub stack: Option<ItemStack>,
    /// La casilla deja sacar lo que tiene.
    pub gives: bool,
}

/// Preferencias del jugador que viven en el servidor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    pub locks: u64,
    pub favorites: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags {
    pub hotbar_fixed: bool,
    pub favorites_fixed: bool,
}

impl Flags {
    pub fn from_bits(bits: i32) -> Flags {
        Flags {
            hotbar_fixed: bits & wire::FLAG_HOTBAR_FIXED != 0,
            favorites_fixed: bits & wire::FLAG_FAVORITES_FIXED != 0,
        }
    }

    pub fn bits(self) -> i32 {
        (if self.hotbar_fixed { wire::FLAG_HOTBAR_FIXED } else { 0 })
            | (if self.favorites_fixed { wire::FLAG_FAVORITES_FIXED } else { 0 })
    }
}

/// El inventario modelado y lo necesario para volver al juego.
pub struct Built {
    pub inv: Inventory,
    /// La pila de cada casilla del menú tal como estaba al construir.
    pub stacks: Vec<Option<ItemStack>>,
    /// Un ejemplar (de uno) de cada tipo.
    pub reps: Vec<ItemStack>,
}

impl Built {
    /// La pila que corresponde a una celda del modelo.
    pub fn stack_of(&self, cell: Cell) -> Option<ItemStack> {
        let (kind, count) = cell?;
        ItemResource::of(&self.reps[kind]).to_stack(count)
    }
}

fn component(host: &dyn Host, res: &ItemResource, id: &str) -> Option<Tag> {
    res.value(host, &ComponentId::new(id)?)
}

fn facts_of(host: &dyn Host, res: &ItemResource, id: &str) -> Facts {
    Facts {
        block: host.block_key(id).is_some(),
        food: component(host, res, "minecraft:food").is_some(),
        tool: component(host, res, "minecraft:tool").is_some(),
        armor: res.equippable_slot(host).is_some_and(|slot| matches!(slot.as_str(), "head" | "chest" | "legs" | "feet")),
        potion: component(host, res, "minecraft:potion_contents").is_some(),
    }
}

fn max_damage(host: &dyn Host, res: &ItemResource) -> u32 {
    match component(host, res, "minecraft:max_damage") {
        Some(Tag::Int(v)) => u32::try_from(v).unwrap_or(0),
        Some(Tag::Long(v)) => u32::try_from(v).unwrap_or(0),
        Some(Tag::Short(v)) => u32::try_from(v).unwrap_or(0),
        _ => 0,
    }
}

fn variant_of(stack: &ItemStack) -> String {
    let mut text = format!("d{};", stack.damage_component().map_or(-1, i64::from));
    if let Some(components) = stack.components() {
        canon_tag(&Tag::Compound(components.as_nbt().clone()), &mut text);
    }
    text
}

/// Construye el modelo. `descs` va en el orden de las casillas del menú.
pub fn build(host: &dyn Host, menu: MenuRef, descs: Vec<SlotDesc>, prefs: &Prefs, flags: Flags) -> Built {
    let mut reps: Vec<ItemStack> = Vec::new();
    let kind_of = |stack: &ItemStack, reps: &mut Vec<ItemStack>| -> Kind {
        reps.iter().position(|rep| rep.is_stackable_with(stack)).unwrap_or_else(|| {
            reps.push(ItemResource::of(stack).to_stack(1).unwrap_or_else(|| stack.clone()));
            reps.len() - 1
        })
    };
    let mut cells: Vec<Cell> = Vec::with_capacity(descs.len());
    for desc in &descs {
        cells.push(match (&desc.stack, desc.region) {
            (Some(stack), Region::Player | Region::Container) => Some((kind_of(stack, &mut reps), stack.count())),
            _ => None,
        });
    }

    let mut cap: Vec<Vec<u32>> = Vec::with_capacity(descs.len());
    for (slot, desc) in descs.iter().enumerate() {
        cap.push(
            reps.iter()
                .map(|rep| match desc.region {
                    Region::Fixed => 0,
                    _ => menu.slot_holds(host, slot, rep).unwrap_or(0),
                })
                .collect(),
        );
    }

    let kinds: Vec<KindInfo> = reps
        .iter()
        .enumerate()
        .map(|(k, rep)| {
            let id = rep.item().id(host).to_string();
            let res = ItemResource::of(rep);
            let facts = facts_of(host, &res, &id);
            KindInfo {
                category: categorize(&id, &facts),
                variant: variant_of(rep),
                max_stack: cap.iter().map(|row| row[k]).max().unwrap_or(0).max(1),
                damage: rep.damage(),
                max_damage: max_damage(host, &res),
                id,
            }
        })
        .collect();

    let slots: Vec<SlotModel> = descs
        .iter()
        .zip(&cells)
        .map(|(desc, cell)| {
            let lock_bit = desc.player_index.is_some_and(|n| prefs.locks >> n & 1 == 1);
            let favorite = cell.is_some_and(|(k, _)| prefs.favorites.iter().any(|f| *f == kinds[k].id));
            SlotModel {
                region: desc.region,
                locked: lock_bit || (desc.region != Region::Fixed && !desc.gives),
                pinned: desc.player_index.is_some_and(|n| flags.hotbar_fixed && n < 9)
                    || (flags.favorites_fixed && favorite && desc.region == Region::Player),
                cell: *cell,
            }
        })
        .collect();

    Built {
        inv: Inventory { kinds, slots, cap },
        stacks: descs.into_iter().map(|d| d.stack).collect(),
        reps,
    }
}

/// Menús de contenedor donde ordenar y depositar tiene sentido: todas sus casillas son almacén.
pub fn container_menu_ok(kind: Option<&str>) -> bool {
    matches!(
        kind,
        Some(
            "minecraft:generic_9x1"
                | "minecraft:generic_9x2"
                | "minecraft:generic_9x3"
                | "minecraft:generic_9x4"
                | "minecraft:generic_9x5"
                | "minecraft:generic_9x6"
                | "minecraft:generic_3x3"
                | "minecraft:hopper"
                | "minecraft:shulker_box"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_roundtrip() {
        for hotbar_fixed in [false, true] {
            for favorites_fixed in [false, true] {
                let flags = Flags { hotbar_fixed, favorites_fixed };
                assert_eq!(Flags::from_bits(flags.bits()), flags);
            }
        }
        assert_eq!(Flags::from_bits(0), Flags { hotbar_fixed: false, favorites_fixed: false });
    }

    #[test]
    fn only_storage_menus_are_containers() {
        assert!(container_menu_ok(Some("minecraft:generic_9x3")));
        assert!(container_menu_ok(Some("minecraft:shulker_box")));
        assert!(container_menu_ok(Some("minecraft:hopper")));
        assert!(!container_menu_ok(Some("minecraft:furnace")));
        assert!(!container_menu_ok(Some("minecraft:anvil")));
        assert!(!container_menu_ok(Some("minecraft:crafting")));
        assert!(!container_menu_ok(None));
    }
}
