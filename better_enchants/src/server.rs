//! Lo que el datapack no puede hacer: que la protección cuente más allá del tope de vanilla, y que
//! el yunque deje llegar a los niveles nuevos.
use crate::levels;
use mod_api::{
    Compound, EquipmentSlot, Identifier, ItemStack, LevelRandomHost, LivingDamagePreEvent, Reduction,
    ServerHost, Tag,
};
use std::collections::HashMap;
use std::sync::Mutex;

/// Por jugador (id de entidad), la suma de niveles de cada encantamiento de `PROTECTIONS`. El golpe
/// no deja leer la armadura, así que se apunta en cada tick.
static WORN: Mutex<Option<HashMap<u32, [u32; 5]>>> = Mutex::new(None);

pub fn tick(host: &dyn ServerHost) {
    let mut worn = HashMap::new();
    for player in host.players().server_players() {
        let Some(living) = host.living(player.entity()) else { continue };
        let mut sums = [0; 5];
        for slot in [EquipmentSlot::Head, EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet] {
            let Some(stack) = living.equipment(host, slot) else { continue };
            for (id, level) in stack.enchantments() {
                let name = id.strip_prefix("minecraft:").unwrap_or(&id);
                if let Some(i) = levels::PROTECTIONS.iter().position(|(p, _)| *p == name) {
                    sums[i] += level;
                }
            }
        }
        if sums != [0; 5] {
            worn.insert(player.entity().id(), sums);
        }
    }
    *WORN.lock().unwrap_or_else(|e| e.into_inner()) = Some(worn);
}

/// Los puntos de protección de `sums` contra un daño que está en las etiquetas que diga `is`.
fn points(sums: [u32; 5], is: impl Fn(&str) -> bool) -> u32 {
    let applies = |name| match name {
        "fire_protection" => is("minecraft:is_fire"),
        "blast_protection" => is("minecraft:is_explosion"),
        "projectile_protection" => is("minecraft:is_projectile"),
        "feather_falling" => is("minecraft:is_fall"),
        _ => true,
    };
    levels::PROTECTIONS
        .iter()
        .zip(sums)
        .filter(|((name, _), sum)| *sum > 0 && applies(*name))
        .map(|((_, per_level), sum)| per_level * sum)
        .sum()
}

pub fn damage(level: &dyn LevelRandomHost, event: &mut LivingDamagePreEvent<'_>) {
    // Sin nada quitado por encantamientos, este daño se los salta (el vacío, el grito del warden).
    if event.container.reduction(Reduction::Enchantments) <= 0.0 {
        return;
    }
    let sums = {
        let worn = WORN.lock().unwrap_or_else(|e| e.into_inner());
        let id = u32::try_from(event.entity).ok();
        match id.and_then(|id| worn.as_ref()?.get(&id).copied()) {
            Some(sums) => sums,
            None => return,
        }
    };
    let tags = level.tags();
    let points = points(sums, |tag| {
        Identifier::parse(tag)
            .ok()
            .and_then(|id| tags.key(&id))
            .and_then(|key| tags.damage_type_in_tag(event.source.damage_type, key))
            .unwrap_or(false)
    });
    if points > levels::VANILLA_CAP {
        let left = event.container.new_damage() * levels::beyond_cap(points);
        event.container.set_new_damage(left);
    }
}

/// El recargo por trabajos anteriores más alto que se queda un objeto con niveles nuevos.
/// Dos objetos así suman 14 niveles: con el último nivel aún se queda por debajo de 40.
const MAX_REPAIR_COST: i32 = 7;

/// Subir de V a X son cinco uniones seguidas, y el recargo (1, 3, 7, 15…) lo haría «demasiado
/// caro» antes de llegar. Solo toca los objetos que ya pasan del máximo vanilla.
pub fn anvil(output: &mut ItemStack) {
    let raised = output
        .enchantments()
        .into_iter()
        .chain(output.stored_enchantments())
        .any(|(id, level)| levels::above_vanilla(&id, level));
    if !raised {
        return;
    }
    if levels::repair_cost(output) > MAX_REPAIR_COST {
        let patch: Compound = [("minecraft:repair_cost".into(), Tag::Int(MAX_REPAIR_COST))].into_iter().collect();
        if let Err(error) = output.apply_components(&patch) {
            eprintln!("better_enchants: no se pudo bajar el recargo del yunque: {error:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_protection_counts_for_its_damage() {
        let sums = [8, 8, 0, 8, 8];
        assert_eq!(points(sums, |_| false), 8);
        assert_eq!(points(sums, |t| t == "minecraft:is_fire"), 24);
        assert_eq!(points(sums, |t| t == "minecraft:is_explosion"), 8);
        assert_eq!(points(sums, |t| t == "minecraft:is_fall"), 32);
    }
}
