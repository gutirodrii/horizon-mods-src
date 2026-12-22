//! Portable Crafting: el «Banco portátil», un objeto que abre una mesa de crafteo 3x3 desde
//! cualquier lugar. Ver ENCARGO.md.
//!
//! Se apoya en `PlayerRef::open_station`, que abre el menú de mesa de crafteo *vanilla* sin bloque:
//! la interfaz, el libro de recetas, el clic, el shift-clic, los recipientes vacíos y el resultado
//! múltiple son los del juego. Al cerrarla (o al abrir otra interfaz) el juego devuelve la
//! cuadrícula al inventario y, si no cabe, la suelta a los pies del jugador, así que no hace falta
//! guardar nada ni se puede duplicar. El menú sigue abierto mientras el jugador lleve el objeto en
//! el inventario (`keep`); si lo pierde, se cierra como al alejarse de una mesa.
//!
//! - Datos: `data/portable_crafting/horizon/item/portable_workbench.json` (el objeto, de un solo
//!   uso por unidad y sin durabilidad), `recipe/` (la receta) y `horizon/creative_tab/`.
//! - Arte: `assets/portable_crafting/` (modelo, textura y textos).
use mod_api::{
    self, Hooks, HostSide, InteractionResult, ItemKey, ItemPart, Registrar,
    RegistrationContext, UseItemEvent,
};

pub const MOD_ID: &str = "portable_crafting";
/// Id del objeto, tal como aparece en `data/` y en la receta.
pub const ITEM_ID: &str = "portable_crafting:portable_workbench";
/// El menú vanilla que se abre.
const CRAFTING_MENU: &str = "minecraft:crafting";

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let item = r.item_key(ITEM_ID);
        r.item_part(item, PortableWorkbench { item });
    }
}

/// El comportamiento del Banco portátil: clic derecho (en el aire o sobre un bloque que no
/// reacciona) abre la mesa de crafteo.
struct PortableWorkbench {
    item: ItemKey,
}

#[mod_api::horizon_part]
impl ItemPart for PortableWorkbench {
    fn use_item(&self, host: HostSide<'_>, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        // El cliente solo predice: el servidor es quien abre el menú (el cliente lo recibe por el
        // protocolo normal, como cualquier mesa). `Consume` no hace el gesto de la mano en cliente.
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Consume);
        };
        let player = host.player(event.player)?;
        let keys = host.menu_keys();
        let table = pick_menu(&keys, |key| key.id(&*host))?;
        // Sin entradas: la cuadrícula arranca vacía y nada se conserva entre usos.
        match player.open_station(host, table, Vec::new(), vec![self.item]) {
            // `Ok(None)`: otro mod canceló la apertura. No pasa nada más.
            Ok(_) => Some(InteractionResult::SuccessServer),
            // `Busy`, `PlayerUnavailable`...: no se abre; el uso normal del objeto no hace nada.
            Err(_) => Some(InteractionResult::Fail),
        }
    }
}

/// La clave del menú de la mesa de crafteo entre las que conoce el juego.
fn pick_menu<K: Copy>(keys: &[K], id_of: impl Fn(K) -> String) -> Option<K> {
    keys.iter().copied().find(|key| id_of(*key) == CRAFTING_MENU)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM_JSON: &str =
        include_str!("../data/portable_crafting/horizon/item/portable_workbench.json");
    const RECIPE_JSON: &str = include_str!("../data/portable_crafting/recipe/portable_workbench.json");
    const TAB_JSON: &str = include_str!("../data/portable_crafting/horizon/creative_tab/tools.json");
    const MODEL_JSON: &str = include_str!("../assets/portable_crafting/models/item/portable_workbench.json");
    const ITEM_DEF_JSON: &str = include_str!("../assets/portable_crafting/items/portable_workbench.json");
    const LANG_EN: &str = include_str!("../assets/portable_crafting/lang/en_us.json");
    const LANG_ES: &str = include_str!("../assets/portable_crafting/lang/es_es.json");

    #[test]
    fn picks_only_the_crafting_menu() {
        let ids = ["minecraft:anvil", "minecraft:furnace", "minecraft:crafting", "minecraft:stonecutter"];
        let keys: Vec<usize> = (0..ids.len()).collect();
        assert_eq!(pick_menu(&keys, |k| ids[k].to_owned()), Some(2));
    }

    #[test]
    fn no_crafting_menu_means_nothing_opens() {
        let ids = ["minecraft:anvil", "minecraft:stonecutter", "minecraft:crafting_extra"];
        let keys: Vec<usize> = (0..ids.len()).collect();
        assert_eq!(pick_menu(&keys, |k| ids[k].to_owned()), None);
        assert_eq!(pick_menu::<usize>(&[], |_| String::new()), None);
    }

    #[test]
    fn item_is_not_stackable_and_has_no_durability() {
        assert!(ITEM_JSON.contains("\"max_stack_size\": 1"), "un banco por casilla");
        assert!(!ITEM_JSON.contains("max_damage"), "no consume durabilidad");
        assert!(!ITEM_JSON.contains("damage"), "no consume durabilidad");
    }

    #[test]
    fn recipe_is_the_shaped_briefcase() {
        assert!(RECIPE_JSON.contains("\"minecraft:crafting_shaped\""));
        // Asa de palo arriba, cuero a los lados de la mesa y hierro con redstone en la base.
        assert!(RECIPE_JSON.contains("\" S \","), "palo arriba");
        assert!(RECIPE_JSON.contains("\"LTL\","), "cuero, mesa, cuero");
        assert!(RECIPE_JSON.contains("\"IRI\""), "hierro, redstone, hierro");
        for (key, item) in [
            ("S", "minecraft:stick"),
            ("L", "minecraft:leather"),
            ("T", "minecraft:crafting_table"),
            ("I", "minecraft:iron_ingot"),
            ("R", "minecraft:redstone"),
        ] {
            assert!(RECIPE_JSON.contains(&format!("\"{key}\": \"{item}\"")), "{key} -> {item}");
        }
        assert!(RECIPE_JSON.contains(&format!("\"{ITEM_ID}\"")));
    }

    #[test]
    fn assets_point_to_the_item() {
        assert!(ITEM_DEF_JSON.contains("portable_crafting:item/portable_workbench"));
        assert!(MODEL_JSON.contains("portable_crafting:item/portable_workbench"));
        assert!(TAB_JSON.contains(ITEM_ID));
        assert!(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/portable_crafting/textures/item/portable_workbench.png")
                .is_file(),
            "falta la textura"
        );
    }

    #[test]
    fn both_languages_name_the_item() {
        for lang in [LANG_EN, LANG_ES] {
            assert!(lang.contains("\"item.portable_crafting.portable_workbench\""));
        }
    }
}
