//! Lee el equipo del jugador y dibuja el HUD: es la única parte que toca el juego.
use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::{
    ClientHost, Corner, DrawContext, EquipmentSlot, GuiDraw, GuiLayer, GuiLayerPlacement, Hand, ItemKey,
    RegisterGuiLayersEvent, Text,
};

use mod_api::client::hud_layout::PoseOp;

use crate::model::{
    self, Config, CornerPos, DisplayMode, Durability, Info, Orientation, anchor, arrange, build_info,
    cell_size, fade, layout_cell,
};
use crate::setting;

pub const LAYER: &str = "equipment_hud:equipment";

/// Borde de la barra y su fondo.
const BAR_BORDER: u32 = 0xFF00_0000;
const BAR_TRACK: u32 = 0xFF37_3737;

/// El jugador ha ocultado el HUD con la tecla (se mantiene hasta que la vuelve a pulsar).
static HIDDEN_BY_KEY: AtomicBool = AtomicBool::new(false);

pub fn toggle_hidden() -> bool {
    !HIDDEN_BY_KEY.fetch_xor(true, Ordering::Relaxed)
}

pub fn hidden_by_key() -> bool {
    HIDDEN_BY_KEY.load(Ordering::Relaxed)
}

pub fn register_layers(event: &mut RegisterGuiLayersEvent<'_>) {
    // Por debajo de todo: el chat, los avisos y los menús quedan encima del HUD.
    event.layers.push(GuiLayer { id: LAYER.into(), placement: GuiLayerPlacement::BelowAll });
}

/// Lee los ajustes del jugador (los que falten, con su valor por defecto).
pub fn read_config(host: &dyn ClientHost) -> Config {
    let default = Config::default();
    let flag = |key: &str, fallback: bool| host.setting_bool(key).unwrap_or(fallback);
    let number = |key: &str, fallback: f32| host.setting_f64(key).map_or(fallback, |v| v as f32);
    let choice = |key: &str| host.setting_choice(key).unwrap_or(0);
    Config {
        enabled: flag(setting::ENABLED, default.enabled),
        corner: CornerPos::from_index(choice(setting::CORNER)),
        orientation: Orientation::from_index(choice(setting::ORIENTATION)),
        mode: DisplayMode::from_index(choice(setting::MODE)),
        show_percent: flag(setting::SHOW_PERCENT, default.show_percent),
        show_empty: flag(setting::SHOW_EMPTY, default.show_empty),
        show_counts: flag(setting::SHOW_COUNTS, default.show_counts),
        scale: number(setting::SCALE, default.scale * 100.0) / 100.0,
        opacity: number(setting::OPACITY, default.opacity * 100.0) / 100.0,
        spacing: number(setting::SPACING, default.spacing),
        hide_in_inventory: flag(setting::HIDE_INVENTORY, default.hide_in_inventory),
        hide_in_menus: flag(setting::HIDE_MENUS, default.hide_in_menus),
        hide_in_chat: flag(setting::HIDE_CHAT, default.hide_in_chat),
    }
}

/// Una pieza que se dibuja: su icono y lo que se enseña a su lado.
struct Entry {
    /// `None` en una ranura vacía que se deja ver: el hueco sin icono.
    item: Option<ItemKey>,
    info: Info,
    text_w: f32,
}

/// Las seis piezas, en orden: casco, peto, pantalones, botas, mano principal y secundaria.
fn read_entries(host: &dyn ClientHost, draw: &dyn DrawContext, config: &Config) -> Vec<Entry> {
    let Some(player) = host.local_player() else { return Vec::new() };
    let Some(living) = host.living(player.entity()) else { return Vec::new() };
    let slots = [
        EquipmentSlot::Head,
        EquipmentSlot::Chest,
        EquipmentSlot::Legs,
        EquipmentSlot::Feet,
        EquipmentSlot::MainHand,
        EquipmentSlot::OffHand,
    ];
    let mut entries = Vec::new();
    for slot in slots {
        let stack = match slot {
            EquipmentSlot::MainHand => host.local_held_stack(Hand::Main),
            EquipmentSlot::OffHand => host.local_held_stack(Hand::Off),
            slot => living.equipment(host, slot),
        };
        let stack = stack.filter(|stack| stack.count() > 0);
        let Some(stack) = stack else {
            if config.show_empty {
                // Una ranura vacía deja su hueco, sin icono.
                entries.push(Entry { item: None, info: Info { bar: None, text: None }, text_w: 0.0 });
            }
            continue;
        };
        let key = stack.item();
        let durability = host.max_damage(key).and_then(|max| Durability::new(max, stack.damage()));
        let info = build_info(config, durability, stack.count());
        let text_w = info.text.as_ref().map_or(0.0, |(text, _)| draw.text_width(text));
        entries.push(Entry { item: Some(key), info, text_w });
    }
    entries
}

/// Hook `gui_layer_draw`.
pub fn draw_layer(host: &dyn ClientHost, layer: &str, draw: &mut dyn DrawContext) {
    if layer != LAYER {
        return;
    }
    let config = read_config(host);
    if !config.enabled || hidden_by_key() {
        return;
    }
    let screen = host.current_screen();
    if model::hidden_by_screen(&config, screen.as_ref().map(|s| s.id.as_str())) {
        return;
    }
    // F3 ocupa las esquinas de arriba (y alguna de abajo con sus gráficas): no se dibuja encima.
    if !host.native_corner_shown(to_corner(config.corner)) {
        return;
    }
    let entries = read_entries(host, draw, &config);
    if entries.is_empty() {
        return;
    }

    let sizes: Vec<[f32; 2]> =
        entries.iter().map(|e| cell_size(config.orientation, &e.info, e.text_w)).collect();
    let (rects, total) = arrange(config.orientation, &sizes, config.spacing);
    let scale = config.scale;
    let screen_size = draw.size();
    let origin = anchor(screen_size, [total[0] * scale, total[1] * scale], config.corner, model::MARGIN);
    let at = |x: f32, y: f32| [(origin[0] + x * scale).round(), (origin[1] + y * scale).round()];

    for (entry, rect) in entries.iter().zip(&rects) {
        let cell = layout_cell(config.orientation, *rect, &entry.info, entry.text_w);
        if let Some(item) = entry.item {
            let size = (model::ICON * scale).round();
            draw.item(item, at(cell.icon[0], cell.icon[1]), size);
        }
        if let (Some(bar), Some(fill)) = (cell.bar, cell.fill) {
            let color = entry.info.bar.map_or(model::WHITE, |(_, color)| color);
            fill_rect(draw, at, bar, fade(BAR_BORDER, config.opacity));
            fill_rect(draw, at, [bar[0] + 1.0, bar[1] + 1.0, bar[2] - 2.0, bar[3] - 2.0], fade(BAR_TRACK, config.opacity));
            if fill[2] > 0.0 {
                fill_rect(draw, at, fill, fade(color, config.opacity));
            }
        }
        if let (Some(pos), Some((text, color))) = (cell.text, entry.info.text.as_ref()) {
            let [tx, ty] = at(pos[0], pos[1]);
            scaled_text(draw, text, [tx, ty], scale, fade(*color, config.opacity));
        }
    }
}

fn to_corner(corner: CornerPos) -> Corner {
    match corner {
        CornerPos::TopLeft => Corner::TopLeft,
        CornerPos::TopRight => Corner::TopRight,
        CornerPos::BottomLeft => Corner::BottomLeft,
        CornerPos::BottomRight => Corner::BottomRight,
    }
}

/// Rectángulo `[x, y, ancho, alto]` en coordenadas del conjunto, pasado a pantalla.
fn fill_rect(draw: &mut dyn DrawContext, at: impl Fn(f32, f32) -> [f32; 2], rect: [f32; 4], color: u32) {
    let [x, y] = at(rect[0], rect[1]);
    let [x2, y2] = at(rect[0] + rect[2], rect[1] + rect[3]);
    draw.fill([x, y, (x2 - x).max(1.0), (y2 - y).max(1.0)], color);
}

/// Texto a `scale` veces su tamaño, con la esquina superior izquierda en `at`.
fn scaled_text(draw: &mut dyn DrawContext, text: &str, at: [f32; 2], scale: f32, argb: u32) {
    if (scale - 1.0).abs() < 0.01 {
        draw.text(text, at, argb, true);
        return;
    }
    let draws = [
        GuiDraw::Push(vec![PoseOp::Translate(at[0], at[1]), PoseOp::Scale(scale, scale)]),
        GuiDraw::Text { text: Text::literal(text.to_string()), x: 0, y: 0, color: argb, shadow: true },
        GuiDraw::Pop,
    ];
    if draw.gui_paint(&draws).is_err() {
        draw.text(text, at, argb, true);
    }
}
