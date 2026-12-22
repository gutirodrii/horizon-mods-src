//! Lógica pura de la basura (sin tocar el juego): reglas de qué pasa con la casilla y geometría
//! de la pestaña dibujada junto al panel. Es lo que cubren los tests.

/// Lado de una casilla con marco, en píxeles de GUI.
pub const SLOT: f32 = 18.0;
/// Lado de la pestaña que contiene la casilla.
pub const TAB: f32 = 26.0;

/// SUPR sobre una casilla del menú (el número de casilla va en la petición).
pub const ACTION_TRASH_SLOT: i32 = 0;
/// Sacar lo de la basura a un hueco libre del inventario.
pub const ACTION_RECOVER: i32 = 1;
/// "Mándame lo que hay en la basura" (al entrar en un mundo).
pub const ACTION_SYNC: i32 = 2;

/// Dónde cae la casilla respecto al panel del contenedor `[x, y, w, h]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Pestaña completa (marco del panel).
    pub tab: [f32; 4],
    /// Casilla con marco (18x18).
    pub slot: [f32; 4],
    /// Zona del objeto (16x16): lo que se resalta y lo que recibe el clic.
    pub item: [f32; 4],
}

/// Pestaña pegada a la esquina inferior derecha del panel, asomando por debajo, como en el diseño.
pub fn layout(panel: [f32; 4]) -> Layout {
    let [x, y, w, h] = panel;
    let tab = [x + w - TAB - 4.0, y + h - 3.0, TAB, TAB];
    let slot = [tab[0] + 4.0, tab[1] + 4.0, SLOT, SLOT];
    let item = [slot[0] + 1.0, slot[1] + 1.0, 16.0, 16.0];
    Layout { tab, slot, item }
}

/// Si el punto cae dentro del rectángulo `[x, y, w, h]`.
pub fn contains(rect: [f32; 4], point: [f32; 2]) -> bool {
    point[0] >= rect[0]
        && point[0] < rect[0] + rect[2]
        && point[1] >= rect[1]
        && point[1] < rect[1] + rect[3]
}

/// Qué hacer ante un clic en la casilla, según el cursor y lo que ya hay en la basura.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickPlan {
    /// Cursor y basura vacíos: nada.
    Nothing,
    /// Cursor con objeto: pasa a la basura; lo que hubiera se pierde.
    CursorToTrash,
    /// Cursor vacío y basura con objeto: pasa al cursor.
    TrashToCursor,
}

pub fn plan_click(cursor_has_item: bool, trash_has_item: bool) -> ClickPlan {
    match (cursor_has_item, trash_has_item) {
        (true, _) => ClickPlan::CursorToTrash,
        (false, true) => ClickPlan::TrashToCursor,
        (false, false) => ClickPlan::Nothing,
    }
}

/// Casillas del menú que son del inventario del jugador (principal y hotbar), en orden de menú:
/// en la pantalla del inventario (sin menú de servidor) van de la 9 a la 44, y en un contenedor
/// son las 36 últimas.
pub fn player_slots(menu: Option<&str>, slot_count: usize) -> std::ops::Range<usize> {
    if menu.is_none() {
        if slot_count >= 45 { 9..45 } else { 0..0 }
    } else {
        slot_count.saturating_sub(36)..slot_count
    }
}

/// Ticks de espera antes de mandar la orden de basura tras dejar el objeto en su casilla, para
/// que el clic llegue al servidor primero.
pub const SETTLE_TICKS: u8 = 2;
/// Ticks máximos esperando a que aparezca en su casilla lo que el servidor dejó.
pub const PICKUP_TICKS: u8 = 40;
/// Ticks que una casilla se tapa como mucho mientras el servidor la vacía.
pub const HIDE_TICKS: u8 = 40;

/// Paso pendiente de un movimiento hecho con clics de inventario normales. Mientras dura, la
/// casilla `slot` se dibuja tapada: el jugador solo ve el resultado final.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// El objeto del cursor ya está en `slot`: esperar y mandarlo a la basura.
    Trash { slot: usize, wait: u8 },
    /// Esperar a que `slot` tenga el objeto recuperado y cogerlo al cursor.
    Pickup { slot: usize, wait: u8 },
}

/// Lo que el cliente hace en un tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Nothing,
    /// Clic izquierdo de vanilla en la casilla (coger).
    Click(usize),
    /// Pedir al servidor que mande la casilla a la basura.
    SendTrash(usize),
}

impl Step {
    pub fn slot(self) -> usize {
        match self {
            Step::Trash { slot, .. } | Step::Pickup { slot, .. } => slot,
        }
    }

    /// Avanza un tick; `slot_has_item` dice si la casilla del paso tiene objeto ahora.
    /// Devuelve qué hacer y el paso siguiente (`None` = terminado).
    pub fn tick(self, slot_has_item: bool) -> (Do, Option<Step>) {
        match self {
            Step::Trash { slot, wait } => match (slot_has_item, wait) {
                (false, _) => (Do::Nothing, None),
                (true, 0) => (Do::SendTrash(slot), None),
                (true, n) => (Do::Nothing, Some(Step::Trash { slot, wait: n - 1 })),
            },
            Step::Pickup { slot, wait } => match (slot_has_item, wait) {
                (true, _) => (Do::Click(slot), None),
                (false, 0) => (Do::Nothing, None),
                (false, n) => (Do::Nothing, Some(Step::Pickup { slot, wait: n - 1 })),
            },
        }
    }
}

/// Tecla SUPR de Minecraft (`key.keyboard.delete`); el nombre de la tecla del teclado numérico
/// (`key.keyboard.keypad.decimal`) no cuenta: solo la tecla Suprimir.
pub fn is_delete_key(key: &str) -> bool {
    key == "key.keyboard.delete"
}

/// Menús donde la casilla funciona: el inventario del jugador (sin menú de servidor) y los
/// contenedores de bloque que el servidor sabe tratar (cofres, barriles, cajas de shulker,
/// tolvas, dispensadores y hornos). Una estación con campo de texto (yunque) o un menú de un mod
/// quedan fuera para no robarles la tecla Suprimir.
pub fn supports_menu(menu: Option<&str>) -> bool {
    let Some(menu) = menu else { return true };
    matches!(
        menu,
        "minecraft:generic_9x1"
            | "minecraft:generic_9x2"
            | "minecraft:generic_9x3"
            | "minecraft:generic_9x4"
            | "minecraft:generic_9x5"
            | "minecraft:generic_9x6"
            | "minecraft:generic_3x3"
            | "minecraft:hopper"
            | "minecraft:shulker_box"
            | "minecraft:furnace"
            | "minecraft:blast_furnace"
            | "minecraft:smoker"
            | "minecraft:brewing_stand"
    )
}

/// Tecla T de Minecraft (`key.keyboard.t`): muestra u oculta la papelera.
pub fn is_toggle_key(key: &str) -> bool {
    key == "key.keyboard.t"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_key_is_t_only() {
        assert!(is_toggle_key("key.keyboard.t"));
        assert!(!is_toggle_key("key.keyboard.e"));
        assert!(!is_toggle_key("key.keyboard.delete"));
    }

    #[test]
    fn supported_menus() {
        assert!(supports_menu(None));
        assert!(supports_menu(Some("minecraft:generic_9x3")));
        assert!(supports_menu(Some("minecraft:furnace")));
        assert!(!supports_menu(Some("minecraft:anvil")));
        assert!(!supports_menu(Some("minecraft:merchant")));
        assert!(!supports_menu(Some("mymod:machine")));
    }

    #[test]
    fn layout_hangs_below_the_bottom_right_corner() {
        let panel = [100.0, 50.0, 176.0, 166.0];
        let l = layout(panel);
        // El borde derecho de la pestaña queda dentro del ancho del panel...
        assert!(l.tab[0] + l.tab[2] <= panel[0] + panel[2]);
        // ...y asoma por debajo del borde inferior.
        assert!(l.tab[1] < panel[1] + panel[3]);
        assert!(l.tab[1] + l.tab[3] > panel[1] + panel[3]);
        // La casilla y la zona del objeto están dentro de la pestaña, centradas.
        assert!(contains(l.tab, [l.slot[0], l.slot[1]]));
        assert!(contains(l.tab, [l.slot[0] + SLOT - 0.5, l.slot[1] + SLOT - 0.5]));
        assert_eq!(l.item, [l.slot[0] + 1.0, l.slot[1] + 1.0, 16.0, 16.0]);
    }

    #[test]
    fn trash_does_not_overlap_the_player_slots() {
        // Las casillas del inventario terminan en y = panel.y + h - 7 (hotbar) y
        // x = panel.x + w - 7: la casilla de basura queda por debajo de la hotbar.
        let panel = [0.0, 0.0, 176.0, 166.0];
        let l = layout(panel);
        assert!(l.slot[1] >= panel[1] + panel[3] - 7.0);
    }

    #[test]
    fn contains_is_half_open() {
        let r = [10.0, 10.0, 16.0, 16.0];
        assert!(contains(r, [10.0, 10.0]));
        assert!(contains(r, [25.9, 25.9]));
        assert!(!contains(r, [26.0, 20.0]));
        assert!(!contains(r, [9.9, 20.0]));
    }

    #[test]
    fn click_plans_follow_the_spec() {
        // Y en el cursor, X en la basura: Y entra y X se pierde.
        assert_eq!(plan_click(true, true), ClickPlan::CursorToTrash);
        assert_eq!(plan_click(true, false), ClickPlan::CursorToTrash);
        // Cursor vacío: se recupera lo que hubiera.
        assert_eq!(plan_click(false, true), ClickPlan::TrashToCursor);
        assert_eq!(plan_click(false, false), ClickPlan::Nothing);
    }

    #[test]
    fn only_the_delete_key_trashes() {
        assert!(is_delete_key("key.keyboard.delete"));
        assert!(!is_delete_key("key.keyboard.backspace"));
        assert!(!is_delete_key("key.keyboard.keypad.decimal"));
        assert!(!is_delete_key("key.keyboard.e"));
    }

    #[test]
    fn player_slots_per_menu() {
        assert_eq!(player_slots(None, 46), 9..45);
        assert_eq!(player_slots(Some("minecraft:generic_9x3"), 63), 27..63);
        assert_eq!(player_slots(Some("minecraft:furnace"), 39), 3..39);
        assert_eq!(player_slots(None, 10), 0..0);
    }

    #[test]
    fn trashing_waits_for_the_click_to_reach_the_server() {
        let mut step = Step::Trash { slot: 20, wait: SETTLE_TICKS };
        for _ in 0..SETTLE_TICKS {
            let (todo, next) = step.tick(true);
            assert_eq!(todo, Do::Nothing, "el clic tiene que llegar antes que la orden");
            step = next.unwrap();
        }
        assert_eq!(step.tick(true), (Do::SendTrash(20), None));
        assert_eq!(step.slot(), 20);
    }

    #[test]
    fn trashing_is_dropped_if_the_slot_is_empty() {
        assert_eq!(Step::Trash { slot: 3, wait: 1 }.tick(false), (Do::Nothing, None));
    }

    #[test]
    fn pickup_waits_for_the_item_then_clicks_once() {
        let step = Step::Pickup { slot: 14, wait: PICKUP_TICKS };
        let (todo, next) = step.tick(false);
        assert_eq!(todo, Do::Nothing);
        assert_eq!(next, Some(Step::Pickup { slot: 14, wait: PICKUP_TICKS - 1 }));
        assert_eq!(next.unwrap().tick(true), (Do::Click(14), None));
        assert_eq!(Step::Pickup { slot: 14, wait: 0 }.tick(false), (Do::Nothing, None), "se rinde");
    }
}
