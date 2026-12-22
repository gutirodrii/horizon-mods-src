//! Lado cliente: dibuja la casilla de basura y la hace comportarse como una casilla más.
//!
//! El cliente predice: lo que se pone o se quita se ve al instante. El servidor solo hace el
//! movimiento real (con clics de inventario normales y una orden por payload) y responde una vez
//! por petición; mientras quedan respuestas pendientes, la predicción manda. Las casillas que
//! se usan de paso se dibujan tapadas, así no se ve ningún salto intermedio.
use crate::logic::{self, Do, Layout, Step};
use crate::server::{Action, View};
use crate::wire;
use mod_api::{
    ClientHost, ClientTickPreEvent, Compound, ContainerMouseInput, ContainerMouseInputPreEvent, DrawContext, Flow,
    ItemResource, ItemStack, MenuClick, MenuRef, MouseButton, ScreenKeyPressedPreEvent, ScreenRenderBackgroundEvent,
    ScreenRenderForegroundEvent, ScreenRenderPostEvent, ScreenView, Text, TooltipElement,
};
use std::collections::VecDeque;
use std::sync::Mutex;

/// Ticks sin respuesta del servidor tras los que se deja de esperar y se pide el estado real.
const SILENCE_TICKS: u8 = 60;

#[derive(Default)]
struct State {
    /// Lo que se dibuja en la basura: lo predicho o lo confirmado.
    trash: Option<ItemStack>,
    /// Respuestas recibidas, pendientes de procesar en el tick (hace falta el host).
    inbox: Vec<(Option<Compound>, i32)>,
    /// Peticiones enviadas sin respuesta, en orden.
    waiting: VecDeque<i32>,
    silence: u8,
    /// Si ya se pidió el contenido en este mundo.
    asked: bool,
    step: Option<Step>,
    /// Casillas tapadas hasta que el servidor las vacíe.
    hidden: Vec<(usize, u8)>,
    /// Objeto dibujado en el cursor mientras llega el de verdad al recuperar.
    ghost: Option<ItemStack>,
    /// Papelera oculta con T.
    off: bool,
    /// Lo último que dibujó la pantalla: dónde está la casilla y en qué menú.
    active: bool,
    panel: [f32; 4],
    menu_kind: Option<String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(State::default))
}

fn request(host: &dyn ClientHost, s: &mut State, kind: i32, slot: usize) {
    let action = Action { kind: mod_api::VarInt(kind), slot: mod_api::VarInt(slot as i32) };
    if let Ok(bytes) = mod_api::encode_payload(&action, 16)
        && host
            .queue_payload_to_server(&mod_api::PayloadId(crate::CHANNEL.into()), mod_api::PayloadBytes(bytes))
            .is_ok()
    {
        s.waiting.push_back(kind);
    }
}

/// Respuesta del servidor.
pub fn receive(view: View) {
    let item = if view.item.is_empty() { None } else { wire::decode(&view.item) };
    state(|s| s.inbox.push((item, view.pickup.0)));
}

fn has_item(host: &dyn ClientHost, menu: MenuRef, slot: usize) -> bool {
    matches!(menu.slot(host, slot), Some(Some(_)))
}

// --- Tick ---------------------------------------------------------------------------------------

pub fn tick(host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
    if host.local_player().is_none() {
        state(|s| {
            let off = s.off;
            *s = State { off, ..State::default() };
        });
        return;
    }
    let menu = host.screen_menu();
    let todo = state(|s| {
        if !s.asked {
            s.asked = true;
            request(&*host, s, logic::ACTION_SYNC, 0);
        }
        // Respuestas: cada una cierra la petición más antigua.
        for (item, pickup) in std::mem::take(&mut s.inbox) {
            s.silence = 0;
            if s.waiting.pop_front() == Some(logic::ACTION_RECOVER) {
                match usize::try_from(pickup) {
                    Ok(slot) => s.step = Some(Step::Pickup { slot, wait: logic::PICKUP_TICKS }),
                    Err(_) => s.ghost = None,
                }
            }
            // Sin nada más en camino, lo del servidor es lo que vale.
            if s.waiting.is_empty() {
                s.trash = item.and_then(|saved| ItemStack::from_saved_nbt(&*host, &saved));
            }
        }
        if !s.waiting.is_empty() {
            s.silence = s.silence.saturating_add(1);
            if s.silence >= SILENCE_TICKS {
                s.waiting.clear();
                s.ghost = None;
                s.silence = 0;
                request(&*host, s, logic::ACTION_SYNC, 0);
            }
        }
        let Some(menu) = menu else {
            // Pantalla cerrada: lo que quedara a medio camino está en el inventario.
            s.step = None;
            s.hidden.clear();
            s.ghost = None;
            return Do::Nothing;
        };
        s.hidden.retain_mut(|(slot, ttl)| {
            *ttl = ttl.saturating_sub(1);
            *ttl > 0 && has_item(&*host, menu, *slot)
        });
        let Some(step) = s.step else { return Do::Nothing };
        let (todo, next) = step.tick(has_item(&*host, menu, step.slot()));
        s.step = next;
        match todo {
            Do::SendTrash(slot) => {
                request(&*host, s, logic::ACTION_TRASH_SLOT, slot);
                s.hidden.push((slot, logic::HIDE_TICKS));
            }
            Do::Click(_) => s.ghost = None,
            Do::Nothing => {}
        }
        todo
    });
    if let (Do::Click(slot), Some(menu)) = (todo, menu) {
        menu.click(host, &[MenuClick::Pickup { slot: Some(slot), button: MouseButton::Left }]);
    }
}

// --- Entrada ------------------------------------------------------------------------------------

/// Pantallas donde puede haber papelera: el inventario y los contenedores que el servidor trata.
fn screen_ok(host: &dyn ClientHost, screen: &ScreenView<'_>) -> bool {
    screen.id == "inventory" && logic::supports_menu(screen.menu) && host.screen_menu().is_some()
}

/// T muestra u oculta la papelera; SUPR manda a la basura la pila bajo el ratón.
pub fn key_pressed(host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
    if !screen_ok(host, event.screen) {
        return Flow::Continue;
    }
    if logic::is_toggle_key(event.key) && event.modifiers == 0 {
        if !event.repeat {
            state(|s| s.off = !s.off);
        }
        return Flow::Cancel;
    }
    if !logic::is_delete_key(event.key) || state(|s| s.off) {
        return Flow::Continue;
    }
    let Some(menu) = host.screen_menu() else { return Flow::Continue };
    let Some(slot) = menu.hovered_slot(host) else { return Flow::Continue };
    let Some(Some(stack)) = menu.slot(host, slot) else { return Flow::Continue };
    if !event.repeat {
        state(|s| {
            if s.hidden.iter().any(|(hidden, _)| *hidden == slot) || s.step.is_some_and(|st| st.slot() == slot) {
                return;
            }
            request(host, s, logic::ACTION_TRASH_SLOT, slot);
            s.hidden.push((slot, logic::HIDE_TICKS));
            s.trash = Some(stack);
        });
    }
    Flow::Cancel
}

/// Primera casilla vacía que acepta `stack` entera: las del jugador primero, luego las demás.
fn free_slot(host: &dyn ClientHost, menu: MenuRef, kind: Option<&str>, stack: &ItemStack) -> Option<usize> {
    let count = menu.slot_count(host)?;
    let own = logic::player_slots(kind, count);
    own.clone().chain((0..count).filter(|slot| !own.contains(slot))).find(|&slot| {
        menu.slot(host, slot) == Some(None) && menu.slot_holds(host, slot, stack).unwrap_or(0) >= stack.count()
    })
}

/// Clic en la casilla de basura, como en cualquier casilla: con un objeto en el cursor lo deja
/// (lo que hubiera se pierde); con el cursor vacío coge lo que hay. Cualquier otro botón sobre
/// la casilla se traga: fuera del panel el juego lo tomaría por un clic fuera y tiraría el cursor.
pub fn container_mouse(host: &mut dyn ClientHost, event: &mut ContainerMouseInputPreEvent) -> Flow {
    let ContainerMouseInput::Button { button, pressed } = event.input else { return Flow::Continue };
    let (active, panel, kind) = state(|s| (s.active && !s.off, s.panel, s.menu_kind.clone()));
    if !active || !logic::contains(logic::layout(panel).slot, host.cursor()) {
        return Flow::Continue;
    }
    if !pressed || button != 0 || state(|s| s.step.is_some() || s.ghost.is_some()) {
        return Flow::Cancel;
    }
    let menu = event.menu;
    let Some(carried) = menu.carried(&*host) else { return Flow::Cancel };
    match logic::plan_click(carried.is_some(), state(|s| s.trash.is_some())) {
        logic::ClickPlan::CursorToTrash => {
            let Some(stack) = carried else { return Flow::Cancel };
            // Se deja en un hueco con el clic normal (tapado al dibujar) y desde ahí va a la basura.
            let Some(slot) = free_slot(&*host, menu, kind.as_deref(), &stack) else { return Flow::Cancel };
            if menu.click(host, &[MenuClick::Pickup { slot: Some(slot), button: MouseButton::Left }]) {
                state(|s| {
                    s.trash = Some(stack);
                    s.step = Some(Step::Trash { slot, wait: logic::SETTLE_TICKS });
                });
            }
        }
        logic::ClickPlan::TrashToCursor => state(|s| {
            request(&*host, s, logic::ACTION_RECOVER, 0);
            s.ghost = s.trash.take();
        }),
        logic::ClickPlan::Nothing => {}
    }
    Flow::Cancel
}

// --- Dibujo -------------------------------------------------------------------------------------

const PANEL: u32 = 0xFFC6_C6C6;
const BLACK: u32 = 0xFF00_0000;
const WHITE: u32 = 0xFFFF_FFFF;
const SHADOW: u32 = 0xFF55_5555;
const SLOT_DARK: u32 = 0xFF37_3737;
const SLOT_FILL: u32 = 0xFF8B_8B8B;
const ICON: u32 = 0xFF4A_4A4A;
const ICON_LINE: u32 = 0xFF8B_8B8B;
const HOVER: u32 = 0x80FF_FFFF;

fn rect(x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    [x, y, w, h]
}

fn draw_tab(draw: &mut dyn DrawContext, layout: &Layout) {
    let [x, y, w, h] = layout.tab;
    // Marco del panel: negro por fuera, bisel claro arriba-izquierda y oscuro abajo-derecha.
    // El borde superior queda tapado para que la pestaña cuelgue del panel.
    draw.fill(rect(x, y, w, h), BLACK);
    draw.fill(rect(x + 1.0, y, w - 2.0, h - 1.0), PANEL);
    draw.fill(rect(x + 1.0, y, 2.0, h - 3.0), WHITE);
    draw.fill(rect(x + w - 3.0, y, 2.0, h - 1.0), SHADOW);
    draw.fill(rect(x + 3.0, y + h - 3.0, w - 5.0, 2.0), SHADOW);
    // Casilla hundida, como las del inventario.
    let [sx, sy, s, _] = layout.slot;
    draw.fill(rect(sx, sy, s, s), SLOT_DARK);
    draw.fill(rect(sx + 1.0, sy + 1.0, s - 1.0, s - 1.0), WHITE);
    draw.fill(rect(sx + 1.0, sy + 1.0, s - 2.0, s - 2.0), SLOT_FILL);
}

/// Papelera dibujada con rectángulos, centrada en la zona del objeto.
fn draw_can(draw: &mut dyn DrawContext, item: [f32; 4]) {
    let cx = item[0] + item[2] / 2.0;
    let top = item[1] + 2.0;
    draw.fill(rect(cx - 2.0, top, 4.0, 1.0), ICON);
    draw.fill(rect(cx - 6.0, top + 1.0, 12.0, 2.0), ICON);
    draw.fill(rect(cx - 5.0, top + 4.0, 10.0, 10.0), ICON);
    for dx in [-2.5_f32, 0.0, 2.5] {
        draw.fill(rect(cx + dx - 0.5, top + 6.0, 1.0, 6.0), ICON_LINE);
    }
}

/// Recuerda dónde está la casilla para la entrada de ratón; dice si hay que dibujarla.
fn note_screen(host: &dyn ClientHost, screen: &ScreenView<'_>) -> bool {
    let ok = screen_ok(host, screen);
    state(|s| {
        s.active = ok;
        s.panel = screen.rect;
        s.menu_kind = screen.menu.map(str::to_owned);
        ok && !s.off
    })
}

pub fn render_background(host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
    if !note_screen(host, event.screen) {
        return;
    }
    let layout = logic::layout(event.screen.rect);
    draw_tab(&mut *event.draw, &layout);
    if state(|s| s.trash.is_none()) {
        draw_can(&mut *event.draw, layout.item);
    }
}

pub fn render_foreground(host: &dyn ClientHost, event: &mut ScreenRenderForegroundEvent<'_>) {
    if !screen_ok(host, event.screen) || state(|s| s.off) {
        return;
    }
    let (trash, masked) = state(|s| {
        let mut masked: Vec<usize> = s.hidden.iter().map(|(slot, _)| *slot).collect();
        masked.extend(s.step.map(Step::slot));
        (s.trash.clone(), masked)
    });
    // Casillas de paso: se dibujan vacías hasta que el movimiento termine.
    if !masked.is_empty()
        && let Some(boxes) = host.screen_menu().and_then(|menu| menu.slot_boxes(host))
    {
        for slot in masked {
            if let Some(Some(area)) = boxes.get(slot) {
                event.draw.fill(*area, SLOT_FILL);
            }
        }
    }
    let layout = logic::layout(event.screen.rect);
    if let Some(stack) = trash {
        event.draw.gui_draw_item_with(&stack, [layout.item[0], layout.item[1]], None);
    }
    if logic::contains(layout.item, event.screen.mouse) {
        event.draw.fill(layout.item, HOVER);
    }
}

pub fn render_post(host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
    if !screen_ok(host, event.screen) || state(|s| s.off) {
        return;
    }
    let [mx, my] = event.screen.mouse;
    let (ghost, trash) = state(|s| (s.ghost.clone(), s.trash.clone()));
    // Lo recuperado se ve ya en la mano, aunque el servidor aún no lo haya puesto ahí.
    if let Some(ghost) = ghost {
        event.draw.gui_draw_item_with(&ghost, [mx - 8.0, my - 8.0], None);
        return;
    }
    let cursor_empty = host.screen_menu().is_some_and(|menu| menu.carried(host) == Some(None));
    if !cursor_empty || !logic::contains(logic::layout(event.screen.rect).item, event.screen.mouse) {
        return;
    }
    let lines = trash
        .and_then(|stack| ItemResource::of(&stack).tooltip(host, false, false))
        .map(|elements| {
            elements
                .into_iter()
                .filter_map(|element| match element {
                    TooltipElement::Text(text, _) => Some(text),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .filter(|lines| !lines.is_empty())
        .unwrap_or_else(|| vec![Text::literal("Basura")]);
    let _ = event.draw.gui_tooltip(&lines, event.screen.mouse);
}
