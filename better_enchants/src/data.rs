//! Los niveles nuevos, puestos al cargar el mundo sobre los encantamientos del juego de cada
//! jugador: el mod no trae ningún archivo de Minecraft, solo los números que cambia (puro).
use crate::levels::{self, Raised};
use mod_api::serde_json::{self, Value, json};

/// El identificador de su archivo de datos y la clave con la que se aporta a la carga.
pub fn paths(raised: &Raised) -> (String, String) {
    (
        format!("minecraft:enchantment/{}.json", raised.name),
        format!("enchantment/minecraft:{}", raised.name),
    )
}

/// `source`, el archivo del juego, con los números del mod. `None` si no tiene la forma esperada:
/// mejor dejar ese encantamiento como está que a medias.
pub fn raise(raised: &Raised, source: &[u8]) -> Option<Vec<u8>> {
    let mut file: Value = serde_json::from_slice(source).ok()?;
    file.get("max_level")?.as_u64()?;
    file["max_level"] = json!(raised.max);
    // Más niveles cuestan más en el yunque: la mitad por nivel deja el máximo como estaba.
    let cost = file.get("anvil_cost")?.as_u64()?;
    file["anvil_cost"] = json!((cost / 2).max(1));
    if let Some(step) = table_step(raised.name) {
        for key in ["min_cost", "max_cost"] {
            *file.get_mut(key)?.get_mut("per_level_above_first")? = json!(step);
        }
    }
    if let Some((base, step)) = levels::damage_steps(raised.name) {
        let key = match raised.name {
            "density" => "minecraft:smash_damage_per_fallen_block",
            _ => "minecraft:damage",
        };
        let [effect] = file.get_mut("effects")?.get_mut(key)?.as_array_mut()?.as_mut_slice() else {
            return None;
        };
        *effect.get_mut("effect")?.get_mut("value")? =
            json!({ "type": "minecraft:linear", "base": base, "per_level_above_first": step });
    }
    serde_json::to_vec(&file).ok()
}

/// Lo que sube el coste de la mesa por nivel, donde el de vanilla dejaría los niveles nuevos fuera
/// de su alcance.
fn table_step(name: &str) -> Option<u32> {
    matches!(name, "sharpness" | "power" | "protection" | "efficiency").then_some(8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_name(name: &str) -> &'static Raised {
        levels::raised_by(&format!("minecraft:{name}")).unwrap()
    }

    /// Un encantamiento inventado con la forma de los del juego.
    fn sample(effect: &str) -> Vec<u8> {
        json!({
            "anvil_cost": 4,
            "max_level": 2,
            "min_cost": { "base": 3, "per_level_above_first": 20 },
            "max_cost": { "base": 9, "per_level_above_first": 20 },
            "effects": { effect: [{ "effect": { "type": "x:add", "value": 7 }, "requirements": "x:kept" }] },
            "weight": 6
        })
        .to_string()
        .into_bytes()
    }

    fn raised(name: &str, effect: &str) -> Value {
        serde_json::from_slice(&raise(by_name(name), &sample(effect)).unwrap()).unwrap()
    }

    #[test]
    fn only_the_numbers_change() {
        let file = raised("sharpness", "minecraft:damage");
        assert_eq!(file["max_level"], 10);
        assert_eq!(file["anvil_cost"], 2);
        assert_eq!(file["min_cost"], json!({ "base": 3, "per_level_above_first": 8 }));
        assert_eq!(file["weight"], 6);
        let effect = &file["effects"]["minecraft:damage"][0];
        assert_eq!(effect["requirements"], "x:kept");
        assert_eq!(effect["effect"]["type"], "x:add");
        assert_eq!(
            effect["effect"]["value"],
            json!({ "type": "minecraft:linear", "base": 1.0, "per_level_above_first": 1.0 })
        );
    }

    #[test]
    fn the_rest_keeps_its_effect_and_table_cost() {
        let file = raised("looting", "x:other");
        assert_eq!(file["max_level"], 5);
        assert_eq!(file["min_cost"]["per_level_above_first"], 20);
        assert_eq!(file["effects"]["x:other"][0]["effect"]["value"], 7);
    }

    #[test]
    fn density_changes_its_own_effect() {
        let file = raised("density", "minecraft:smash_damage_per_fallen_block");
        let value = &file["effects"]["minecraft:smash_damage_per_fallen_block"][0]["effect"]["value"];
        assert_eq!(value["per_level_above_first"], 0.75);
    }

    #[test]
    fn an_unknown_shape_is_left_alone() {
        assert_eq!(raise(by_name("sharpness"), b"no"), None);
        assert_eq!(raise(by_name("sharpness"), b"{}"), None);
        assert_eq!(raise(by_name("sharpness"), &sample("x:other")), None);
    }

    #[test]
    fn levels_have_a_numeral() {
        for r in levels::RAISED {
            assert!(r.max > r.vanilla && r.max <= 10, "{}: solo hay numerales hasta X", r.name);
        }
    }
}
