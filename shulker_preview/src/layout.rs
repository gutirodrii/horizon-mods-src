//! Geometría del panel, en píxeles de GUI. Todo son constantes y funciones puras.

pub const COLS: usize = 9;
pub const ROWS: usize = 3;
/// Las 27 posiciones de una Shulker Box.
pub const SLOTS: usize = COLS * ROWS;

/// Lado de una celda (como un hueco del inventario).
pub const CELL: f32 = 18.0;
/// Lado del icono dentro de la celda.
pub const ICON: f32 = 16.0;
/// Margen izquierdo, derecho e inferior del panel.
pub const PAD: f32 = 3.0;
/// Alto de la cabecera: texto de 8 px más la raya de color.
pub const HEADER_H: f32 = 12.0;
/// Alto de la línea con el mensaje de «vacía».
pub const EMPTY_H: f32 = 14.0;
/// Ancho del panel: la cuadrícula de 9 celdas más los márgenes.
pub const WIDTH: f32 = COLS as f32 * CELL + 2.0 * PAD;

/// Tamaño del panel. Una Shulker vacía ocupa solo cabecera y mensaje.
pub fn size(empty: bool) -> [f32; 2] {
    let body = if empty { EMPTY_H } else { ROWS as f32 * CELL };
    [WIDTH, HEADER_H + body + PAD]
}

/// Esquina superior izquierda de la celda `slot` (0..27, de izquierda a derecha y de arriba abajo).
pub fn cell_origin(origin: [f32; 2], slot: usize) -> [f32; 2] {
    let (col, row) = (slot % COLS, slot / COLS);
    [
        origin[0] + PAD + col as f32 * CELL,
        origin[1] + HEADER_H + row as f32 * CELL,
    ]
}

/// Esquina superior izquierda del icono dentro de la celda que empieza en `cell`.
pub fn icon_origin(cell: [f32; 2]) -> [f32; 2] {
    let inset = (CELL - ICON) / 2.0;
    [cell[0] + inset, cell[1] + inset]
}

/// Dónde empieza el texto de la cantidad (su esquina superior izquierda) para que quede pegado
/// abajo a la derecha del icono, como en el inventario.
pub fn count_origin(icon: [f32; 2], text_width: f32) -> [f32; 2] {
    [icon[0] + 17.0 - text_width, icon[1] + 9.0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_cuadricula_es_de_9_por_3() {
        assert_eq!(COLS, 9);
        assert_eq!(ROWS, 3);
        assert_eq!(SLOTS, 27);
        assert_eq!(WIDTH, 168.0);
    }

    #[test]
    fn el_panel_vacio_es_mas_bajo_que_el_lleno() {
        let full = size(false);
        let empty = size(true);
        assert_eq!(full[0], empty[0]);
        assert!(empty[1] < full[1]);
        assert_eq!(full[1], 12.0 + 54.0 + 3.0);
    }

    #[test]
    fn las_celdas_siguen_el_orden_del_inventario() {
        let o = [10.0, 20.0];
        assert_eq!(cell_origin(o, 0), [13.0, 32.0]);
        assert_eq!(cell_origin(o, 1), [31.0, 32.0]);
        // Primera celda de la segunda fila y última de la cuadrícula.
        assert_eq!(cell_origin(o, 9), [13.0, 50.0]);
        assert_eq!(cell_origin(o, 26), [13.0 + 8.0 * 18.0, 32.0 + 2.0 * 18.0]);
    }

    #[test]
    fn todas_las_celdas_caben_dentro_del_panel() {
        let o = [0.0, 0.0];
        let [w, h] = size(false);
        for slot in 0..SLOTS {
            let c = cell_origin(o, slot);
            assert!(c[0] >= PAD && c[0] + CELL <= w - PAD + f32::EPSILON, "slot {slot} en x");
            assert!(c[1] >= HEADER_H && c[1] + CELL <= h - PAD + f32::EPSILON, "slot {slot} en y");
        }
    }

    #[test]
    fn el_icono_queda_centrado_en_la_celda() {
        assert_eq!(icon_origin([0.0, 0.0]), [1.0, 1.0]);
    }

    #[test]
    fn la_cantidad_se_alinea_a_la_derecha() {
        let icon = [0.0, 0.0];
        let narrow = count_origin(icon, 6.0);
        let wide = count_origin(icon, 12.0);
        // El borde derecho del texto es el mismo sea cual sea su ancho.
        assert_eq!(narrow[0] + 6.0, wide[0] + 12.0);
        assert_eq!(narrow[1], wide[1]);
    }
}
