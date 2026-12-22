//! Lado cliente: la interfaz del ascensor. Las acciones viajan como peticiones y el servidor
//! responde con el estado; la interfaz no guarda nada permanente.
use crate::screen::{self, Edit, Hit, Target};
use crate::{Request, View, ACTION_GO, ACTION_RENAME_FLOOR, ACTION_RENAME_LIFT, ACTION_SYNC, CH_REQUEST, MOD_ID};
use mod_api::{ClientHost, Flow};
use std::sync::Mutex;

/// Ticks entre sincronizaciones mientras la interfaz está abierta.
const SYNC_EVERY: u32 = 5;
const MESSAGE_TICKS: u32 = 60;

#[derive(Default)]
struct Ui {
    view: Option<View>,
    sync_in: u32,
    close: bool,
    size: [f32; 2],
    message: Option<(String, bool, u32)>,
    /// Abrir la pantalla en el próximo tick (la respuesta llega fuera del hilo de dibujo).
    open: bool,
    /// Nombre que se está escribiendo y reloj para el cursor.
    edit: Option<Edit>,
    clock: u32,
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);

fn with_ui<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut g = UI.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Ui::default))
}

fn send(host: &dyn ClientHost, action: i32, floor: i32, text: &str, view: &View) {
    let req = Request {
        action: mod_api::VarInt(action),
        x: view.x,
        y: view.y,
        z: view.z,
        id: view.id.clone(),
        floor: mod_api::VarInt(floor),
        text: text.to_string(),
    };
    if let Ok(bytes) = mod_api::encode_payload(&req, 256) {
        let _ = host.queue_payload_to_server(&mod_api::PayloadId(CH_REQUEST.into()), mod_api::PayloadBytes(bytes));
    }
}

fn click_sound(host: &dyn ClientHost) {
    let _ = host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.button.click"), 0);
}

/// Respuesta del servidor.
pub(crate) fn receive(v: View) {
    with_ui(|u| {
        if !v.valid {
            u.close = true;
            return;
        }
        if v.open {
            u.open = true;
            u.close = false;
            u.message = None;
            u.edit = None;
            u.sync_in = SYNC_EVERY;
        }
        if !v.message.is_empty() {
            u.message = Some((v.message.clone(), v.ok, MESSAGE_TICKS));
        }
        u.view = Some(v);
    });
}

pub(crate) fn tick(host: &mut dyn ClientHost) {
    let want_open = with_ui(|u| std::mem::take(&mut u.open));
    if want_open {
        host.mod_screen_open(MOD_ID);
        return;
    }
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let (sync, close) = with_ui(|u| {
        u.clock = u.clock.wrapping_add(1);
        if let Some(m) = &mut u.message {
            m.2 = m.2.saturating_sub(1);
            if m.2 == 0 {
                u.message = None;
            }
        }
        let close = std::mem::take(&mut u.close);
        if close {
            u.edit = None;
        }
        let sync = if u.sync_in == 0 {
            u.sync_in = SYNC_EVERY;
            u.view.clone()
        } else {
            u.sync_in -= 1;
            None
        };
        (sync, close)
    });
    if close {
        host.mod_screen_close(MOD_ID);
        return;
    }
    if let Some(v) = sync {
        send(host, ACTION_SYNC, 0, "", &v);
    }
}

pub(crate) fn render(host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let size = event.draw.size();
    let mouse = event.screen.mouse;
    with_ui(|u| {
        u.size = size;
        let Some(view) = u.view.as_ref() else { return };
        let message = u.message.as_ref().map(|(t, ok, left)| (t.as_str(), *ok, *left as f32 / MESSAGE_TICKS as f32));
        let editing = u.edit.as_ref().map(|e| (e, u.clock as f32));
        screen::render(event.draw, size, mouse, &screen::Model { view, message, editing });
    });
}

pub(crate) fn click(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    let mouse = event.screen.mouse;
    let (hit, view) = with_ui(|u| {
        let n = u.view.as_ref().map_or(0, |v| v.floors.len());
        (screen::hit(&screen::layout(u.size, n), mouse), u.view.clone())
    });
    let Some(view) = view else { return Flow::Cancel };
    match (event.button, hit) {
        // Clic derecho: renombrar el ascensor o una planta.
        (1, Hit::Title) => {
            click_sound(host);
            with_ui(|u| u.edit = Some(Edit::new(Target::Lift, &view.name)));
        }
        (1, Hit::Floor(i)) => {
            if let Some(f) = view.floors.get(i) {
                click_sound(host);
                with_ui(|u| u.edit = Some(Edit::new(Target::Floor(i), &f.name)));
            }
        }
        (0, Hit::Close) => {
            click_sound(host);
            with_ui(|u| u.close = true);
        }
        (0, _) if with_ui(|u| u.edit.take().is_some()) => {}
        (0, Hit::Floor(i)) if view.status != "blocked" => {
            click_sound(host);
            if let Some(f) = view.floors.get(i) {
                send(host, ACTION_GO, f.y.0, "", &view);
            }
            with_ui(|u| u.sync_in = 1);
        }
        _ => {}
    }
    Flow::Cancel
}

/// Texto escrito mientras se renombra.
pub(crate) fn typed(host: &dyn ClientHost, event: &mut mod_api::ScreenCharTypedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    with_ui(|u| {
        if let Some(e) = &mut u.edit {
            e.push(event.c);
        }
    });
    Flow::Cancel
}

/// Confirma el nombre en edición y lo envía al servidor.
fn commit(host: &dyn ClientHost) {
    let (edit, view) = with_ui(|u| (u.edit.take(), u.view.clone()));
    let (Some(edit), Some(view)) = (edit, view) else { return };
    let Some(text) = edit.finish() else { return };
    match edit.target {
        Target::Lift => send(host, ACTION_RENAME_LIFT, 0, &text, &view),
        Target::Floor(i) => {
            if let Some(f) = view.floors.get(i) {
                send(host, ACTION_RENAME_FLOOR, f.y.0, &text, &view);
            }
        }
    }
    with_ui(|u| u.sync_in = 1);
}

/// Mientras se renombra, el teclado edita el nombre; si no, la tecla de inventario cierra la
/// interfaz, como en cualquier contenedor.
pub(crate) fn key(host: &dyn ClientHost, event: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if with_ui(|u| u.edit.is_some()) {
        match event.key {
            "key.keyboard.enter" | "key.keyboard.keypad.enter" => commit(host),
            "key.keyboard.escape" => with_ui(|u| u.edit = None),
            "key.keyboard.backspace" => with_ui(|u| {
                if let Some(e) = &mut u.edit {
                    e.backspace();
                }
            }),
            _ => {}
        }
        return Flow::Cancel;
    }
    if matches!(event.key, "key.keyboard.e" | "e" | "E") {
        with_ui(|u| u.close = true);
        return Flow::Cancel;
    }
    Flow::Continue
}
