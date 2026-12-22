//! Geometría del hueco y la cabina (pura): las consultas al mundo entran como cierres.
use crate::model::{MAX_CABIN_HEIGHT, MAX_SIZE};

#[derive(Debug, PartialEq, Eq)]
pub enum GeomError {
    /// La plataforma no es un cuadrado completo.
    NotSquare,
    /// La plataforma supera 3x3.
    TooBig,
    /// No hay plataforma bajo el motor.
    NoPlatform,
    /// Falta alguna de las dos líneas de guías continuas.
    MissingRails,
}

/// Plataforma bajo el motor: lado y esquina mínima. `is_platform` dice si en esa posición hay un
/// bloque de plataforma (o el propio motor).
pub fn detect_platform(motor: [i32; 3], is_platform: impl Fn([i32; 3]) -> bool) -> Result<(u8, [i32; 2]), GeomError> {
    if !is_platform(motor) {
        return Err(GeomError::NoPlatform);
    }
    let reach = i32::from(MAX_SIZE);
    // Componente conectada (en 4 direcciones) con una caja de búsqueda acotada.
    let mut cells: Vec<[i32; 2]> = vec![[motor[0], motor[2]]];
    let mut i = 0;
    while i < cells.len() {
        let [x, z] = cells[i];
        i += 1;
        for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            let n = [x + dx, z + dz];
            if (n[0] - motor[0]).abs() > reach || (n[1] - motor[2]).abs() > reach || cells.contains(&n) {
                continue;
            }
            if is_platform([n[0], motor[1], n[1]]) {
                cells.push(n);
            }
        }
    }
    let min_x = cells.iter().map(|c| c[0]).min().unwrap_or(motor[0]);
    let max_x = cells.iter().map(|c| c[0]).max().unwrap_or(motor[0]);
    let min_z = cells.iter().map(|c| c[1]).min().unwrap_or(motor[2]);
    let max_z = cells.iter().map(|c| c[1]).max().unwrap_or(motor[2]);
    let (w, d) = (max_x - min_x + 1, max_z - min_z + 1);
    if w != d || cells.len() as i32 != w * d {
        return Err(if w > reach || d > reach { GeomError::TooBig } else { GeomError::NotSquare });
    }
    if w > reach {
        return Err(GeomError::TooBig);
    }
    Ok((w as u8, [min_x, min_z]))
}

/// Altura de la cabina: la plataforma más las capas contiguas encima con alguna pieza de cabina
/// (cristal de ascensor, panel interior...), hasta 3 en total.
pub fn cabin_height(size: u8, min_xz: [i32; 2], y: i32, is_cabin_part: impl Fn([i32; 3]) -> bool) -> u8 {
    let n = i32::from(size);
    let mut height = 1;
    for layer in 1..MAX_CABIN_HEIGHT {
        let any = (0..n).any(|dx| (0..n).any(|dz| is_cabin_part([min_xz[0] + dx, y + layer, min_xz[1] + dz])));
        if !any {
            break;
        }
        height += 1;
    }
    height as u8
}

/// Todas las celdas de la cabina con la plataforma en `y`.
pub fn cabin_cells(size: u8, min_xz: [i32; 2], y: i32, height: u8) -> Vec<[i32; 3]> {
    let n = i32::from(size);
    let mut out = Vec::new();
    for layer in 0..i32::from(height) {
        for dx in 0..n {
            for dz in 0..n {
                out.push([min_xz[0] + dx, y + layer, min_xz[1] + dz]);
            }
        }
    }
    out
}

/// Celdas donde van las puertas de una planta: las vecinas ortogonales de la plataforma (fuera de
/// ella), en las dos capas que hay encima del suelo de la planta (`floor_y` es el nivel de la plataforma).
pub fn entrance_cells(size: u8, min_xz: [i32; 2], floor_y: i32) -> Vec<[i32; 3]> {
    let n = i32::from(size);
    let inside = |x: i32, z: i32| x >= min_xz[0] && x < min_xz[0] + n && z >= min_xz[1] && z < min_xz[1] + n;
    let mut out = Vec::new();
    for dx in 0..n {
        for dz in 0..n {
            let (x, z) = (min_xz[0] + dx, min_xz[1] + dz);
            for [ox, oz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
                let (nx, nz) = (x + ox, z + oz);
                if inside(nx, nz) {
                    continue;
                }
                for layer in 1..MAX_CABIN_HEIGHT {
                    out.push([nx, floor_y + layer, nz]);
                }
            }
        }
    }
    out
}

/// Celdas que deben estar libres para desplazar la cabina un bloque en `dir` (`+1` o `-1`):
/// las que ocupará y no ocupa ya.
pub fn cells_to_clear(cells: &[[i32; 3]], dir: i32) -> Vec<[i32; 3]> {
    cells
        .iter()
        .map(|c| [c[0], c[1] + dir, c[2]])
        .filter(|c| !cells.contains(c))
        .collect()
}

/// Orden de movimiento: al subir se mueve primero lo de arriba; al bajar, lo de abajo.
pub fn move_order(cells: &mut [[i32; 3]], dir: i32) {
    cells.sort_by_key(|c| if dir > 0 { -c[1] } else { c[1] });
}

/// Comprueba las dos líneas de guías: en lados opuestos de la plataforma, continuas desde el nivel
/// más bajo hasta lo más alto que alcanza la cabina. Devuelve el eje (`x`: oeste y este; `z`:
/// norte y sur). Con las dos posibles prefiere la que ya estaba (`prefer`).
pub fn check_rails(
    size: u8,
    min_xz: [i32; 2],
    y_low: i32,
    y_top: i32,
    prefer: char,
    is_rail: impl Fn([i32; 3]) -> bool,
) -> Result<char, GeomError> {
    let n = i32::from(size);
    let column = |x: i32, z: i32| (y_low..=y_top).all(|y| is_rail([x, y, z]));
    // Lado `x`: columnas en min_x - 1 y min_x + n, con algún z de la plataforma.
    let axis_x = (0..n).any(|dz| column(min_xz[0] - 1, min_xz[1] + dz)) && (0..n).any(|dz| column(min_xz[0] + n, min_xz[1] + dz));
    let axis_z = (0..n).any(|dx| column(min_xz[0] + dx, min_xz[1] - 1)) && (0..n).any(|dx| column(min_xz[0] + dx, min_xz[1] + n));
    match (axis_x, axis_z) {
        (true, true) => Ok(if prefer == 'z' { 'z' } else { 'x' }),
        (true, false) => Ok('x'),
        (false, true) => Ok('z'),
        (false, false) => Err(GeomError::MissingRails),
    }
}

/// Distancia horizontal (la mayor de los dos ejes) de un panel a la plataforma.
pub fn panel_distance(panel: [i32; 3], size: u8, min_xz: [i32; 2]) -> i32 {
    let n = i32::from(size);
    let dx = (min_xz[0] - panel[0]).max(panel[0] - (min_xz[0] + n - 1)).max(0);
    let dz = (min_xz[1] - panel[2]).max(panel[2] - (min_xz[1] + n - 1)).max(0);
    dx.max(dz)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn set(cells: &[[i32; 3]]) -> impl Fn([i32; 3]) -> bool {
        let s: HashSet<[i32; 3]> = cells.iter().copied().collect();
        move |p| s.contains(&p)
    }

    #[test]
    fn detects_sizes_one_to_three() {
        for n in 1..=3 {
            let cells: Vec<[i32; 3]> = (0..n).flat_map(|x| (0..n).map(move |z| [5 + x, 64, 9 + z])).collect();
            let (size, min) = detect_platform([5 + n - 1, 64, 9], set(&cells)).unwrap();
            assert_eq!((i32::from(size), min), (n, [5, 9]));
        }
    }

    #[test]
    fn rejects_bad_platforms() {
        // Sin plataforma.
        assert_eq!(detect_platform([0, 0, 0], set(&[])), Err(GeomError::NoPlatform));
        // Rectángulo 2x1.
        assert_eq!(detect_platform([0, 5, 0], set(&[[0, 5, 0], [1, 5, 0]])), Err(GeomError::NotSquare));
        // 2x2 con un hueco.
        assert_eq!(detect_platform([0, 5, 0], set(&[[0, 5, 0], [1, 5, 0], [0, 5, 1]])), Err(GeomError::NotSquare));
        // 4x4 completo.
        let big: Vec<[i32; 3]> = (0..4).flat_map(|x| (0..4).map(move |z| [x, 5, z])).collect();
        assert_eq!(detect_platform([1, 5, 1], set(&big)), Err(GeomError::TooBig));
    }

    #[test]
    fn platform_in_another_layer_is_ignored() {
        let cells = [[0, 5, 0], [1, 6, 0]];
        assert_eq!(detect_platform([0, 5, 0], set(&cells)), Ok((1, [0, 0])));
    }

    #[test]
    fn cabin_height_counts_contiguous_layers() {
        let parts = [[0, 65, 0], [0, 66, 0]];
        assert_eq!(cabin_height(1, [0, 0], 64, set(&parts)), 3);
        assert_eq!(cabin_height(1, [0, 0], 64, set(&[[0, 65, 0]])), 2);
        assert_eq!(cabin_height(1, [0, 0], 64, set(&[])), 1);
        // Hueco entre capas: no cuenta lo de más arriba.
        assert_eq!(cabin_height(1, [0, 0], 64, set(&[[0, 66, 0]])), 1);
        // Nunca más de 3 de altura.
        let many = [[0, 65, 0], [0, 66, 0], [0, 67, 0]];
        assert_eq!(cabin_height(1, [0, 0], 64, set(&many)), 3);
    }

    #[test]
    fn entrances_surround_the_platform_without_corners() {
        let one = entrance_cells(1, [5, 5], 64);
        assert_eq!(one.len(), 4 * 2);
        assert!(one.contains(&[4, 65, 5]) && one.contains(&[6, 66, 5]));
        assert!(!one.contains(&[4, 65, 4]), "las esquinas no son entradas");
        let two = entrance_cells(2, [0, 0], 10);
        assert_eq!(two.len(), 8 * 2);
        assert!(two.iter().all(|c| c[1] == 11 || c[1] == 12));
        let three = entrance_cells(3, [0, 0], 0);
        assert_eq!(three.len(), 12 * 2);
        // Ninguna entrada cae dentro de la plataforma.
        assert!(three.iter().all(|c| !(0..3).contains(&c[0]) || !(0..3).contains(&c[2])));
    }

    #[test]
    fn cabin_cells_cover_the_box() {
        let cells = cabin_cells(2, [4, 4], 10, 3);
        assert_eq!(cells.len(), 12);
        assert!(cells.contains(&[5, 12, 5]));
    }

    #[test]
    fn clearance_cells_exclude_own_cells() {
        let cells = cabin_cells(1, [0, 0], 10, 3);
        assert_eq!(cells_to_clear(&cells, 1), vec![[0, 13, 0]]);
        assert_eq!(cells_to_clear(&cells, -1), vec![[0, 9, 0]]);
    }

    #[test]
    fn move_order_never_overwrites() {
        let mut cells = cabin_cells(1, [0, 0], 10, 3);
        move_order(&mut cells, 1);
        assert_eq!(cells[0][1], 12, "al subir se mueve primero lo de arriba");
        move_order(&mut cells, -1);
        assert_eq!(cells[0][1], 10, "al bajar, lo de abajo");
    }

    fn rails(x: i32, z: i32, y0: i32, y1: i32) -> Vec<[i32; 3]> {
        (y0..=y1).map(|y| [x, y, z]).collect()
    }

    #[test]
    fn two_continuous_rails_are_required() {
        // Plataforma 1x1 en (5, 5); guías al oeste (4) y al este (6).
        let mut r = rails(4, 5, 60, 80);
        r.extend(rails(6, 5, 60, 80));
        assert_eq!(check_rails(1, [5, 5], 60, 80, 'x', set(&r)), Ok('x'));
        // Una sola línea.
        assert_eq!(check_rails(1, [5, 5], 60, 80, 'x', set(&rails(4, 5, 60, 80))), Err(GeomError::MissingRails));
        // Línea con un hueco.
        let mut broken = rails(4, 5, 60, 80);
        broken.retain(|c| c[1] != 70);
        broken.extend(rails(6, 5, 60, 80));
        assert_eq!(check_rails(1, [5, 5], 60, 80, 'x', set(&broken)), Err(GeomError::MissingRails));
        // Línea que no llega arriba.
        let mut short = rails(4, 5, 60, 75);
        short.extend(rails(6, 5, 60, 80));
        assert_eq!(check_rails(1, [5, 5], 60, 80, 'x', set(&short)), Err(GeomError::MissingRails));
    }

    #[test]
    fn rails_axis_z_and_big_platforms() {
        // 3x3 en (0..3, 0..3): guías al norte (z=-1) y al sur (z=3), en cualquier x de la plataforma.
        let mut r = rails(1, -1, 0, 10);
        r.extend(rails(2, 3, 0, 10));
        assert_eq!(check_rails(3, [0, 0], 0, 10, 'x', set(&r)), Ok('z'));
        // Guías en las dos direcciones: manda la preferida.
        r.extend(rails(-1, 0, 0, 10));
        r.extend(rails(3, 0, 0, 10));
        assert_eq!(check_rails(3, [0, 0], 0, 10, 'z', set(&r)), Ok('z'));
        assert_eq!(check_rails(3, [0, 0], 0, 10, 'x', set(&r)), Ok('x'));
    }

    #[test]
    fn panel_distance_is_horizontal() {
        assert_eq!(panel_distance([3, 70, 5], 1, [5, 5]), 2);
        assert_eq!(panel_distance([5, 99, 5], 1, [5, 5]), 0);
        // Plataforma 2x2 en x 4..=5, z 4..=5: el panel está 2 en x y 4 en z.
        assert_eq!(panel_distance([2, 70, 9], 2, [4, 4]), 4);
        // Plataforma 3x3 en x 5..=7, z 3..=5.
        assert_eq!(panel_distance([7, 70, 5], 3, [5, 3]), 0);
        assert_eq!(panel_distance([8, 70, 5], 3, [5, 3]), 1);
        assert_eq!(panel_distance([10, 70, 5], 3, [5, 3]), 3);
    }
}
