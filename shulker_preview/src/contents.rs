//! Lectura del contenido de una Shulker Box desde su componente `minecraft:container`.
//!
//! El componente es una lista de `{slot: int, item: {id, count, components}}`. Aquí solo se lee:
//! la Shulker no se modifica y las Shulker anidadas se tratan como un objeto cualquiera.
use crate::layout::SLOTS;
use mod_api::{Compound, Host, ItemStack, Tag};

const CONTAINER: &str = "minecraft:container";

/// Pares `(posición, objeto)` en bruto del componente, por orden de aparición.
/// Se ignoran las entradas mal formadas, con posición fuera de 0..27 o repetida (gana la primera).
pub fn entries(patch: &Compound) -> Vec<(usize, &Compound)> {
    let Some(Tag::List(list)) = patch.get(&CONTAINER.into()) else {
        return Vec::new();
    };
    let mut seen = [false; SLOTS];
    let mut out = Vec::new();
    for entry in list {
        let Tag::Compound(entry) = entry else { continue };
        let Some(slot) = slot_index(entry.get(&"slot".into())) else { continue };
        let Some(Tag::Compound(item)) = entry.get(&"item".into()) else { continue };
        if slot < SLOTS && !seen[slot] {
            seen[slot] = true;
            out.push((slot, item));
        }
    }
    out
}

fn slot_index(tag: Option<&Tag>) -> Option<usize> {
    match tag? {
        Tag::Int(v) => usize::try_from(*v).ok(),
        Tag::Short(v) => usize::try_from(*v).ok(),
        Tag::Byte(v) => usize::try_from(*v).ok(),
        _ => None,
    }
}

/// Si la Shulker lleva algún objeto en su componente. Solo mira el NBT, sin consultar el juego.
pub fn has_items(stack: &ItemStack) -> bool {
    stack
        .components()
        .is_some_and(|components| !entries(components.as_nbt()).is_empty())
}

/// Las 27 posiciones de la Shulker: `None` donde no hay nada, o donde el objeto ya no existe
/// (por ejemplo, de un mod que se quitó).
pub fn read(host: &dyn Host, stack: &ItemStack) -> Vec<Option<ItemStack>> {
    let mut slots = vec![None; SLOTS];
    if let Some(components) = stack.components() {
        for (slot, item) in entries(components.as_nbt()) {
            slots[slot] = ItemStack::from_nbt(host, item);
        }
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, count: i32) -> Tag {
        Tag::compound([("id", Tag::String(id.into())), ("count", Tag::Int(count))])
    }

    fn entry(slot: Tag, item: Tag) -> Tag {
        Tag::compound([("slot", slot), ("item", item)])
    }

    fn patch(list: Vec<Tag>) -> Compound {
        let mut patch = Compound::new();
        patch.insert(CONTAINER.into(), Tag::List(list));
        patch
    }

    fn slots_of(patch: &Compound) -> Vec<usize> {
        entries(patch).into_iter().map(|(slot, _)| slot).collect()
    }

    #[test]
    fn sin_componente_esta_vacia() {
        assert!(entries(&Compound::new()).is_empty());
        let mut other = Compound::new();
        other.insert("minecraft:custom_name".into(), Tag::String("x".into()));
        assert!(entries(&other).is_empty());
    }

    #[test]
    fn lee_las_posiciones_y_conserva_los_huecos() {
        let p = patch(vec![
            entry(Tag::Int(0), item("minecraft:stone", 64)),
            entry(Tag::Int(13), item("minecraft:diamond", 3)),
            entry(Tag::Int(26), item("minecraft:stick", 1)),
        ]);
        assert_eq!(slots_of(&p), vec![0, 13, 26]);
    }

    #[test]
    fn ignora_posiciones_fuera_de_rango() {
        let p = patch(vec![
            entry(Tag::Int(27), item("minecraft:stone", 1)),
            entry(Tag::Int(-1), item("minecraft:stone", 1)),
            entry(Tag::Int(5), item("minecraft:stone", 1)),
        ]);
        assert_eq!(slots_of(&p), vec![5]);
    }

    #[test]
    fn con_una_posicion_repetida_gana_la_primera() {
        let p = patch(vec![
            entry(Tag::Int(2), item("minecraft:stone", 1)),
            entry(Tag::Int(2), item("minecraft:dirt", 1)),
        ]);
        let found = entries(&p);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1.get(&"id".into()), Some(&Tag::String("minecraft:stone".into())));
    }

    #[test]
    fn ignora_entradas_mal_formadas() {
        let p = patch(vec![
            Tag::Int(4),
            entry(Tag::String("1".into()), item("minecraft:stone", 1)),
            entry(Tag::Int(1), Tag::Int(7)),
            Tag::compound([("slot", Tag::Int(3))]),
            Tag::compound([("item", item("minecraft:stone", 1))]),
            entry(Tag::Int(8), item("minecraft:stone", 1)),
        ]);
        assert_eq!(slots_of(&p), vec![8]);
    }

    #[test]
    fn acepta_posiciones_en_byte_o_short() {
        let p = patch(vec![
            entry(Tag::Byte(1), item("minecraft:stone", 1)),
            entry(Tag::Short(2), item("minecraft:stone", 1)),
        ]);
        assert_eq!(slots_of(&p), vec![1, 2]);
    }

    #[test]
    fn un_componente_que_no_es_lista_se_ignora() {
        let mut p = Compound::new();
        p.insert(CONTAINER.into(), Tag::Int(5));
        assert!(entries(&p).is_empty());
    }

    #[test]
    fn una_shulker_anidada_cuenta_como_un_objeto_mas() {
        // El contenido de la caja interior no se abre: la entrada exterior es un solo objeto.
        let inner = Tag::compound([
            ("id", Tag::String("minecraft:red_shulker_box".into())),
            ("count", Tag::Int(1)),
            (
                "components",
                Tag::compound([(
                    CONTAINER,
                    Tag::List(vec![entry(Tag::Int(0), item("minecraft:diamond", 9))]),
                )]),
            ),
        ]);
        let p = patch(vec![entry(Tag::Int(4), inner)]);
        assert_eq!(slots_of(&p), vec![4]);
    }
}
