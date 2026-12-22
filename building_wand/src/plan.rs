//! El plan de una operación: qué posiciones se rellenan, cuáles no y por qué, y los contadores.
//! Lo comparten el cliente (previsualización) y el servidor (que lo recalcula y decide él).
use crate::config::Limits;
use crate::shape::{Pos, Shape, dist2};

/// Lo que hay en una posición del mundo, según lo que le importa a la varita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Aire o algo reemplazable (hierba alta, agua...): se puede construir sin más.
    Free,
    /// Un bloque sólido: solo se pisa con «reemplazar».
    Solid,
    /// Ya es el bloque que se iba a poner: no hace falta tocarlo.
    Same,
    /// Nunca se toca (irrompible, con inventario, chunk sin cargar...).
    Protected,
}

/// Quién dice qué hay en cada posición.
pub trait World {
    fn cell(&self, pos: Pos) -> Cell;
}

/// Qué se hará con cada posición.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Se colocará.
    Ok,
    /// Es válida pero no hay material para ella.
    NoMaterial,
    /// Está ocupada y no se puede reemplazar.
    Occupied,
    /// Queda más lejos del alcance.
    OutOfRange,
    /// Sobra por encima del máximo de bloques.
    Omitted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub pos: Pos,
    pub status: Status,
    /// Hay un bloque sólido debajo que se pisaría (solo con «reemplazar»).
    pub replaces: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Las posiciones que se colocan primero (`Ok`, `NoMaterial`), por cercanía al primer punto,
    /// y después las demás.
    pub entries: Vec<Entry>,
    /// Posiciones de la forma.
    pub total: usize,
    /// Posiciones válidas tras límites: los bloques necesarios.
    pub valid: usize,
    /// Material disponible (`None` en creativo: no se gasta nada).
    pub available: Option<u32>,
    /// Bloques que faltan.
    pub missing: u32,
    pub occupied: usize,
    pub out_of_range: usize,
    pub omitted: usize,
    /// La forma es demasiado grande para siquiera calcularla.
    pub too_big: bool,
}

impl Plan {
    /// Posiciones que se colocarían de verdad, en el orden en que se construyen.
    pub fn placeable(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.status == Status::Ok)
    }

    pub fn placeable_count(&self) -> usize {
        self.placeable().count()
    }
}

pub struct Params {
    pub shape: Shape,
    pub replace: bool,
    pub limits: Limits,
    /// Los ojos del jugador, para el alcance.
    pub eye: [f64; 3],
    /// Unidades del material que tiene; `None` si no se gasta (creativo).
    pub available: Option<u32>,
}

/// ¿Cae la posición dentro del alcance? El centro del bloque a menos de `max_distance`.
pub fn in_range(eye: [f64; 3], pos: Pos, max_distance: u32) -> bool {
    let d: f64 = (0..3)
        .map(|i| {
            let c = f64::from(pos[i]) + 0.5 - eye[i];
            c * c
        })
        .sum();
    d <= f64::from(max_distance) * f64::from(max_distance)
}

pub fn compute(world: &dyn World, p: &Params) -> Plan {
    let mut plan = Plan {
        available: p.available,
        ..Plan::default()
    };
    if p.shape.len() > crate::shape::MAX_SHAPE {
        plan.too_big = true;
        return plan;
    }
    let replace = p.replace && p.limits.allow_replace;
    let positions = p.shape.positions();
    plan.total = positions.len();

    let mut candidates: Vec<(Pos, bool)> = Vec::new();
    let mut rest: Vec<Entry> = Vec::new();
    for pos in positions {
        if !in_range(p.eye, pos, p.limits.max_distance) {
            plan.out_of_range += 1;
            rest.push(Entry {
                pos,
                status: Status::OutOfRange,
                replaces: false,
            });
            continue;
        }
        match world.cell(pos) {
            Cell::Free => candidates.push((pos, false)),
            Cell::Solid if replace => candidates.push((pos, true)),
            Cell::Solid | Cell::Same | Cell::Protected => {
                plan.occupied += 1;
                rest.push(Entry {
                    pos,
                    status: Status::Occupied,
                    replaces: false,
                });
            }
        }
    }

    // Se construye desde el primer punto hacia fuera; lo que pasa del máximo se omite.
    candidates.sort_by_key(|(pos, _)| dist2(p.shape.a, *pos));
    let keep = (p.limits.max_blocks as usize).min(candidates.len());
    plan.omitted = candidates.len() - keep;
    plan.valid = keep;
    let have = p.available.map_or(usize::MAX, |n| n as usize);
    plan.missing = keep.saturating_sub(have).min(u32::MAX as usize) as u32;

    let mut entries = Vec::with_capacity(plan.total);
    for (i, (pos, replaces)) in candidates.into_iter().enumerate() {
        let status = if i >= keep {
            Status::Omitted
        } else if i >= have {
            Status::NoMaterial
        } else {
            Status::Ok
        };
        entries.push(Entry {
            pos,
            status,
            replaces,
        });
    }
    entries.extend(rest);
    plan.entries = entries;
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::{Mode, Plane};
    use std::collections::HashMap;

    struct Fake(HashMap<Pos, Cell>);

    impl World for Fake {
        fn cell(&self, pos: Pos) -> Cell {
            self.0.get(&pos).copied().unwrap_or(Cell::Free)
        }
    }

    fn params(shape: Shape) -> Params {
        Params {
            shape,
            replace: false,
            limits: Limits::default(),
            eye: [0.5, 1.6, 0.5],
            available: Some(1000),
        }
    }

    fn line(n: i32) -> Shape {
        Shape::new(Mode::Line, [0, 0, 0], [n - 1, 0, 0], Plane::Z)
    }

    #[test]
    fn a_clear_line_is_all_placeable() {
        let plan = compute(&Fake(HashMap::new()), &params(line(10)));
        assert_eq!(plan.total, 10);
        assert_eq!(plan.valid, 10);
        assert_eq!(plan.placeable_count(), 10);
        assert_eq!(plan.missing, 0);
    }

    #[test]
    fn occupied_positions_are_skipped_and_counted() {
        let mut w = HashMap::new();
        w.insert([2, 0, 0], Cell::Solid);
        w.insert([3, 0, 0], Cell::Protected);
        w.insert([4, 0, 0], Cell::Same);
        let plan = compute(&Fake(w), &params(line(10)));
        assert_eq!(plan.occupied, 3);
        assert_eq!(plan.valid, 7);
        assert!(
            plan.entries
                .iter()
                .any(|e| e.pos == [2, 0, 0] && e.status == Status::Occupied)
        );
    }

    #[test]
    fn replace_steps_on_solids_but_never_on_protected() {
        let mut w = HashMap::new();
        w.insert([2, 0, 0], Cell::Solid);
        w.insert([3, 0, 0], Cell::Protected);
        let mut p = params(line(5));
        p.replace = true;
        let plan = compute(&Fake(w), &p);
        assert_eq!(plan.valid, 4);
        let e = plan.entries.iter().find(|e| e.pos == [2, 0, 0]).unwrap();
        assert!(e.replaces && e.status == Status::Ok);
        let prot = plan.entries.iter().find(|e| e.pos == [3, 0, 0]).unwrap();
        assert_eq!(prot.status, Status::Occupied);
    }

    #[test]
    fn replace_is_ignored_when_the_server_forbids_it() {
        let mut w = HashMap::new();
        w.insert([2, 0, 0], Cell::Solid);
        let mut p = params(line(5));
        p.replace = true;
        p.limits.allow_replace = false;
        let plan = compute(&Fake(w), &p);
        assert_eq!(plan.valid, 4);
        assert_eq!(plan.occupied, 1);
    }

    #[test]
    fn the_block_limit_cuts_the_farthest_from_the_first_point() {
        let floor = Shape::new(Mode::Floor, [0, 0, 0], [9, 0, 9], Plane::Z);
        let plan = compute(&Fake(HashMap::new()), &params(floor));
        assert_eq!(plan.total, 100);
        assert_eq!(plan.valid, 64);
        assert_eq!(plan.omitted, 36);
        let placed: Vec<Pos> = plan.placeable().map(|e| e.pos).collect();
        assert_eq!(placed.len(), 64);
        assert_eq!(placed[0], [0, 0, 0]);
        let far = |p: Pos| dist2([0, 0, 0], p);
        assert!(placed.windows(2).all(|w| far(w[0]) <= far(w[1])), "de cerca a lejos");
        let worst_kept = placed.iter().map(|p| far(*p)).max().unwrap();
        assert!(
            plan.entries
                .iter()
                .filter(|e| e.status == Status::Omitted)
                .all(|e| far(e.pos) >= worst_kept)
        );
    }

    #[test]
    fn the_limit_is_configurable() {
        let mut p = params(line(20));
        p.limits.max_blocks = 5;
        p.limits.max_distance = 64;
        let plan = compute(&Fake(HashMap::new()), &p);
        assert_eq!(plan.valid, 5);
        assert_eq!(plan.omitted, 15);
    }

    #[test]
    fn far_positions_are_out_of_range() {
        let mut p = params(line(40));
        p.limits.max_distance = 16;
        p.limits.max_blocks = 1000;
        let plan = compute(&Fake(HashMap::new()), &p);
        assert!(plan.out_of_range > 0);
        assert_eq!(plan.valid + plan.out_of_range, 40);
        assert!(
            plan.entries
                .iter()
                .filter(|e| e.status == Status::OutOfRange)
                .all(|e| e.pos[0] > 10)
        );
    }

    #[test]
    fn missing_material_marks_the_last_blocks() {
        let mut p = params(line(10));
        p.available = Some(6);
        let plan = compute(&Fake(HashMap::new()), &p);
        assert_eq!(plan.valid, 10);
        assert_eq!(plan.missing, 4);
        assert_eq!(plan.placeable_count(), 6);
        let no_mat = plan
            .entries
            .iter()
            .filter(|e| e.status == Status::NoMaterial)
            .count();
        assert_eq!(no_mat, 4);
    }

    #[test]
    fn creative_never_runs_out() {
        let mut p = params(line(10));
        p.available = None;
        let plan = compute(&Fake(HashMap::new()), &p);
        assert_eq!(plan.missing, 0);
        assert_eq!(plan.placeable_count(), 10);
    }

    #[test]
    fn nothing_is_placed_without_material() {
        let mut p = params(line(3));
        p.available = Some(0);
        let plan = compute(&Fake(HashMap::new()), &p);
        assert_eq!(plan.missing, 3);
        assert_eq!(plan.placeable_count(), 0);
    }

    #[test]
    fn a_cube_only_fills_what_is_free() {
        let mut w = HashMap::new();
        w.insert([0, 0, 0], Cell::Solid);
        w.insert([1, 1, 1], Cell::Same);
        let shape = Shape::new(Mode::Cube, [0, 0, 0], [1, 1, 1], Plane::Z);
        let plan = compute(&Fake(w), &params(shape));
        assert_eq!(plan.total, 8);
        assert_eq!(plan.valid, 6);
    }

    #[test]
    fn too_big_shapes_are_not_computed() {
        let shape = Shape::new(Mode::Cube, [0, 0, 0], [500, 500, 500], Plane::Z);
        let plan = compute(&Fake(HashMap::new()), &params(shape));
        assert!(plan.too_big);
        assert!(plan.entries.is_empty());
    }

    #[test]
    fn range_uses_block_centres() {
        assert!(in_range([0.5, 0.5, 0.5], [16, 0, 0], 16));
        assert!(!in_range([0.5, 0.5, 0.5], [17, 0, 0], 16));
    }
}
