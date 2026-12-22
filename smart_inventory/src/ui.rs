//! Geometría de los botones sobre el panel del inventario (sin tocar el juego, para poder probarla).
//!
//! Los botones son pequeños y viven dentro del propio panel, en las filas de los rótulos, como en
//! un inventario nativo: arriba a la derecha el del contenedor y, en la fila de «Inventario», los
//! del jugador. Las casillas siempre empiezan en las mismas posiciones respecto al borde de abajo
//! del panel, sea cual sea el número de filas del contenedor.

/// Lado de un botón en píxeles de GUI.
pub const SIZE: f32 = 11.0;
const GAP: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    SortPlayer,
    QuickStack,
    Restock,
    DepositAll,
    SortContainer,
    Undo,
}

/// Si el punto cae dentro del rectángulo `[x, y, w, h]`.
pub fn contains(rect: [f32; 4], point: [f32; 2]) -> bool {
    point[0] >= rect[0] && point[0] < rect[0] + rect[2] && point[1] >= rect[1] && point[1] < rect[1] + rect[3]
}

/// Botones visibles y su rectángulo. `panel` es el panel del contenedor `[x, y, w, h]`.
/// Sin contenedor (la pantalla del inventario) solo hay ordenar; deshacer aparece cuando hay algo que deshacer.
pub fn layout(panel: [f32; 4], has_container: bool, undo_visible: bool) -> Vec<(Button, [f32; 4])> {
    let [x, y, w, h] = panel;
    let right = x + w - 7.0;
    // Fila de «Inventario» en un contenedor; en la pantalla del inventario, la franja sobre la primera fila.
    let row = if has_container { y + h - 96.0 } else { y + 72.0 };
    let mut buttons: Vec<Button> = if has_container {
        vec![Button::SortPlayer, Button::QuickStack, Button::Restock, Button::DepositAll]
    } else {
        vec![Button::SortPlayer]
    };
    if undo_visible {
        buttons.insert(0, Button::Undo);
    }
    let mut out = Vec::new();
    let count = buttons.len() as f32;
    for (i, button) in buttons.into_iter().enumerate() {
        let left = right - (count - i as f32) * SIZE - (count - i as f32 - 1.0) * GAP;
        out.push((button, [left, row, SIZE, SIZE]));
    }
    if has_container {
        out.push((Button::SortContainer, [right - SIZE, y + 4.0, SIZE, SIZE]));
    }
    out
}

/// El botón bajo el puntero, si lo hay.
pub fn hit(panel: [f32; 4], has_container: bool, undo_visible: bool, point: [f32; 2]) -> Option<Button> {
    layout(panel, has_container, undo_visible).into_iter().find(|(_, rect)| contains(*rect, point)).map(|(b, _)| b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHEST: [f32; 4] = [100.0, 40.0, 176.0, 168.0];
    const INVENTORY: [f32; 4] = [100.0, 40.0, 176.0, 166.0];

    fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
    }

    #[test]
    fn chest_has_all_buttons_inside_the_panel_without_overlap() {
        let buttons = layout(CHEST, true, true);
        assert_eq!(buttons.len(), 6);
        for (i, (_, a)) in buttons.iter().enumerate() {
            assert!(a[0] >= CHEST[0] && a[0] + a[2] <= CHEST[0] + CHEST[2], "{a:?} dentro del ancho");
            assert!(a[1] >= CHEST[1] && a[1] + a[3] <= CHEST[1] + CHEST[3], "{a:?} dentro del alto");
            for (_, b) in &buttons[i + 1..] {
                assert!(!overlap(*a, *b), "{a:?} choca con {b:?}");
            }
        }
    }

    #[test]
    fn buttons_never_cover_the_inventory_slots() {
        // Primera fila de casillas del jugador: 82 píxeles sobre el borde de abajo.
        let first_row_top = CHEST[1] + CHEST[3] - 82.0;
        for (button, rect) in layout(CHEST, true, true) {
            if button != Button::SortContainer {
                assert!(rect[1] + rect[3] <= first_row_top, "{button:?} tapa casillas");
            }
        }
        // Y el de contenedor queda sobre las casillas del contenedor (empiezan 18 píxeles bajo el borde).
        let (_, sort) = layout(CHEST, true, false).into_iter().find(|(b, _)| *b == Button::SortContainer).unwrap();
        assert!(sort[1] + sort[3] <= CHEST[1] + 18.0);
    }

    #[test]
    fn inventory_screen_only_sorts() {
        let buttons = layout(INVENTORY, false, false);
        assert_eq!(buttons.iter().map(|(b, _)| *b).collect::<Vec<_>>(), vec![Button::SortPlayer]);
        let with_undo = layout(INVENTORY, false, true);
        assert_eq!(with_undo.len(), 2);
        assert_eq!(with_undo[0].0, Button::Undo);
    }

    #[test]
    fn hit_finds_the_button_under_the_pointer() {
        for (button, rect) in layout(CHEST, true, true) {
            let centre = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];
            assert_eq!(hit(CHEST, true, true, centre), Some(button));
        }
        assert_eq!(hit(CHEST, true, true, [0.0, 0.0]), None);
    }

    #[test]
    fn undo_only_exists_when_it_is_visible() {
        assert_eq!(hit(CHEST, true, false, [0.0, 0.0]), None);
        assert!(layout(CHEST, true, false).iter().all(|(b, _)| *b != Button::Undo));
    }

    #[test]
    fn the_player_row_follows_the_bottom_edge_for_any_height() {
        for rows in 1..=6 {
            let panel = [0.0, 0.0, 176.0, 114.0 + rows as f32 * 18.0];
            let (_, rect) = layout(panel, true, false).into_iter().find(|(b, _)| *b == Button::SortPlayer).unwrap();
            assert_eq!(panel[3] - rect[1], 96.0);
        }
    }
}
