//! Geometría de la pantalla del ataúd: rejilla con desplazamiento sin límite de huecos.
//! Todo son cuentas puras sobre el tamaño de la ventana, para poder probarlas.

/// Columnas de la rejilla (como un cofre).
pub const COLS: usize = 9;
/// Filas visibles a la vez.
pub const ROWS: usize = 6;
/// Huecos visibles: lo que el servidor envía en cada página.
pub const WINDOW: usize = COLS * ROWS;
/// Lado de un hueco, en píxeles de GUI.
pub const CELL: f32 = 18.0;
const PAD: f32 = 8.0;
const HEADER: f32 = 22.0;
const FOOTER: f32 = 28.0;
const BAR: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Panel entero `[x, y, w, h]`.
    pub panel: [f32; 4],
    /// Esquina superior izquierda de la rejilla.
    pub grid: [f32; 2],
    /// Pista de la barra de desplazamiento `[x, y, w, h]`.
    pub track: [f32; 4],
    /// Botón «Recoger todo».
    pub take_all: [f32; 4],
    /// Posición del título.
    pub title: [f32; 2],
}

pub fn layout(size: [f32; 2]) -> Layout {
    let grid_w = COLS as f32 * CELL;
    let grid_h = ROWS as f32 * CELL;
    let w = PAD + grid_w + 4.0 + BAR + PAD;
    let h = HEADER + grid_h + FOOTER + PAD;
    let x = ((size[0] - w) / 2.0).floor();
    let y = ((size[1] - h) / 2.0).floor();
    let gx = x + PAD;
    let gy = y + HEADER;
    Layout {
        panel: [x, y, w, h],
        grid: [gx, gy],
        track: [gx + grid_w + 4.0, gy, BAR, grid_h],
        take_all: [x + PAD, gy + grid_h + 6.0, 96.0, 18.0],
        title: [x + PAD, y + 8.0],
    }
}

pub fn contains(rect: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= rect[0] && p[0] < rect[0] + rect[2] && p[1] >= rect[1] && p[1] < rect[1] + rect[3]
}

/// Esquina superior izquierda del hueco `i` (0..WINDOW) de la ventana visible.
pub fn cell_origin(l: &Layout, i: usize) -> [f32; 2] {
    [l.grid[0] + (i % COLS) as f32 * CELL, l.grid[1] + (i / COLS) as f32 * CELL]
}

/// Hueco de la ventana bajo el ratón, si lo hay.
pub fn cell_at(l: &Layout, mouse: [f32; 2]) -> Option<usize> {
    let grid = [l.grid[0], l.grid[1], COLS as f32 * CELL, ROWS as f32 * CELL];
    if !contains(grid, mouse) {
        return None;
    }
    let col = ((mouse[0] - l.grid[0]) / CELL) as usize;
    let row = ((mouse[1] - l.grid[1]) / CELL) as usize;
    Some(row * COLS + col)
}

/// Filas que ocupan `total` objetos.
pub fn total_rows(total: usize) -> usize {
    total.div_ceil(COLS)
}

/// Fila más baja a la que se puede desplazar la rejilla.
pub fn max_scroll(total: usize) -> usize {
    total_rows(total).saturating_sub(ROWS)
}

/// La fila de desplazamiento ya ajustada a lo que hay.
pub fn clamp_scroll(row: usize, total: usize) -> usize {
    row.min(max_scroll(total))
}

/// Mueve el desplazamiento con la rueda (positivo = hacia arriba, como en GLFW).
pub fn scroll_wheel(row: usize, wheel: f64, total: usize) -> usize {
    let step = wheel.abs().ceil().max(1.0) as usize;
    let moved = if wheel > 0.0 { row.saturating_sub(step) } else if wheel < 0.0 { row + step } else { row };
    clamp_scroll(moved, total)
}

/// Índice del primer objeto que muestra la ventana.
pub fn first_index(scroll_row: usize) -> usize {
    scroll_row * COLS
}

/// Fila de desplazamiento correspondiente a una posición vertical sobre la pista.
pub fn scroll_from_track(l: &Layout, y: f32, total: usize) -> usize {
    let max = max_scroll(total);
    if max == 0 {
        return 0;
    }
    let (ty, th) = (l.track[1], l.track[3]);
    let t = ((y - ty) / th).clamp(0.0, 1.0);
    ((t * max as f32).round() as usize).min(max)
}

/// Asa de la barra `[x, y, w, h]`: más pequeña cuanto más contenido hay.
pub fn thumb(l: &Layout, scroll_row: usize, total: usize) -> [f32; 4] {
    let [tx, ty, tw, th] = l.track;
    let rows = total_rows(total).max(ROWS);
    let h = (th * ROWS as f32 / rows as f32).clamp(10.0, th);
    let max = max_scroll(total);
    let y = if max == 0 { ty } else { ty + (th - h) * (scroll_row.min(max) as f32 / max as f32) };
    [tx, y, tw, h]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_is_centred_and_holds_the_grid() {
        let l = layout([320.0, 240.0]);
        let [x, y, w, h] = l.panel;
        assert!((x + w / 2.0 - 160.0).abs() <= 1.0 && (y + h / 2.0 - 120.0).abs() <= 1.0);
        let grid = [l.grid[0], l.grid[1], COLS as f32 * CELL, ROWS as f32 * CELL];
        assert!(grid[0] >= x && grid[0] + grid[2] <= x + w && grid[1] >= y && grid[1] + grid[3] <= y + h);
        assert!(l.take_all[1] + l.take_all[3] <= y + h);
    }

    #[test]
    fn every_visible_cell_maps_back_to_itself() {
        let l = layout([400.0, 300.0]);
        for i in 0..WINDOW {
            let o = cell_origin(&l, i);
            assert_eq!(cell_at(&l, [o[0] + 1.0, o[1] + 1.0]), Some(i));
            assert_eq!(cell_at(&l, [o[0] + CELL - 0.5, o[1] + CELL - 0.5]), Some(i));
        }
        assert_eq!(cell_at(&l, [l.grid[0] - 1.0, l.grid[1]]), None);
        assert_eq!(cell_at(&l, [l.grid[0], l.grid[1] + ROWS as f32 * CELL]), None);
    }

    #[test]
    fn scroll_range_has_no_limit_but_never_past_the_end() {
        assert_eq!(max_scroll(0), 0);
        assert_eq!(max_scroll(WINDOW), 0);
        assert_eq!(max_scroll(WINDOW + 1), 1);
        assert_eq!(max_scroll(5000), 5000usize.div_ceil(COLS) - ROWS);
        assert_eq!(clamp_scroll(10_000, 100), max_scroll(100));
    }

    #[test]
    fn wheel_moves_one_row_and_clamps() {
        let total = 200;
        assert_eq!(scroll_wheel(0, -1.0, total), 1);
        assert_eq!(scroll_wheel(1, 1.0, total), 0);
        assert_eq!(scroll_wheel(0, 1.0, total), 0);
        assert_eq!(scroll_wheel(max_scroll(total), -1.0, total), max_scroll(total));
        assert_eq!(scroll_wheel(3, 0.0, total), 3);
        assert_eq!(scroll_wheel(0, -1.0, 10), 0, "sin contenido de más no se desplaza");
    }

    #[test]
    fn dragging_the_track_reaches_both_ends() {
        let l = layout([400.0, 300.0]);
        let total = 500;
        assert_eq!(scroll_from_track(&l, l.track[1] - 50.0, total), 0);
        assert_eq!(scroll_from_track(&l, l.track[1] + l.track[3] + 50.0, total), max_scroll(total));
        assert_eq!(scroll_from_track(&l, l.track[1] + 10.0, 10), 0);
    }

    #[test]
    fn thumb_stays_inside_the_track() {
        let l = layout([400.0, 300.0]);
        for total in [0, 54, 55, 500, 100_000] {
            for row in [0, max_scroll(total) / 2, max_scroll(total)] {
                let t = thumb(&l, row, total);
                assert!(t[1] >= l.track[1] - 0.01 && t[1] + t[3] <= l.track[1] + l.track[3] + 0.01, "{total} {row} {t:?}");
            }
        }
    }

    #[test]
    fn first_index_follows_the_row() {
        assert_eq!(first_index(0), 0);
        assert_eq!(first_index(3), 27);
    }
}
