//! Cuántos objetos caben en el inventario del jugador. Simula `Inventory.add` (rellenar stacks
//! que ya coinciden, luego huecos vacíos) para que el ataúd solo entregue lo que cabe y el resto
//! se quede dentro: nunca se tira nada al suelo ni se pierde.

/// Espacio libre del inventario principal (36 huecos), con `K` identificando "el mismo objeto"
/// (item y componentes iguales, como `ItemStack::is_stackable_with`).
#[derive(Debug)]
pub struct Room<K: Clone + PartialEq> {
    empty_slots: u32,
    /// Huecos ocupados por un objeto que aún admite más: (objeto, sitio que queda).
    partial: Vec<(K, u32)>,
}

impl<K: Clone + PartialEq> Room<K> {
    pub fn new(empty_slots: u32) -> Self {
        Self { empty_slots, partial: Vec::new() }
    }

    /// Anota un hueco ocupado con `count` de `key`, cuyo máximo es `max_stack`.
    pub fn occupy(&mut self, key: K, count: u32, max_stack: u32) {
        let space = max_stack.saturating_sub(count);
        if space > 0 {
            self.partial.push((key, space));
        }
    }

    /// Intenta meter `want` objetos de `key` (stack máximo `max_stack`) y devuelve cuántos caben,
    /// reservándolos.
    pub fn take(&mut self, key: &K, max_stack: u32, want: u32) -> u32 {
        if max_stack == 0 || want == 0 {
            return 0;
        }
        let mut left = want;
        for (k, space) in &mut self.partial {
            if left == 0 {
                break;
            }
            if k == key {
                let put = left.min(*space);
                *space -= put;
                left -= put;
            }
        }
        self.partial.retain(|(_, space)| *space > 0);
        while left > 0 && self.empty_slots > 0 {
            self.empty_slots -= 1;
            let put = left.min(max_stack);
            left -= put;
            if put < max_stack {
                // Lo que sobra del hueco queda disponible para objetos iguales.
                self.partial.push((key.clone(), max_stack - put));
            }
        }
        want - left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_matching_stacks_before_empty_slots() {
        let mut r = Room::new(1);
        r.occupy("stone", 60, 64);
        assert_eq!(r.take(&"stone", 64, 10), 10);
        // 4 al hueco parcial y 6 al hueco vacío, que aún admite 58 más.
        assert_eq!(r.take(&"stone", 64, 58), 58);
        assert_eq!(r.take(&"stone", 64, 1), 0);
    }

    #[test]
    fn a_full_inventory_takes_nothing() {
        let mut r = Room::new(0);
        r.occupy("stone", 64, 64);
        r.occupy("dirt", 10, 64);
        assert_eq!(r.take(&"stone", 64, 5), 0);
        assert_eq!(r.take(&"sword", 1, 1), 0);
        assert_eq!(r.take(&"dirt", 64, 100), 54);
    }

    #[test]
    fn different_objects_do_not_share_a_slot() {
        let mut r = Room::new(1);
        r.occupy("named_sword", 1, 1);
        assert_eq!(r.take(&"sword", 1, 1), 1);
        assert_eq!(r.take(&"named_sword", 1, 1), 0);
    }

    #[test]
    fn unstackables_use_one_slot_each() {
        let mut r = Room::new(3);
        assert_eq!(r.take(&"a", 1, 1), 1);
        assert_eq!(r.take(&"b", 1, 1), 1);
        assert_eq!(r.take(&"c", 1, 1), 1);
        assert_eq!(r.take(&"d", 1, 1), 0);
    }

    #[test]
    fn a_big_stack_spans_several_empty_slots() {
        let mut r = Room::new(2);
        assert_eq!(r.take(&"arrow", 64, 200), 128);
    }

    #[test]
    fn zero_requests_and_zero_max_are_harmless() {
        let mut r = Room::new(5);
        assert_eq!(r.take(&"x", 64, 0), 0);
        assert_eq!(r.take(&"x", 0, 5), 0);
    }
}
