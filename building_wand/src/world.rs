//! Lee el mundo del juego para el plan: qué hay en cada posición según le importa a la varita.
//! Sirve igual al cliente (previsualización) y al servidor (el que decide).
use crate::plan::{Cell, World};
use crate::shape::Pos;
use mod_api::{BlockKey, Host, HostBlockStates, LevelRef};

/// Bloques que nunca se pisan aunque se active «reemplazar».
pub const NEVER_REPLACE: &[&str] = &[
    "minecraft:bedrock",
    "minecraft:barrier",
    "minecraft:light",
    "minecraft:structure_void",
    "minecraft:command_block",
    "minecraft:chain_command_block",
    "minecraft:repeating_command_block",
    "minecraft:structure_block",
    "minecraft:jigsaw",
    "minecraft:test_block",
    "minecraft:test_instance_block",
    "minecraft:end_portal",
    "minecraft:end_portal_frame",
    "minecraft:end_gateway",
    "minecraft:nether_portal",
    "minecraft:reinforced_deepslate",
];

/// Bloques que no se pueden usar como material (no son bloques que se coloquen sin más).
pub const NOT_MATERIAL: &[&str] = &[
    "minecraft:air",
    "minecraft:cave_air",
    "minecraft:void_air",
    "minecraft:water",
    "minecraft:lava",
    "minecraft:fire",
    "minecraft:soul_fire",
    "minecraft:bedrock",
    "minecraft:barrier",
    "minecraft:light",
    "minecraft:structure_void",
    "minecraft:command_block",
    "minecraft:chain_command_block",
    "minecraft:repeating_command_block",
    "minecraft:structure_block",
    "minecraft:jigsaw",
    "minecraft:spawner",
    "minecraft:trial_spawner",
    "minecraft:vault",
    "minecraft:end_portal_frame",
    "minecraft:reinforced_deepslate",
];

/// ¿Sirve este id de bloque como material de la varita?
pub fn usable_material(block_id: &str) -> bool {
    !NOT_MATERIAL.contains(&block_id)
}

/// ¿Es una pila sin datos propios? Una caja de shulker llena, una colmena con abejas o un bloque
/// con nombre perderían sus datos al colocarse, así que nunca se gastan como material.
pub fn plain_stack(stack: &mod_api::ItemStack) -> bool {
    stack.same_components(&mod_api::ItemStack::of(stack.item()))
}

/// El mundo tal como lo ve el plan.
pub struct GameWorld<'a> {
    pub host: &'a dyn Host,
    pub level: LevelRef,
    /// El bloque con que se va a construir.
    pub target: BlockKey,
    /// Mira también si hay un bloque con inventario o datos (más caro; el servidor lo hace).
    pub check_block_entities: bool,
}

impl World for GameWorld<'_> {
    fn cell(&self, pos: Pos) -> Cell {
        let Some(state) = self.level.block_state(self.host, pos) else {
            // Sin cargar: no se toca.
            return Cell::Protected;
        };
        if state.block() == self.target {
            return Cell::Same;
        }
        let meta = self.host.block_states();
        if meta.replaceable(state).unwrap_or(false) {
            return Cell::Free;
        }
        if meta.destroy_speed(state).is_some_and(|s| s < 0.0) {
            return Cell::Protected;
        }
        if NEVER_REPLACE.contains(&state.block().id(self.host).as_str()) {
            return Cell::Protected;
        }
        if self.check_block_entities && self.host.block_entity(self.level, pos).is_some() {
            return Cell::Protected;
        }
        Cell::Solid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn air_and_liquids_are_not_materials() {
        assert!(!usable_material("minecraft:air"));
        assert!(!usable_material("minecraft:water"));
        assert!(!usable_material("minecraft:spawner"));
        assert!(usable_material("minecraft:stone"));
        assert!(usable_material("minecraft:oak_planks"));
    }

    #[test]
    fn protected_blocks_are_listed_with_their_namespace() {
        assert!(NEVER_REPLACE.iter().all(|id| id.starts_with("minecraft:")));
        assert!(NEVER_REPLACE.contains(&"minecraft:bedrock"));
    }
}
