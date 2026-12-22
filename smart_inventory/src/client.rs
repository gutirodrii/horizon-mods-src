//! Lado cliente: dibuja los botones, recoge los clics y atajos y se los pide al servidor.
//!
//! El cliente no mueve ningún objeto: pide una operación con un payload y el servidor, que es
//! quien manda, la planifica y la aplica en una transacción. Aquí solo se usa el modelo para saber
//! qué botones están disponibles (`avail`) y se dibujan los candados y favoritos.
use crate::adapter::{self, Flags, Prefs, SlotDesc};
use crate::model::{Criterion, PlanError, Region};
use crate::ui::{self, Button};
use crate::wire::{self, Action, ViewData};
use mod_api::{
    ClientHost, ContainerMouseInput, ContainerMouseInputPreEvent, DrawContext, Flow, Identifier, ItemKey, MenuSlotKind,
    ScreenClosingEvent, ScreenKeyPressedPreEvent, ScreenRenderForegroundEvent, ScreenRenderPostEvent, ScreenView, Text,
};
use std::sync::Mutex;

pub const MOD_ID: &str = "smart_inventory";
/// Ajustes del cliente (Opciones > Mods).
pub const SETTING_HOTBAR: &str = "hotbar_fixed";
pub const SETTING_FAVORITES: &str = "favorites_fixed";
pub const SETTING_CRITERION: &str = "sort_criterion";

/// Tecla Z de Minecraft, con Ctrl, deshace la última operación.
const KEY_UNDO: &str = "key.keyboard.z";
const MOD_CTRL: u32 = 2;
const MOD_ALT: u32 = 4;

/// Ticks que dura el mensaje corto junto a los botones.
const MESSAGE_TICKS: u8 = 50;
/// Cada cuántos ticks se recalcula qué botones están disponibles.
const AVAIL_EVERY: u8 = 5;
/// Ticks sin respuesta tras los que se deja de esperar.
const SILENCE_TICKS: u16 = 100;

#[derive(Clone, Copy, Default)]
struct Avail {
    sort_player: bool,
    sort_container: bool,
    quick_stack: bool,
    restock: bool,
    deposit_all: bool,
}

struct Icons {
    sort: ItemKey,
    quick_stack: ItemKey,
    restock: ItemKey,
    deposit_all: ItemKey,
    sort_container: ItemKey,
    undo: ItemKey,
}

#[derive(Default)]
struct State {
    view: ViewData,
    inbox: Vec<ViewData>,
    /// Peticiones enviadas sin respuesta.
    waiting: u32,
    silence: u16,
    asked: bool,
    crit: Option<Criterion>,
    message: Option<(String, u8)>,
    avail: Avail,
    avail_ticks: u8,
    /// Índice del inventario del jugador de cada casilla del menú, para dibujar bloqueos.
    player_index: Vec<Option<usize>>,
    /// Casillas del menú con un objeto favorito.
    favorite_slots: Vec<usize>,
    /// El próximo soltar del botón del ratón pertenece a algo que ya atendimos.
    swallow_release: bool,
    icon_keys: Option<[ItemKey; 6]>,
    /// Lo último que dibujó la pantalla.
    active: bool,
    panel: [f32; 4],
    has_container: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(State::default))
}

fn flags(host: &dyn ClientHost) -> Flags {
    Flags {
        hotbar_fixed: host.setting_bool(SETTING_HOTBAR).unwrap_or(true),
        favorites_fixed: host.setting_bool(SETTING_FAVORITES).unwrap_or(true),
    }
}

fn criterion(host: &dyn ClientHost, s: &mut State) -> Criterion {
    *s.crit.get_or_insert_with(|| Criterion::from_index(host.setting_choice(SETTING_CRITERION).map_or(0, |i| i as i32)))
}

fn criterion_name(crit: Criterion) -> &'static str {
    match crit {
        Criterion::Category => "categoría",
        Criterion::Name => "nombre",
        Criterion::Type => "tipo de objeto",
        Criterion::Count => "cantidad",
        Criterion::Durability => "tipo y durabilidad",
    }
}

fn send(host: &dyn ClientHost, s: &mut State, kind: i32, arg: i32) {
    let action = Action {
        kind: mod_api::VarInt(kind),
        arg: mod_api::VarInt(arg),
        flags: mod_api::VarInt(flags(host).bits()),
    };
    if let Ok(bytes) = mod_api::encode_payload(&action, 16)
        && host
            .queue_payload_to_server(&mod_api::PayloadId(crate::CHANNEL.into()), mod_api::PayloadBytes(bytes))
            .is_ok()
    {
        s.waiting += 1;
    }
}

/// Respuesta del servidor.
pub fn receive(view: &crate::wire::View) {
    if let Some(data) = ViewData::decode(&view.data) {
        state(|s| s.inbox.push(data));
    }
}

fn result_message(data: &ViewData) -> Option<String> {
    Some(match data.result {
        wire::R_DONE => format!("Hecho ({})", data.changed),
        wire::R_NOTHING => "Nada que hacer".to_owned(),
        wire::R_NO_ROOM => "No hay sitio".to_owned(),
        wire::R_REFUSED => "No disponible".to_owned(),
        wire::R_UNDONE => "Deshecho".to_owned(),
        wire::R_NO_UNDO => "Ya no se puede deshacer".to_owned(),
        _ => return None,
    })
}

// --- Pantallas donde actuamos --------------------------------------------------------------------

/// El inventario o un contenedor de almacén. Los demás menús (hornos, yunques...) no se tocan.
fn screen_ok(host: &dyn ClientHost, screen: &ScreenView<'_>) -> bool {
    screen.id == "inventory"
        && (screen.menu.is_none() || adapter::container_menu_ok(screen.menu))
        && host.screen_menu().is_some()
}

/// Deja anotado dónde está el panel para la entrada del ratón.
fn note_screen(host: &dyn ClientHost, screen: &ScreenView<'_>) -> bool {
    let ok = screen_ok(host, screen);
    state(|s| {
        s.active = ok;
        s.panel = screen.rect;
        s.has_container = ok && screen.menu.is_some();
        ok
    })
}

// --- Qué botones están disponibles ---------------------------------------------------------------

fn recompute(host: &dyn ClientHost, s: &mut State) {
    let Some(menu) = host.screen_menu() else { return };
    let Some(kinds) = menu.slot_kinds(host) else { return };
    let container_ok = s.has_container;
    let descs: Vec<SlotDesc> = kinds
        .iter()
        .enumerate()
        .map(|(slot, kind)| {
            let (region, player_index) = match kind {
                MenuSlotKind::Player(n) if (*n as usize) < 36 => (Region::Player, Some(*n as usize)),
                MenuSlotKind::Storage if container_ok => (Region::Container, None),
                _ => (Region::Fixed, None),
            };
            SlotDesc {
                region,
                player_index,
                stack: menu.slot(host, slot).flatten(),
                gives: true,
            }
        })
        .collect();
    s.player_index = descs.iter().map(|d| d.player_index).collect();
    let prefs = Prefs { locks: s.view.locks, favorites: s.view.favorites.clone() };
    let crit = criterion(host, s);
    let built = adapter::build(host, menu, descs, &prefs, flags(host));
    s.favorite_slots = built
        .inv
        .slots
        .iter()
        .enumerate()
        .filter(|(_, slot)| slot.region != Region::Fixed)
        .filter_map(|(i, slot)| slot.cell.map(|(kind, _)| (i, kind)))
        .filter(|(_, kind)| prefs.favorites.iter().any(|f| *f == built.inv.kinds[*kind].id))
        .map(|(i, _)| i)
        .collect();
    let ok = |plan: Result<_, PlanError>| plan.is_ok();
    s.avail = Avail {
        sort_player: ok(built.inv.sort(Region::Player, crit)),
        sort_container: container_ok && ok(built.inv.sort(Region::Container, crit)),
        quick_stack: container_ok && ok(built.inv.quick_stack()),
        restock: container_ok && ok(built.inv.restock()),
        deposit_all: container_ok && ok(built.inv.deposit_all()),
    };
}

fn enabled(s: &State, button: Button) -> bool {
    match button {
        Button::SortPlayer => s.avail.sort_player,
        Button::SortContainer => s.avail.sort_container,
        Button::QuickStack => s.avail.quick_stack,
        Button::Restock => s.avail.restock,
        Button::DepositAll => s.avail.deposit_all,
        Button::Undo => s.view.undo,
    }
}

// --- Tick ---------------------------------------------------------------------------------------

pub fn tick(host: &mut dyn ClientHost) {
    if host.local_player().is_none() {
        state(|s| {
            let crit = s.crit;
            *s = State { crit, ..State::default() };
        });
        return;
    }
    let host: &dyn ClientHost = &*host;
    state(|s| {
        if !s.asked {
            s.asked = true;
            send(host, s, wire::SYNC, 0);
        }
        let mut refresh = false;
        for data in std::mem::take(&mut s.inbox) {
            s.waiting = s.waiting.saturating_sub(1);
            s.silence = 0;
            if let Some(text) = result_message(&data) {
                s.message = Some((text, MESSAGE_TICKS));
            }
            s.view = data;
            refresh = true;
        }
        if s.waiting > 0 {
            s.silence += 1;
            if s.silence >= SILENCE_TICKS {
                s.waiting = 0;
                s.silence = 0;
                send(host, s, wire::SYNC, 0);
            }
        }
        if let Some((_, ttl)) = &mut s.message {
            *ttl = ttl.saturating_sub(1);
            if *ttl == 0 {
                s.message = None;
            }
        }
        if !s.active {
            s.player_index.clear();
            s.favorite_slots.clear();
            return;
        }
        s.avail_ticks += 1;
        if refresh || s.avail_ticks >= AVAIL_EVERY {
            s.avail_ticks = 0;
            recompute(host, s);
        }
    });
}

/// El jugador cierra la pantalla: lo último que hizo queda confirmado.
pub fn closing(host: &dyn ClientHost, _: &mut ScreenClosingEvent<'_>) {
    state(|s| {
        if s.view.undo {
            s.view.undo = false;
            send(host, s, wire::CONFIRM, 0);
        }
        s.active = false;
    });
}

// --- Entrada ------------------------------------------------------------------------------------

fn press_button(host: &dyn ClientHost, s: &mut State, button: Button, mouse_button: i32) {
    let crit = criterion(host, s);
    // Clic derecho en ordenar: cambia el criterio.
    if mouse_button == 1 && matches!(button, Button::SortPlayer | Button::SortContainer) {
        let next = crit.next();
        s.crit = Some(next);
        host.set_setting(MOD_ID, SETTING_CRITERION, &next.index().to_string());
        s.message = Some((format!("Orden: {}", criterion_name(next)), MESSAGE_TICKS));
        s.avail_ticks = AVAIL_EVERY;
        return;
    }
    if mouse_button != 0 {
        return;
    }
    if !enabled(s, button) {
        s.message = Some(("No disponible".to_owned(), MESSAGE_TICKS));
        return;
    }
    let (kind, arg) = match button {
        Button::SortPlayer => (wire::SORT_PLAYER, crit.index()),
        Button::SortContainer => (wire::SORT_CONTAINER, crit.index()),
        Button::QuickStack => (wire::QUICK_STACK, 0),
        Button::Restock => (wire::RESTOCK, 0),
        Button::DepositAll => (wire::DEPOSIT_ALL, 0),
        Button::Undo => (wire::UNDO, 0),
    };
    send(host, s, kind, arg);
}

/// Clic en un botón o en una casilla con Alt (bloquear) o Ctrl+Alt (favorito).
pub fn container_mouse(host: &mut dyn ClientHost, event: &mut ContainerMouseInputPreEvent) -> Flow {
    let ContainerMouseInput::Button { button, pressed } = event.input else { return Flow::Continue };
    let host: &dyn ClientHost = &*host;
    state(|s| {
        if !s.active {
            return Flow::Continue;
        }
        if !pressed {
            // El soltar de lo que atendimos al pulsar no llega al juego.
            return if std::mem::take(&mut s.swallow_release) { Flow::Cancel } else { Flow::Continue };
        }
        let cursor = host.cursor();
        if let Some(clicked) = ui::hit(s.panel, s.has_container, s.view.undo, cursor) {
            s.swallow_release = true;
            press_button(host, s, clicked, button);
            return Flow::Cancel;
        }
        if button == 0 && event.modifiers & MOD_ALT != 0 {
            let Some(slot) = event.menu.hovered_slot(host) else { return Flow::Continue };
            let favorite = event.modifiers & MOD_CTRL != 0;
            if favorite {
                send(host, s, wire::TOGGLE_FAVORITE, slot as i32);
            } else if let Some(Some(index)) = s.player_index.get(slot) {
                send(host, s, wire::TOGGLE_LOCK, *index as i32);
            } else {
                return Flow::Continue;
            }
            s.swallow_release = true;
            return Flow::Cancel;
        }
        // Cualquier otro clic en el inventario confirma lo último que hizo el mod.
        if s.view.undo {
            s.view.undo = false;
            send(host, s, wire::CONFIRM, 0);
        }
        Flow::Continue
    })
}

/// Ctrl+Z deshace la última operación mientras siga sin confirmar.
pub fn key_pressed(host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
    if !screen_ok(host, event.screen) || event.key != KEY_UNDO || event.modifiers & MOD_CTRL == 0 {
        return Flow::Continue;
    }
    state(|s| {
        if !event.repeat && s.view.undo {
            send(host, s, wire::UNDO, 0);
        }
        if s.view.undo { Flow::Cancel } else { Flow::Continue }
    })
}

// --- Dibujo -------------------------------------------------------------------------------------

const BLACK: u32 = 0xFF00_0000;
const FACE: u32 = 0xFFC6_C6C6;
const FACE_HOVER: u32 = 0xFFE0_E0F0;
const LIGHT: u32 = 0xFFFF_FFFF;
const SHADE: u32 = 0xFF55_5555;
const DIM: u32 = 0xB0C6_C6C6;
const LOCK_BODY: u32 = 0xFFE0_A800;
const LOCK_EDGE: u32 = 0xFF3A_2A00;
const STAR: u32 = 0xFFFF_E24A;
const TEXT: u32 = 0xFF40_4040;

fn icon_keys(host: &dyn ClientHost, s: &mut State) -> Option<Icons> {
    let ids = [
        "minecraft:comparator",
        "minecraft:hopper",
        "minecraft:dropper",
        "minecraft:chest",
        "minecraft:comparator",
        "minecraft:clock",
    ];
    let raw = match s.icon_keys {
        Some(raw) => raw,
        None => {
            let mut keys = Vec::with_capacity(ids.len());
            for id in ids {
                keys.push(host.item_key(&Identifier::parse(id).ok()?)?);
            }
            let raw: [ItemKey; 6] = keys.try_into().ok()?;
            s.icon_keys = Some(raw);
            raw
        }
    };
    let key = |i: usize| raw[i];
    Some(Icons {
        sort: key(0),
        quick_stack: key(1),
        restock: key(2),
        deposit_all: key(3),
        sort_container: key(4),
        undo: key(5),
    })
}

fn draw_button(draw: &mut dyn DrawContext, rect: [f32; 4], hovered: bool, on: bool, icon: ItemKey) {
    let [x, y, w, h] = rect;
    draw.fill(rect, BLACK);
    let inner = [x + 1.0, y + 1.0, w - 2.0, h - 2.0];
    draw.fill(inner, if hovered && on { FACE_HOVER } else { FACE });
    draw.fill([x + 1.0, y + 1.0, w - 2.0, 1.0], LIGHT);
    draw.fill([x + 1.0, y + 1.0, 1.0, h - 2.0], LIGHT);
    draw.fill([x + 1.0, y + h - 2.0, w - 2.0, 1.0], SHADE);
    draw.fill([x + w - 2.0, y + 1.0, 1.0, h - 2.0], SHADE);
    draw.item(icon, [x + 1.5, y + 1.5], 8.0);
    if !on {
        draw.fill(inner, DIM);
    }
}

fn tooltip(button: Button, crit: Criterion, on: bool) -> Vec<Text> {
    let mut lines = match button {
        Button::SortPlayer => vec![
            "Ordenar inventario".to_owned(),
            format!("Orden actual: {}", criterion_name(crit)),
            "Clic derecho: cambiar el orden".to_owned(),
            "No mueve la barra de acceso ni las casillas bloqueadas".to_owned(),
        ],
        Button::SortContainer => vec![
            "Ordenar contenedor".to_owned(),
            format!("Orden actual: {}", criterion_name(crit)),
            "Clic derecho: cambiar el orden".to_owned(),
        ],
        Button::QuickStack => vec![
            "Quick Stack".to_owned(),
            "Deposita lo que ya hay en el contenedor".to_owned(),
            "Rellena primero las pilas incompletas".to_owned(),
        ],
        Button::Restock => vec![
            "Restock".to_owned(),
            "Completa tus pilas con lo del contenedor".to_owned(),
        ],
        Button::DepositAll => vec![
            "Deposit All".to_owned(),
            "Guarda todo lo que quepa en el contenedor".to_owned(),
        ],
        Button::Undo => vec!["Deshacer (Ctrl+Z)".to_owned(), "Solo hasta que toques algo o cierres".to_owned()],
    };
    if !on {
        lines.push("No disponible ahora".to_owned());
    }
    lines.into_iter().map(Text::literal).collect()
}

/// Candados y favoritos sobre las casillas.
pub fn render_foreground(host: &dyn ClientHost, event: &mut ScreenRenderForegroundEvent<'_>) {
    if !note_screen(host, event.screen) {
        return;
    }
    let Some(menu) = host.screen_menu() else { return };
    let Some(boxes) = menu.slot_boxes(host) else { return };
    let (locks, player_index, favorites) =
        state(|s| (s.view.locks, s.player_index.clone(), s.favorite_slots.clone()));
    for (slot, area) in boxes.iter().enumerate() {
        let Some([x, y, w, _]) = *area else { continue };
        if let Some(Some(n)) = player_index.get(slot)
            && locks >> n & 1 == 1
        {
            // Candado pequeño en la esquina de abajo a la derecha.
            let (cx, cy) = (x + w - 6.0, y + 7.0);
            event.draw.fill([cx - 1.0, cy - 1.0, 7.0, 6.0], LOCK_EDGE);
            event.draw.fill([cx, cy, 5.0, 4.0], LOCK_BODY);
            event.draw.fill([cx + 1.0, cy - 3.0, 3.0, 1.0], LOCK_EDGE);
            event.draw.fill([cx + 1.0, cy - 2.0, 1.0, 1.0], LOCK_EDGE);
            event.draw.fill([cx + 3.0, cy - 2.0, 1.0, 1.0], LOCK_EDGE);
        }
        if favorites.contains(&slot) {
            // Estrellita amarilla arriba a la izquierda.
            event.draw.fill([x, y, 3.0, 1.0], STAR);
            event.draw.fill([x + 1.0, y - 1.0, 1.0, 3.0], STAR);
        }
    }
}

/// Botones, mensaje corto y tooltips: lo último que se dibuja.
pub fn render_post(host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
    if !note_screen(host, event.screen) {
        return;
    }
    let (panel, has_container, undo, crit, message, avail_state, icons) = state(|s| {
        let crit = criterion(host, s);
        let icons = icon_keys(host, s);
        (s.panel, s.has_container, s.view.undo, crit, s.message.clone(), (s.avail, s.view.undo), icons)
    });
    let Some(icons) = icons else { return };
    let mouse = event.screen.mouse;
    let on = |button: Button| match button {
        Button::SortPlayer => avail_state.0.sort_player,
        Button::SortContainer => avail_state.0.sort_container,
        Button::QuickStack => avail_state.0.quick_stack,
        Button::Restock => avail_state.0.restock,
        Button::DepositAll => avail_state.0.deposit_all,
        Button::Undo => avail_state.1,
    };
    let mut hovered = None;
    for (button, rect) in ui::layout(panel, has_container, undo) {
        let over = ui::contains(rect, mouse);
        if over {
            hovered = Some(button);
        }
        let icon = match button {
            Button::SortPlayer => icons.sort,
            Button::QuickStack => icons.quick_stack,
            Button::Restock => icons.restock,
            Button::DepositAll => icons.deposit_all,
            Button::SortContainer => icons.sort_container,
            Button::Undo => icons.undo,
        };
        draw_button(&mut *event.draw, rect, over, on(button), icon);
    }
    if let Some((text, _)) = message {
        // En la fila del jugador, a la izquierda de los botones.
        let (_, first) = ui::layout(panel, has_container, undo)[0];
        let width = event.draw.text_width(&text);
        event.draw.text(&text, [first[0] - width - 4.0, first[1] + 2.0], TEXT, false);
    }
    if let Some(button) = hovered {
        let _ = event.draw.gui_tooltip(&tooltip(button, crit, on(button)), mouse);
    }
}
