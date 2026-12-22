//! Sacar objetos del ataúd: qué se entrega al jugador y qué se queda dentro. Lógica pura sobre
//! los compuestos NBT guardados (`{id, count, components}`), así los objetos no se tocan más que
//! en su cantidad y todo es comprobable sin el juego.
use crate::room::Room;
use mod_api::{Compound, Tag};

/// Identidad de "el mismo objeto" para apilar: item y componentes (la cantidad no cuenta).
#[derive(Clone, Debug, PartialEq)]
pub struct StackKey {
    id: String,
    components: Option<Tag>,
}

pub fn key_of(item: &Compound) -> Option<StackKey> {
    let id = match item.get(&"id".into())? {
        Tag::String(s) => s.to_string().ok()?,
        _ => return None,
    };
    Some(StackKey { id, components: item.get(&"components".into()).cloned() })
}

pub fn id_of(item: &Compound) -> Option<String> {
    key_of(item).map(|k| k.id)
}

/// Cantidad de un objeto guardado (1 si no la dice, como `ItemStack.parse`).
pub fn count_of(item: &Compound) -> u32 {
    match item.get(&"count".into()) {
        None => 1,
        Some(Tag::Int(v)) => (*v).max(0) as u32,
        Some(Tag::Byte(v)) => (*v).max(0) as u32,
        Some(Tag::Short(v)) => (*v).max(0) as u32,
        Some(Tag::Long(v)) => (*v).clamp(0, i64::from(u32::MAX)) as u32,
        Some(_) => 0,
    }
}

fn with_count(item: &Compound, count: u32) -> Compound {
    let mut out = item.clone();
    out.insert("count".into(), Tag::Int(count.min(i32::MAX as u32) as i32));
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// El objeto `index`: entero, o la mitad (redondeando hacia arriba).
    One { index: usize, half: bool },
    /// Todo lo que quepa, en orden.
    All,
}

#[derive(Debug, PartialEq)]
pub struct Outcome {
    /// Lo que pasa al inventario, ya con su cantidad.
    pub given: Vec<Compound>,
    /// Lo que se queda en el ataúd.
    pub remaining: Vec<Compound>,
}

impl Outcome {
    pub fn moved(&self) -> u64 {
        self.given.iter().map(|i| u64::from(count_of(i))).sum()
    }
}

/// Calcula qué sale del ataúd. `room` es el sitio del inventario y `max_stack` da el tamaño
/// máximo de stack de un item. Un objeto que no se entiende (sin `id` o con cantidad 0) nunca
/// se entrega ni se descarta: se queda tal cual.
pub fn plan(items: &[Compound], which: Which, room: &mut Room<StackKey>, max_stack: &dyn Fn(&str) -> u32) -> Outcome {
    let mut given = Vec::new();
    let mut remaining = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let wanted = match which {
            Which::One { index, half } if index == i => {
                let count = count_of(item);
                if half { count.div_ceil(2) } else { count }
            }
            Which::One { .. } => 0,
            Which::All => count_of(item),
        };
        let count = count_of(item);
        let key = key_of(item);
        let fit = match (&key, wanted) {
            (Some(k), w) if w > 0 && count > 0 => room.take(k, max_stack(&k.id), w.min(count)),
            _ => 0,
        };
        if fit == 0 {
            remaining.push(item.clone());
        } else {
            given.push(with_count(item, fit));
            if fit < count {
                remaining.push(with_count(item, count - fit));
            }
        }
    }
    Outcome { given, remaining }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, count: i32) -> Compound {
        Compound::from_iter([("id".into(), Tag::String(id.into())), ("count".into(), Tag::Int(count))])
    }

    fn named(id: &str, count: i32, name: &str) -> Compound {
        let mut c = item(id, count);
        c.insert("components".into(), Tag::compound([("minecraft:custom_name", Tag::String(name.into()))]));
        c
    }

    fn max(id: &str) -> u32 {
        if id.ends_with("_sword") { 1 } else { 64 }
    }

    fn total(items: &[Compound]) -> u64 {
        items.iter().map(|i| u64::from(count_of(i))).sum()
    }

    #[test]
    fn taking_all_with_room_empties_the_coffin() {
        let items = vec![item("minecraft:stone", 64), item("minecraft:diamond_sword", 1), item("minecraft:dirt", 12)];
        let mut room = Room::new(36);
        let out = plan(&items, Which::All, &mut room, &max);
        assert_eq!(out.given, items);
        assert!(out.remaining.is_empty());
    }

    #[test]
    fn nothing_is_created_or_lost_when_the_inventory_is_short() {
        let items: Vec<Compound> = (0..10).map(|_| item("minecraft:diamond_sword", 1)).collect();
        let mut room = Room::new(4);
        let out = plan(&items, Which::All, &mut room, &max);
        assert_eq!(out.given.len(), 4);
        assert_eq!(out.remaining.len(), 6);
        assert_eq!(total(&out.given) + total(&out.remaining), total(&items));
    }

    #[test]
    fn a_stack_that_only_half_fits_is_split_in_two() {
        let items = vec![item("minecraft:stone", 64)];
        let mut room = Room::new(0);
        room.occupy(StackKey { id: "minecraft:stone".into(), components: None }, 40, 64);
        let out = plan(&items, Which::All, &mut room, &max);
        assert_eq!(out.given, vec![item("minecraft:stone", 24)]);
        assert_eq!(out.remaining, vec![item("minecraft:stone", 40)]);
    }

    #[test]
    fn taking_one_stack_leaves_the_others_untouched() {
        let items = vec![item("minecraft:stone", 64), item("minecraft:dirt", 5), item("minecraft:sand", 9)];
        let mut room = Room::new(36);
        let out = plan(&items, Which::One { index: 1, half: false }, &mut room, &max);
        assert_eq!(out.given, vec![item("minecraft:dirt", 5)]);
        assert_eq!(out.remaining, vec![items[0].clone(), items[2].clone()]);
    }

    #[test]
    fn half_rounds_up_and_leaves_the_rest() {
        let items = vec![item("minecraft:stone", 7)];
        let mut room = Room::new(36);
        let out = plan(&items, Which::One { index: 0, half: true }, &mut room, &max);
        assert_eq!(out.given, vec![item("minecraft:stone", 4)]);
        assert_eq!(out.remaining, vec![item("minecraft:stone", 3)]);
        let one = vec![item("minecraft:stone", 1)];
        let out = plan(&one, Which::One { index: 0, half: true }, &mut Room::new(36), &max);
        assert_eq!(out.given, one);
        assert!(out.remaining.is_empty());
    }

    #[test]
    fn components_survive_a_partial_take_exactly() {
        let items = vec![named("minecraft:stone", 10, "Mi piedra")];
        let out = plan(&items, Which::One { index: 0, half: true }, &mut Room::new(36), &max);
        assert_eq!(out.given[0].get(&"components".into()), items[0].get(&"components".into()));
        assert_eq!(out.remaining[0].get(&"components".into()), items[0].get(&"components".into()));
        assert_eq!(total(&out.given) + total(&out.remaining), 10);
    }

    #[test]
    fn named_and_plain_stacks_do_not_merge() {
        let items = vec![named("minecraft:stone", 1, "Mi piedra")];
        let mut room = Room::new(0);
        room.occupy(StackKey { id: "minecraft:stone".into(), components: None }, 10, 64);
        let out = plan(&items, Which::All, &mut room, &max);
        assert!(out.given.is_empty());
        assert_eq!(out.remaining, items);
    }

    #[test]
    fn full_inventory_gives_nothing_and_changes_nothing() {
        let items = vec![item("minecraft:stone", 64)];
        let out = plan(&items, Which::All, &mut Room::new(0), &max);
        assert!(out.given.is_empty());
        assert_eq!(out.remaining, items);
    }

    #[test]
    fn an_index_past_the_end_is_ignored() {
        let items = vec![item("minecraft:stone", 3)];
        let out = plan(&items, Which::One { index: 5, half: false }, &mut Room::new(36), &max);
        assert!(out.given.is_empty());
        assert_eq!(out.remaining, items);
    }

    #[test]
    fn broken_entries_stay_put_instead_of_vanishing() {
        let broken = Compound::from_iter([("count".into(), Tag::Int(3))]);
        let zero = item("minecraft:stone", 0);
        let items = vec![broken.clone(), zero.clone(), item("minecraft:dirt", 2)];
        let out = plan(&items, Which::All, &mut Room::new(36), &max);
        assert_eq!(out.given, vec![item("minecraft:dirt", 2)]);
        assert_eq!(out.remaining, vec![broken, zero]);
    }

    #[test]
    fn huge_counts_split_across_slots_and_conserve_the_total() {
        let items = vec![item("minecraft:cobblestone", 10_000)];
        let out = plan(&items, Which::All, &mut Room::new(36), &max);
        assert_eq!(total(&out.given) + total(&out.remaining), 10_000);
        assert_eq!(total(&out.given), 36 * 64);
        assert_eq!(out.moved(), 36 * 64);
    }

    #[test]
    fn counts_in_other_integer_widths_are_read() {
        let mut c = item("minecraft:stone", 0);
        c.insert("count".into(), Tag::Byte(5));
        assert_eq!(count_of(&c), 5);
        c.insert("count".into(), Tag::Long(9));
        assert_eq!(count_of(&c), 9);
        c.remove(&"count".into());
        assert_eq!(count_of(&c), 1);
    }
}
