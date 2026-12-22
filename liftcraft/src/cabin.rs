//! Desplazamiento de los bloques de la cabina, todo o nada (puro: el mundo entra como un trait).
use crate::geometry;

/// Lo que el desplazamiento necesita del mundo.
pub trait CabinWorld {
    /// Estado de un bloque y los datos de su entidad de bloque, si los tiene.
    type Block: Clone;

    /// `true` si la celda está cargada y vacía (aire).
    fn is_free(&self, pos: [i32; 3]) -> bool;
    /// El bloque de una celda; `None` si no está cargada.
    fn get(&self, pos: [i32; 3]) -> Option<Self::Block>;
    /// Coloca un bloque (con sus datos). `false` si falla.
    fn put(&mut self, pos: [i32; 3], block: &Self::Block) -> bool;
    /// Vacía una celda (aire). `false` si falla.
    fn clear(&mut self, pos: [i32; 3]) -> bool;
}

#[derive(Debug, PartialEq, Eq)]
pub enum MoveError {
    /// Una celda de destino no está libre (o no está cargada).
    Obstacle,
    /// Un bloque de la cabina no se puede leer.
    Unreadable,
    /// El mundo rechazó una escritura; se ha deshecho todo.
    WriteFailed,
}

/// Desplaza `cells` un bloque en `dir`. Si algo falla, el mundo queda como estaba.
pub fn move_cabin<W: CabinWorld>(world: &mut W, cells: &[[i32; 3]], dir: i32) -> Result<(), MoveError> {
    for c in geometry::cells_to_clear(cells, dir) {
        if !world.is_free(c) {
            return Err(MoveError::Obstacle);
        }
    }
    let mut ordered = cells.to_vec();
    geometry::move_order(&mut ordered, dir);
    // Se lee todo antes de escribir: si algo no se puede leer, no se ha tocado nada.
    let mut blocks = Vec::with_capacity(ordered.len());
    for c in &ordered {
        blocks.push(world.get(*c).ok_or(MoveError::Unreadable)?);
    }
    let mut done = 0;
    let mut failed = false;
    for (c, block) in ordered.iter().zip(blocks.iter()) {
        let to = [c[0], c[1] + dir, c[2]];
        if !world.put(to, block) {
            failed = true;
            break;
        }
        if !world.clear(*c) {
            // El destino ya está escrito: se retira para no duplicar el bloque.
            let _ = world.clear(to);
            failed = true;
            break;
        }
        done += 1;
    }
    if failed {
        // Deshacer en orden inverso: lo último que se movió vuelve primero.
        for (c, block) in ordered.iter().zip(blocks.iter()).take(done).rev() {
            let to = [c[0], c[1] + dir, c[2]];
            let _ = world.put(*c, block);
            let _ = world.clear(to);
        }
        return Err(MoveError::WriteFailed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Mundo en memoria: `None` en una celda cargada es aire; una celda ausente no está cargada.
    struct Fake {
        cells: HashMap<[i32; 3], Option<String>>,
        /// Las escrituras (put/clear) con este número fallan.
        fail_on: Option<usize>,
        writes: usize,
    }

    impl Fake {
        fn new(loaded: &[[i32; 3]]) -> Self {
            Fake { cells: loaded.iter().map(|p| (*p, None)).collect(), fail_on: None, writes: 0 }
        }

        fn column(x: i32, z: i32, y0: i32, y1: i32) -> Self {
            let loaded: Vec<[i32; 3]> = (y0..=y1).map(|y| [x, y, z]).collect();
            Fake::new(&loaded)
        }

        fn write_ok(&mut self) -> bool {
            self.writes += 1;
            self.fail_on != Some(self.writes)
        }
    }

    impl CabinWorld for Fake {
        type Block = String;
        fn is_free(&self, pos: [i32; 3]) -> bool {
            matches!(self.cells.get(&pos), Some(None))
        }
        fn get(&self, pos: [i32; 3]) -> Option<String> {
            self.cells.get(&pos).map(|b| b.clone().unwrap_or_default())
        }
        fn put(&mut self, pos: [i32; 3], block: &String) -> bool {
            if !self.write_ok() || !self.cells.contains_key(&pos) {
                return false;
            }
            self.cells.insert(pos, Some(block.clone()));
            true
        }
        fn clear(&mut self, pos: [i32; 3]) -> bool {
            if !self.write_ok() {
                return false;
            }
            self.cells.insert(pos, None);
            true
        }
    }

    fn cabin_world() -> (Fake, Vec<[i32; 3]>) {
        // Cabina 1x1 de 3 de alto en y=10..=12, con tres bloques distintos.
        let mut w = Fake::column(0, 0, 0, 30);
        w.cells.insert([0, 10, 0], Some("plataforma+motor".into()));
        w.cells.insert([0, 11, 0], Some("panel".into()));
        w.cells.insert([0, 12, 0], Some("cristal".into()));
        (w, geometry::cabin_cells(1, [0, 0], 10, 3))
    }

    fn snapshot(w: &Fake) -> Vec<([i32; 3], Option<String>)> {
        let mut v: Vec<_> = w.cells.iter().map(|(k, b)| (*k, b.clone())).collect();
        v.sort_by_key(|(k, _)| *k);
        v
    }

    #[test]
    fn moves_up_keeping_every_block() {
        let (mut w, cells) = cabin_world();
        move_cabin(&mut w, &cells, 1).unwrap();
        assert_eq!(w.cells[&[0, 10, 0]], None);
        assert_eq!(w.cells[&[0, 11, 0]].as_deref(), Some("plataforma+motor"));
        assert_eq!(w.cells[&[0, 12, 0]].as_deref(), Some("panel"));
        assert_eq!(w.cells[&[0, 13, 0]].as_deref(), Some("cristal"));
    }

    #[test]
    fn moves_down_keeping_every_block() {
        let (mut w, cells) = cabin_world();
        move_cabin(&mut w, &cells, -1).unwrap();
        assert_eq!(w.cells[&[0, 9, 0]].as_deref(), Some("plataforma+motor"));
        assert_eq!(w.cells[&[0, 10, 0]].as_deref(), Some("panel"));
        assert_eq!(w.cells[&[0, 11, 0]].as_deref(), Some("cristal"));
        assert_eq!(w.cells[&[0, 12, 0]], None);
    }

    #[test]
    fn a_full_trip_returns_to_the_start() {
        let (mut w, cells) = cabin_world();
        let start = snapshot(&w);
        let mut y = 10;
        for _ in 0..15 {
            let c = geometry::cabin_cells(1, [0, 0], y, 3);
            move_cabin(&mut w, &c, 1).unwrap();
            y += 1;
        }
        for _ in 0..15 {
            let c = geometry::cabin_cells(1, [0, 0], y, 3);
            move_cabin(&mut w, &c, -1).unwrap();
            y -= 1;
        }
        assert_eq!(snapshot(&w), start);
        let _ = cells;
    }

    #[test]
    fn obstacle_changes_nothing() {
        let (mut w, cells) = cabin_world();
        w.cells.insert([0, 13, 0], Some("piedra".into()));
        let before = snapshot(&w);
        assert_eq!(move_cabin(&mut w, &cells, 1), Err(MoveError::Obstacle));
        assert_eq!(snapshot(&w), before);
        assert_eq!(w.writes, 0);
    }

    #[test]
    fn unloaded_destination_is_an_obstacle() {
        let mut w = Fake::column(0, 0, 0, 12);
        w.cells.insert([0, 10, 0], Some("a".into()));
        let cells = geometry::cabin_cells(1, [0, 0], 10, 3);
        assert_eq!(move_cabin(&mut w, &cells, 1), Err(MoveError::Obstacle));
    }

    #[test]
    fn a_failed_write_at_any_point_restores_the_world() {
        for fail_at in 1..=6 {
            let (mut w, cells) = cabin_world();
            let before = snapshot(&w);
            w.fail_on = Some(fail_at);
            assert_eq!(move_cabin(&mut w, &cells, 1), Err(MoveError::WriteFailed), "fail_at={fail_at}");
            w.fail_on = None;
            assert_eq!(snapshot(&w), before, "fail_at={fail_at}");
        }
    }

    #[test]
    fn a_failed_write_going_down_restores_the_world() {
        for fail_at in 1..=6 {
            let (mut w, cells) = cabin_world();
            let before = snapshot(&w);
            w.fail_on = Some(fail_at);
            assert!(move_cabin(&mut w, &cells, -1).is_err());
            w.fail_on = None;
            assert_eq!(snapshot(&w), before, "fail_at={fail_at}");
        }
    }

    #[test]
    fn two_by_two_cabin_moves_as_one_structure() {
        let mut loaded = Vec::new();
        for x in 0..2 {
            for z in 0..2 {
                for y in 0..10 {
                    loaded.push([x, y, z]);
                }
            }
        }
        let mut w = Fake::new(&loaded);
        let cells = geometry::cabin_cells(2, [0, 0], 2, 2);
        for c in &cells {
            w.cells.insert(*c, Some(format!("{c:?}")));
        }
        move_cabin(&mut w, &cells, 1).unwrap();
        for c in &cells {
            let to = [c[0], c[1] + 1, c[2]];
            assert_eq!(w.cells[&to].as_deref(), Some(format!("{c:?}").as_str()));
        }
        assert_eq!(w.cells.values().filter(|b| b.is_some()).count(), cells.len());
    }
}
