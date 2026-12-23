//! Detección de árboles: lógica pura, sin depender del juego, para poder probarla con tests.
//!
//! El juego solo tiene que decir de qué tipo es cada bloque (`Cell`); aquí se decide si el tronco
//! que se rompe es la base de un árbol natural y qué troncos lo forman.

use std::collections::{HashMap, HashSet, VecDeque};

/// Máximo de bloques de tronco de un árbol.
pub const MAX_LOGS: usize = 128;
/// Altura máxima de detección sobre el bloque roto.
pub const MAX_HEIGHT: i32 = 32;
/// Cuánto puede quedar por debajo del bloque roto un tronco del mismo árbol (raíces del roble oscuro en terreno irregular).
pub const MAX_BELOW: i32 = 2;
/// Radio horizontal máximo de detección alrededor del bloque roto.
pub const MAX_RADIUS: i32 = 8;
/// Hojas naturales mínimas junto a los troncos para considerar que es un árbol y no una construcción.
pub const MIN_LEAVES: usize = 4;

/// Pasos por hojas a los que un tronco las mantiene vivas (`LeavesBlock`: con distancia 7 se caen).
pub const LEAF_REACH: u32 = 6;

pub type Pos = [i32; 3];

/// Lo que importa de un bloque para detectar árboles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Tronco natural (etiqueta de troncos, sin pelar ni "madera" completa).
    Log,
    /// Hoja que puede desaparecer sola (no colocada por un jugador).
    Leaves,
    /// Cualquier otra cosa, incluidas hojas persistentes y troncos pelados.
    Other,
}

/// Un lugar donde mirar bloques.
pub trait Terrain {
    fn cell(&mut self, pos: Pos) -> Cell;
}

/// Lo que importa de un bloque para saber qué hojas se caen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaf {
    /// Hoja natural: se cae si ningún tronco la sujeta.
    Natural,
    /// Hoja puesta por un jugador: nunca se cae, pero transmite la sujeción a sus vecinas.
    Placed,
    /// Bloque que sujeta hojas (cualquier tronco, también los pelados y los de otros árboles).
    Support,
    /// Cualquier otra cosa.
    Other,
}

/// Un lugar donde mirar hojas.
pub trait Canopy {
    fn leaf(&mut self, pos: Pos) -> Leaf;
}

/// ¿Está `pos` dentro del cubo de detección de un árbol cuya base rota es `origin`?
fn in_bounds(origin: Pos, pos: Pos) -> bool {
    let dy = pos[1] - origin[1];
    (-MAX_BELOW..=MAX_HEIGHT).contains(&dy)
        && (pos[0] - origin[0]).abs() <= MAX_RADIUS
        && (pos[2] - origin[2]).abs() <= MAX_RADIUS
}

/// Vecinos de un bloque, incluidas las diagonales (las ramas del acacia o el cerezo se tocan por una arista).
fn neighbours(pos: Pos) -> impl Iterator<Item = Pos> {
    (-1..=1).flat_map(move |dx| {
        (-1..=1).flat_map(move |dy| {
            (-1..=1).filter_map(move |dz| {
                (dx != 0 || dy != 0 || dz != 0).then_some([pos[0] + dx, pos[1] + dy, pos[2] + dz])
            })
        })
    })
}

/// Troncos del árbol al que pertenece `origin`, con `origin` el primero y el resto de abajo arriba.
///
/// Es `None` (se rompe un solo bloque como siempre) si:
/// - `origin` no es un tronco o no es la base (debajo hay otro tronco);
/// - no hay más troncos conectados;
/// - hay más de [`MAX_LOGS`] troncos conectados;
/// - no hay una estructura vegetal reconocible: menos de [`MIN_LEAVES`] hojas naturales pegadas a los troncos.
pub fn detect(terrain: &mut impl Terrain, origin: Pos) -> Option<Vec<Pos>> {
    let mut cache: HashMap<Pos, Cell> = HashMap::new();
    let mut cell = |terrain: &mut dyn Terrain, pos: Pos| *cache.entry(pos).or_insert_with(|| terrain.cell(pos));

    if cell(terrain, origin) != Cell::Log {
        return None;
    }
    // Solo la base del tronco activa la tala: nada de talar un árbol por la mitad.
    if cell(terrain, [origin[0], origin[1] - 1, origin[2]]) == Cell::Log {
        return None;
    }

    let mut seen: HashSet<Pos> = HashSet::from([origin]);
    let mut queue = VecDeque::from([origin]);
    let mut logs = vec![origin];
    let mut leaves: HashSet<Pos> = HashSet::new();
    while let Some(pos) = queue.pop_front() {
        for next in neighbours(pos) {
            if !in_bounds(origin, next) || !seen.insert(next) {
                continue;
            }
            match cell(terrain, next) {
                Cell::Log => {
                    if logs.len() >= MAX_LOGS {
                        return None;
                    }
                    logs.push(next);
                    queue.push_back(next);
                }
                Cell::Leaves => {
                    leaves.insert(next);
                }
                Cell::Other => {}
            }
        }
    }
    if logs.len() < 2 || leaves.len() < MIN_LEAVES {
        return None;
    }
    logs[1..].sort_by_key(|p| (p[1], (p[0] - origin[0]).abs() + (p[2] - origin[2]).abs(), p[0], p[2]));
    Some(logs)
}

/// Vecinos que comparten cara: por ellos se mide la distancia de las hojas al tronco.
fn faces(pos: Pos) -> [Pos; 6] {
    let [x, y, z] = pos;
    [[x + 1, y, z], [x - 1, y, z], [x, y + 1, z], [x, y - 1, z], [x, y, z + 1], [x, y, z - 1]]
}

/// Hojas que se caerían solas tras talar `felled` (posiciones donde ya no hay tronco), de abajo arriba.
///
/// Es la regla del juego: caen las hojas naturales que sujetaban esos troncos y que no quedan a
/// [`LEAF_REACH`] pasos o menos de otro tronco en pie. Las del árbol de al lado se quedan.
pub fn orphan_leaves(canopy: &mut impl Canopy, felled: &[Pos]) -> Vec<Pos> {
    // Hojas alrededor de los troncos talados. Se mira hasta el doble de lejos porque la sujeción de una
    // hoja del borde puede llegar desde otro tronco, a su vez a LEAF_REACH pasos.
    let mut seen: HashSet<Pos> = felled.iter().copied().collect();
    let mut near: HashMap<Pos, (Leaf, u32)> = HashMap::new();
    let mut supported: HashMap<Pos, u32> = HashMap::new();
    let mut supports = VecDeque::new();
    let mut queue: VecDeque<(Pos, u32)> = felled.iter().map(|&pos| (pos, 0)).collect();
    while let Some((pos, steps)) = queue.pop_front() {
        for next in faces(pos) {
            if !seen.insert(next) {
                continue;
            }
            match canopy.leaf(next) {
                leaf @ (Leaf::Natural | Leaf::Placed) if steps < 2 * LEAF_REACH => {
                    near.insert(next, (leaf, steps + 1));
                    queue.push_back((next, steps + 1));
                }
                Leaf::Support => supports.push_back((next, 0)),
                _ => {}
            }
        }
    }
    // Desde los troncos que siguen en pie, qué hojas quedan sujetas.
    while let Some((pos, steps)) = supports.pop_front() {
        if steps == LEAF_REACH {
            continue;
        }
        for next in faces(pos) {
            if near.contains_key(&next) && !supported.contains_key(&next) {
                supported.insert(next, steps + 1);
                supports.push_back((next, steps + 1));
            }
        }
    }
    let mut leaves: Vec<Pos> = near
        .into_iter()
        .filter(|(pos, (leaf, steps))| *leaf == Leaf::Natural && *steps <= LEAF_REACH && !supported.contains_key(pos))
        .map(|(pos, _)| pos)
        .collect();
    leaves.sort_by_key(|p| (p[1], p[0], p[2]));
    leaves
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un mundo de juguete: lo que no está en el mapa es aire.
    #[derive(Default)]
    struct Toy(HashMap<Pos, Cell>);

    impl Toy {
        fn set(&mut self, pos: Pos, cell: Cell) -> &mut Self {
            self.0.insert(pos, cell);
            self
        }
        fn trunk(&mut self, x: i32, z: i32, from: i32, to: i32) -> &mut Self {
            for y in from..=to {
                self.set([x, y, z], Cell::Log);
            }
            self
        }
        /// Hojas en un cubo de 5x3x5 alrededor de la copa que no pisan los troncos.
        fn crown(&mut self, x: i32, y: i32, z: i32) -> &mut Self {
            for dx in -2..=2 {
                for dy in -1..=1 {
                    for dz in -2..=2 {
                        self.0.entry([x + dx, y + dy, z + dz]).or_insert(Cell::Leaves);
                    }
                }
            }
            self
        }
    }

    impl Terrain for Toy {
        fn cell(&mut self, pos: Pos) -> Cell {
            self.0.get(&pos).copied().unwrap_or(Cell::Other)
        }
    }

    /// Para las hojas, en el mundo de juguete todos los troncos sujetan.
    impl Canopy for Toy {
        fn leaf(&mut self, pos: Pos) -> Leaf {
            match self.cell(pos) {
                Cell::Log => Leaf::Support,
                Cell::Leaves => Leaf::Natural,
                Cell::Other => Leaf::Other,
            }
        }
    }

    /// Tala los troncos y devuelve las hojas que se caen.
    fn fell(world: &mut Toy, logs: &[Pos]) -> Vec<Pos> {
        for pos in logs {
            world.0.remove(pos);
        }
        orphan_leaves(world, logs)
    }

    #[test]
    fn a_lone_tree_loses_every_leaf() {
        let mut world = oak();
        let all = world.0.values().filter(|c| **c == Cell::Leaves).count();
        let logs = detect(&mut world, [0, 1, 0]).expect("un árbol");
        let leaves = fell(&mut world, &logs);
        assert_eq!(leaves.len(), all);
        assert!(leaves.windows(2).all(|w| w[0][1] <= w[1][1]), "de abajo arriba");
    }

    #[test]
    fn leaves_held_by_another_tree_stay() {
        // Una fila de hojas de x=1 a x=11 entre el tronco talado (x=0) y otro en pie (x=12).
        let mut world = Toy::default();
        for x in 1..=11 {
            world.set([x, 5, 0], Cell::Leaves);
        }
        world.set([12, 5, 0], Cell::Log);
        let leaves = orphan_leaves(&mut world, &[[0, 5, 0]]);
        assert_eq!(leaves, (1..=5).map(|x| [x, 5, 0]).collect::<Vec<_>>());
    }

    #[test]
    fn leaves_still_held_by_the_same_tree_stay() {
        // El hacha se rompe tras el primer tronco: la copa sigue sujeta por los demás.
        assert!(fell(&mut oak(), &[[0, 1, 0]]).is_empty());
    }

    #[test]
    fn leaves_touching_only_by_an_edge_are_not_reached() {
        let mut world = Toy::default();
        world.set([1, 5, 0], Cell::Leaves).set([2, 6, 0], Cell::Leaves);
        assert_eq!(orphan_leaves(&mut world, &[[0, 5, 0]]), vec![[1, 5, 0]]);
    }

    #[test]
    fn placed_leaves_stay_but_pass_the_support_on() {
        struct Row(bool);
        impl Canopy for Row {
            fn leaf(&mut self, pos: Pos) -> Leaf {
                match pos {
                    [1 | 3, 0, 0] => Leaf::Natural,
                    [2, 0, 0] => Leaf::Placed,
                    [4, 0, 0] if self.0 => Leaf::Support,
                    _ => Leaf::Other,
                }
            }
        }
        assert_eq!(orphan_leaves(&mut Row(false), &[[0, 0, 0]]), vec![[1, 0, 0], [3, 0, 0]]);
        assert!(orphan_leaves(&mut Row(true), &[[0, 0, 0]]).is_empty());
    }

    fn oak() -> Toy {
        let mut world = Toy::default();
        world.trunk(0, 0, 1, 5).crown(0, 5, 0);
        world
    }

    #[test]
    fn a_simple_tree_is_felled_from_the_bottom() {
        let logs = detect(&mut oak(), [0, 1, 0]).expect("un árbol");
        assert_eq!(logs.len(), 5);
        assert_eq!(logs[0], [0, 1, 0]);
        assert!(logs.windows(2).skip(1).all(|w| w[0][1] <= w[1][1]), "de abajo arriba: {logs:?}");
    }

    #[test]
    fn breaking_the_middle_of_the_trunk_does_nothing() {
        assert_eq!(detect(&mut oak(), [0, 3, 0]), None);
    }

    #[test]
    fn something_that_is_not_a_log_does_nothing() {
        assert_eq!(detect(&mut oak(), [3, 1, 3]), None);
    }

    #[test]
    fn a_log_tower_without_leaves_is_not_a_tree() {
        let mut world = Toy::default();
        world.trunk(0, 0, 1, 10);
        assert_eq!(detect(&mut world, [0, 1, 0]), None);
    }

    #[test]
    fn a_few_stray_leaves_are_not_a_tree() {
        let mut world = Toy::default();
        world.trunk(0, 0, 1, 10);
        for i in 0..(MIN_LEAVES as i32 - 1) {
            world.set([1, 3 + i, 0], Cell::Leaves);
        }
        assert_eq!(detect(&mut world, [0, 1, 0]), None);
    }

    #[test]
    fn a_single_log_is_left_to_the_normal_break() {
        let mut world = Toy::default();
        world.trunk(0, 0, 1, 1).crown(0, 2, 0);
        assert_eq!(detect(&mut world, [0, 1, 0]), None);
    }

    #[test]
    fn disconnected_logs_are_not_part_of_the_tree() {
        let mut world = oak();
        world.trunk(4, 0, 1, 5); // a cuatro bloques, sin tocarse
        let logs = detect(&mut world, [0, 1, 0]).expect("un árbol");
        assert_eq!(logs.len(), 5);
        assert!(logs.iter().all(|p| p[0] == 0));
    }

    #[test]
    fn diagonal_branches_belong_to_the_tree() {
        let mut world = oak();
        world.set([1, 6, 1], Cell::Log).set([2, 7, 2], Cell::Log);
        let logs = detect(&mut world, [0, 1, 0]).expect("un árbol");
        assert_eq!(logs.len(), 7);
        assert!(logs.contains(&[2, 7, 2]));
    }

    #[test]
    fn a_two_by_two_trunk_is_felled_whole() {
        let mut world = Toy::default();
        for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            world.trunk(x, z, 1, 6);
        }
        world.crown(0, 6, 0).crown(1, 6, 1);
        assert_eq!(detect(&mut world, [1, 1, 1]).expect("un árbol").len(), 24);
    }

    #[test]
    fn the_height_limit_cuts_the_tree() {
        let mut world = Toy::default();
        world.trunk(0, 0, 1, 1 + MAX_HEIGHT + 5).crown(0, 5, 0);
        let logs = detect(&mut world, [0, 1, 0]).expect("un árbol");
        assert_eq!(logs.len() as i32, MAX_HEIGHT + 1);
        assert!(logs.iter().all(|p| p[1] - 1 <= MAX_HEIGHT));
    }

    #[test]
    fn the_radius_limit_cuts_the_tree() {
        let mut world = oak();
        for x in 1..=MAX_RADIUS + 3 {
            world.set([x, 5, 0], Cell::Log);
        }
        let logs = detect(&mut world, [0, 1, 0]).expect("un árbol");
        assert!(logs.iter().all(|p| p[0].abs() <= MAX_RADIUS));
        assert!(logs.contains(&[MAX_RADIUS, 5, 0]));
        assert!(!logs.contains(&[MAX_RADIUS + 1, 5, 0]));
    }

    #[test]
    fn more_than_the_log_limit_is_not_a_tree() {
        let mut world = oak();
        // Un muro de madera pegado al árbol.
        for x in 1..=8 {
            for y in 1..=MAX_HEIGHT {
                world.set([x, y, 0], Cell::Log);
            }
        }
        assert_eq!(detect(&mut world, [0, 1, 0]), None);
    }

    #[test]
    fn exactly_the_log_limit_is_still_a_tree() {
        let mut world = Toy::default();
        world.trunk(0, 0, 1, 32).trunk(1, 0, 1, 32).trunk(2, 0, 1, 32).trunk(3, 0, 1, 32);
        assert_eq!(MAX_LOGS, 128);
        world.crown(0, 20, 0);
        assert_eq!(detect(&mut world, [0, 1, 0]).expect("un árbol").len(), MAX_LOGS);
        world.set([4, 1, 0], Cell::Log);
        assert_eq!(detect(&mut world, [0, 1, 0]), None);
    }

    #[test]
    fn a_cabin_with_player_leaves_is_not_a_tree() {
        // Troncos con "hojas" persistentes (que el juego clasifica como Other).
        let mut world = Toy::default();
        world.trunk(0, 0, 1, 6);
        for y in 1..=6 {
            world.set([1, y, 0], Cell::Other);
        }
        assert_eq!(detect(&mut world, [0, 1, 0]), None);
    }

    #[test]
    fn a_log_standing_on_another_log_is_not_a_base() {
        let mut world = oak();
        world.set([0, 0, 0], Cell::Log);
        assert_eq!(detect(&mut world, [0, 1, 0]), None);
        assert!(detect(&mut world, [0, 0, 0]).is_some());
    }
}
