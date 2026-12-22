//! Lado cliente: la pantalla del ataúd. Una rejilla de huecos con desplazamiento, sin límite de
//! objetos. Nada de esto decide nada: cada acción viaja como petición (`Request`) y el servidor
//! responde con lo que hay (`View`), que es lo único que se dibuja.
use crate::layout::{self, COLS, WINDOW};
use crate::{View, ACTION_SYNC, ACTION_TAKE, ACTION_TAKE_ALL, CH_REQUEST, MOD_ID};
use mod_api::{ClientHost, Compound, Flow, Host, ItemStack, Tag, Text};
use std::sync::Mutex;

/// Ticks entre refrescos mientras la pantalla está abierta.
const SYNC_EVERY: u32 = 20;
/// Ticks que dura un aviso en la pantalla.
const MESSAGE_TICKS: u32 = 80;

const BG_PANEL: u32 = 0xF0_21_14_0D;
const BG_EDGE: u32 = 0xFF_5A_3A_24;
const BG_EDGE_LIGHT: u32 = 0xFF_8A_5E_3C;
const SLOT_BG: u32 = 0xFF_14_0C_08;
const SLOT_HOVER: u32 = 0x80_FF_FF_FF;
const TRACK: u32 = 0xFF_14_0C_08;
const THUMB: u32 = 0xFF_8A_5E_3C;
const TEXT: u32 = 0xFF_E8_D8_C0;

#[derive(Default)]
struct Ui {
    /// Ataúd que se abrió (el último sobre el que se hizo clic derecho).
    pos: Option<[i32; 3]>,
    /// El servidor ha mandado abrir: la pantalla se abre en el siguiente tick.
    want_open: bool,
    title: String,
    total: usize,
    scroll: usize,
    /// Objetos de la página, tal cual llegaron.
    items: Vec<Compound>,
    /// Los mismos, ya convertidos para dibujarlos (se hace al dibujar, que tiene el host).
    stacks: Vec<Option<ItemStack>>,
    parsed: bool,
    message: Option<(String, bool, u32)>,
    close: bool,
    sync_in: u32,
    size: [f32; 2],
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);

fn with_ui<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut g = UI.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Ui::default))
}

/// Se hizo clic derecho en el ataúd de `pos`: si el servidor lo permite, la respuesta lo abrirá.
pub(crate) fn remember(pos: [i32; 3]) {
    with_ui(|u| u.pos = Some(pos));
}

fn send(host: &dyn ClientHost, action: i32, pos: [i32; 3], start: usize, slot: usize, half: bool) {
    let v = |n: i32| mod_api::VarInt(n);
    let req = crate::Request {
        action: v(action),
        x: v(pos[0]),
        y: v(pos[1]),
        z: v(pos[2]),
        start: v(start.min(i32::MAX as usize) as i32),
        slot: v(slot.min(i32::MAX as usize) as i32),
        half,
    };
    if let Ok(bytes) = mod_api::encode_payload(&req, 64) {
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
        u.title = v.title;
        u.total = v.total.0.max(0) as usize;
        let start = v.start.0.max(0) as usize;
        // El servidor manda lo que hay: si ajustó la página, el desplazamiento la sigue.
        u.scroll = layout::clamp_scroll(start / COLS, u.total);
        u.items = v
            .stacks
            .iter()
            .filter_map(|b| match Tag::from_network_bytes(b, None) {
                Ok((Tag::Compound(c), _)) => Some(c),
                _ => None,
            })
            .collect();
        u.stacks.clear();
        u.parsed = false;
        if !v.message.is_empty() {
            u.message = Some((v.message, v.ok, MESSAGE_TICKS));
        }
        if v.open {
            u.want_open = true;
        }
    });
}

pub(crate) fn tick(host: &mut dyn ClientHost) {
    let open = host.mod_screen() == Some(MOD_ID);
    enum Step {
        Nothing,
        Open,
        Close,
        Sync([i32; 3], usize),
    }
    let step = with_ui(|u| {
        if !open {
            if std::mem::take(&mut u.want_open) && u.pos.is_some() {
                u.close = false;
                u.sync_in = SYNC_EVERY;
                return Step::Open;
            }
            u.close = false;
            return Step::Nothing;
        }
        if std::mem::take(&mut u.close) {
            return Step::Close;
        }
        if let Some(m) = &mut u.message {
            m.2 = m.2.saturating_sub(1);
            if m.2 == 0 {
                u.message = None;
            }
        }
        match (u.pos, u.sync_in) {
            (Some(p), 0) => {
                u.sync_in = SYNC_EVERY;
                Step::Sync(p, layout::first_index(u.scroll))
            }
            _ => {
                u.sync_in = u.sync_in.saturating_sub(1);
                Step::Nothing
            }
        }
    });
    match step {
        Step::Open => {
            host.mod_screen_open(MOD_ID);
        }
        Step::Close => host.mod_screen_close(MOD_ID),
        Step::Sync(pos, start) => send(host, ACTION_SYNC, pos, start, 0, false),
        Step::Nothing => {}
    }
}

fn translate(host: &dyn ClientHost, key: &str) -> Option<String> {
    host.text_string(&Text::translate(key, vec![])).ok().filter(|s| s != key)
}

/// Nombre que se muestra de un objeto: su nombre personalizado, o el traducido de su item.
fn item_name(host: &dyn ClientHost, item: &Compound) -> String {
    if let Some(Tag::Compound(components)) = item.get(&"components".into()) {
        if let Some(Tag::String(name)) = components.get(&"minecraft:custom_name".into()) {
            if let Ok(name) = name.to_string() {
                return plain_name(&name);
            }
        }
    }
    let id = match item.get(&"id".into()) {
        Some(Tag::String(s)) => s.to_string().unwrap_or_default(),
        _ => String::new(),
    };
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id.as_str()));
    translate(host, &format!("item.{ns}.{path}"))
        .or_else(|| translate(host, &format!("block.{ns}.{path}")))
        .unwrap_or_else(|| path.replace('_', " "))
}

/// El texto de un nombre guardado como texto JSON (`"Excalibur"` o `{"text":"Excalibur"}`).
fn plain_name(raw: &str) -> String {
    let t = raw.trim();
    if let Some(inner) = t.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return inner.to_owned();
    }
    if let Some(start) = t.find("\"text\":\"") {
        let rest = &t[start + 8..];
        if let Some(end) = rest.find('"') {
            return rest[..end].to_owned();
        }
    }
    t.to_owned()
}

fn count_of(item: &Compound) -> u32 {
    crate::take::count_of(item)
}

fn border(d: &mut dyn mod_api::DrawContext, r: [f32; 4], light: u32, dark: u32) {
    d.fill([r[0], r[1], r[2], 1.0], light);
    d.fill([r[0], r[1], 1.0, r[3]], light);
    d.fill([r[0], r[1] + r[3] - 1.0, r[2], 1.0], dark);
    d.fill([r[0] + r[2] - 1.0, r[1], 1.0, r[3]], dark);
}

pub(crate) fn render(host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let size = event.draw.size();
    let mouse = event.screen.mouse;
    let d = &mut *event.draw;
    with_ui(|u| {
        u.size = size;
        if !u.parsed {
            let h: &dyn Host = host;
            u.stacks = u.items.iter().map(|c| ItemStack::from_nbt(h, c)).collect();
            u.parsed = true;
        }
        let l = layout::layout(size);
        d.draw_menu_background([0.0, 0.0, size[0], size[1]], true);
        d.fill(l.panel, BG_PANEL);
        border(d, l.panel, BG_EDGE_LIGHT, BG_EDGE);
        d.text(&u.title, l.title, TEXT, true);
        let count = format!("{} objetos", u.total);
        d.text(&count, [l.panel[0] + l.panel[2] - 8.0 - d.text_width(&count), l.title[1]], 0xFF_A8_98_80, false);

        let hover = layout::cell_at(&l, mouse);
        for i in 0..WINDOW {
            let o = layout::cell_origin(&l, i);
            d.fill([o[0], o[1], layout::CELL, layout::CELL], SLOT_BG);
            border(d, [o[0], o[1], layout::CELL, layout::CELL], 0xFF_08_04_02, 0xFF_3A_26_18);
            if let Some(Some(stack)) = u.stacks.get(i) {
                d.gui_draw_item_with(stack, [o[0] + 1.0, o[1] + 1.0], None);
            }
            if hover == Some(i) {
                d.fill([o[0] + 1.0, o[1] + 1.0, layout::CELL - 2.0, layout::CELL - 2.0], SLOT_HOVER);
            }
        }

        // Barra de desplazamiento.
        d.fill(l.track, TRACK);
        let thumb = layout::thumb(&l, u.scroll, u.total);
        d.fill(thumb, THUMB);

        // Botón «Recoger todo».
        let over = layout::contains(l.take_all, mouse);
        let _ = d.widget_button(l.take_all, &Text::literal("Recoger todo".to_owned()), u.total > 0, over);

        if let Some((text, ok, left)) = &u.message {
            let fade = (*left as f32 / MESSAGE_TICKS as f32).min(1.0);
            let alpha = ((fade * 4.0).min(1.0) * 255.0) as u32;
            let rgb = if *ok { 0x00_80_FF_80 } else { 0x00_FF_80_80 };
            let x = l.take_all[0] + l.take_all[2] + 8.0;
            d.text(text, [x, l.take_all[1] + 5.0], (alpha << 24) | rgb, true);
        }

        // Pista del objeto bajo el ratón.
        if let Some(i) = hover {
            if let (Some(item), Some(Some(_))) = (u.items.get(i), u.stacks.get(i)) {
                let lines = [
                    Text::literal(item_name(host, item)),
                    Text::literal(format!("§7Cantidad: {}", count_of(item))),
                    Text::literal("§8Clic: sacar · Clic derecho: la mitad".to_owned()),
                ];
                let _ = d.gui_tooltip(&lines, mouse);
            }
        }
    });
}

pub(crate) fn click(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    let mouse = event.screen.mouse;
    let button = event.button;
    let action = with_ui(|u| {
        let l = layout::layout(u.size);
        let pos = u.pos?;
        if layout::contains(l.take_all, mouse) && button == 0 && u.total > 0 {
            return Some((ACTION_TAKE_ALL, pos, layout::first_index(u.scroll), 0, false));
        }
        if layout::contains(l.track, mouse) && button == 0 {
            u.scroll = layout::scroll_from_track(&l, mouse[1], u.total);
            return Some((ACTION_SYNC, pos, layout::first_index(u.scroll), 0, false));
        }
        let cell = layout::cell_at(&l, mouse)?;
        (button == 0 || button == 1).then_some(())?;
        // Solo los huecos con objeto: uno vacío no pide nada.
        u.items.get(cell)?;
        Some((ACTION_TAKE, pos, layout::first_index(u.scroll), layout::first_index(u.scroll) + cell, button == 1))
    });
    if let Some((action, pos, start, slot, half)) = action {
        click_sound(host);
        send(host, action, pos, start, slot, half);
    }
    Flow::Cancel
}

pub(crate) fn scrolled(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    let wheel = event.scroll[1];
    let request = with_ui(|u| {
        let next = layout::scroll_wheel(u.scroll, wheel, u.total);
        if next == u.scroll {
            return None;
        }
        u.scroll = next;
        u.pos.map(|p| (p, layout::first_index(next)))
    });
    if let Some((pos, start)) = request {
        send(host, ACTION_SYNC, pos, start, 0, false);
    }
    Flow::Cancel
}

/// La tecla de inventario cierra la pantalla, como en cualquier contenedor.
pub(crate) fn key(host: &dyn ClientHost, event: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if matches!(event.key, "key.keyboard.e" | "e" | "E") {
        with_ui(|u| u.close = true);
        return Flow::Cancel;
    }
    Flow::Continue
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_come_out_of_json_text() {
        assert_eq!(plain_name("\"Excalibur\""), "Excalibur");
        assert_eq!(plain_name("{\"text\":\"Excalibur\",\"italic\":false}"), "Excalibur");
        assert_eq!(plain_name("Excalibur"), "Excalibur");
    }
}
