//! Estructura del portal Zombie (sección 8): estanque de tierra de 2x2 lleno de jugo.
//!
//! Disposición (vista desde arriba, `x` = hueco): base 4x4 de tierra en `y-1`, anillo de
//! tierra de 12 bloques a la altura `y` y los cuatro bloques del hueco llenos de jugo.

pub type Pos = [i32; 3];

/// Los cuatro bloques del hueco cuya esquina mínima es `origin`.
pub fn hole(origin: Pos) -> [Pos; 4] {
    let [x, y, z] = origin;
    [[x, y, z], [x + 1, y, z], [x, y, z + 1], [x + 1, y, z + 1]]
}

/// Los 12 bloques que rodean el hueco, a su misma altura.
pub fn ring(origin: Pos) -> Vec<Pos> {
    let [x, y, z] = origin;
    let mut cells = Vec::with_capacity(12);
    for dx in -1..=2 {
        for dz in -1..=2 {
            if !((0..=1).contains(&dx) && (0..=1).contains(&dz)) {
                cells.push([x + dx, y, z + dz]);
            }
        }
    }
    cells
}

/// Los 16 bloques de la base 4x4, un nivel por debajo del hueco.
pub fn base(origin: Pos) -> Vec<Pos> {
    let [x, y, z] = origin;
    (-1..=2).flat_map(|dx| (-1..=2).map(move |dz| [x + dx, y - 1, z + dz])).collect()
}

/// Esquinas mínimas posibles del hueco 2x2 que contiene `pos`.
pub fn candidate_origins(pos: Pos) -> [Pos; 4] {
    let [x, y, z] = pos;
    [[x, y, z], [x - 1, y, z], [x, y, z - 1], [x - 1, y, z - 1]]
}

/// ¿Está el portal completo y correcto con esa esquina?
pub fn is_complete(origin: Pos, is_dirt: impl Fn(Pos) -> bool, is_juice: impl Fn(Pos) -> bool) -> bool {
    hole(origin).into_iter().all(&is_juice)
        && ring(origin).into_iter().all(&is_dirt)
        && base(origin).into_iter().all(&is_dirt)
}

/// Busca el portal que contiene `pos` (donde se acaba de verter el último jugo).
pub fn find_complete(pos: Pos, is_dirt: impl Fn(Pos) -> bool + Copy, is_juice: impl Fn(Pos) -> bool + Copy) -> Option<Pos> {
    candidate_origins(pos).into_iter().find(|&o| is_complete(o, is_dirt, is_juice))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn pond(origin: Pos) -> (HashSet<Pos>, HashSet<Pos>) {
        let dirt: HashSet<Pos> = ring(origin).into_iter().chain(base(origin)).collect();
        (dirt, hole(origin).into_iter().collect())
    }

    #[test]
    fn counts() {
        assert_eq!(ring([0, 5, 0]).len(), 12);
        assert_eq!(base([0, 5, 0]).len(), 16);
    }

    #[test]
    fn complete_pond_is_found_from_any_hole_block() {
        let (dirt, juice) = pond([10, 64, -3]);
        for p in hole([10, 64, -3]) {
            assert_eq!(find_complete(p, |q| dirt.contains(&q), |q| juice.contains(&q)), Some([10, 64, -3]));
        }
    }

    #[test]
    fn missing_dirt_or_juice_does_not_activate() {
        let (mut dirt, mut juice) = pond([0, 64, 0]);
        let last = *ring([0, 64, 0]).first().unwrap();
        dirt.remove(&last);
        assert!(find_complete([0, 64, 0], |q| dirt.contains(&q), |q| juice.contains(&q)).is_none());
        dirt.insert(last);
        juice.remove(&[1, 64, 1]);
        assert!(find_complete([0, 64, 0], |q| dirt.contains(&q), |q| juice.contains(&q)).is_none());
    }
}
