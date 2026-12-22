//! Lado cliente: qué hay bajo la mira y la ventanita que lo cuenta.
use crate::logic::{self, Heart, Placement};
use crate::net::{Info, REQUEST, Request};
use mod_api::{
    BlockBreakingState, BlockState, ClientHost, CrosshairTarget, DrawContext, EntityRef, Identifier, ItemKey,
};
use mod_api::HostBlockStates;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// Cada cuántos ticks se vuelve a preguntar al servidor por el mismo bloque.
const REFRESH_TICKS: u64 = 10;

/// Espacio de nombres → nombre del mod, leído al registrar.
pub static MODS: OnceLock<Vec<(String, String)>> = OnceLock::new();

#[derive(Default)]
struct State {
    tick: u64,
    last_request: Option<([i32; 3], u64)>,
    info: Option<Info>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(State::default))
}

/// Respuesta del servidor.
pub fn receive(info: Info) {
    state(|s| s.info = Some(info));
}

/// Ajustes leídos una vez por frame.
struct Settings {
    placement: Placement,
    show_mod: bool,
    show_health: bool,
    show_progress: bool,
    show_tool: bool,
    show_machine: bool,
}

fn flag(host: &dyn ClientHost, key: &str) -> bool {
    host.setting_bool(key).unwrap_or(true)
}

impl Settings {
    fn read(host: &dyn ClientHost) -> Self {
        Self {
            placement: Placement::from_index(host.setting_choice("position").unwrap_or(0)),
            show_mod: flag(host, "show_mod"),
            show_health: flag(host, "show_health"),
            show_progress: flag(host, "show_progress"),
            show_tool: flag(host, "show_tool"),
            show_machine: flag(host, "show_machine"),
        }
    }
}

/// Cada tick: se pregunta al servidor por el contenido del bloque o la vida de la criatura que
/// se mira (el cliente no conoce la vida de los mobs).
pub fn tick(host: &mut dyn ClientHost) {
    let now = state(|s| {
        s.tick += 1;
        s.tick
    });
    if !flag(host, "enabled") {
        return;
    }
    let request = match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos, .. }) if flag(host, "show_machine") => {
            Some(Request::at([pos.x, pos.y, pos.z]))
        }
        Some(CrosshairTarget::Entity { entity, .. }) if flag(host, "show_health") => {
            Some(Request::entity(entity.id()))
        }
        _ => None,
    };
    let Some(request) = request else {
        state(|s| s.last_request = None);
        return;
    };
    // Clave para no repetir la pregunta: la posición del bloque, o el id de la criatura con una
    // altura que ningún bloque tiene.
    let key = match request.entity {
        Some(id) => [id.0, i32::MIN, i32::MIN],
        None => request.pos(),
    };
    if !state(|s| logic::should_request(s.last_request, key, now, REFRESH_TICKS)) {
        return;
    }
    state(|s| s.last_request = Some((key, now)));
    if let Some(token) = REQUEST.get() {
        // Contra un servidor sin Waila el canal no existe y esto falla: no pasa nada.
        let _ = token.send(host, &request);
    }
}

/// Una fila de la ventanita.
enum Row {
    Text(String, u32),
    /// Texto con una barra debajo, llena en `fraction`.
    Bar { label: String, fraction: f32, color: u32 },
    Hearts(Vec<Heart>),
    /// Icono de la herramienta mínima y si la de la mano sirve.
    Tool { item: Option<ItemKey>, ok: bool },
    Items { items: Vec<(ItemKey, i64)>, more: usize },
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Row::Text(..) => logic::LINE,
            Row::Bar { .. } => logic::LINE + logic::BAR_HEIGHT + 2.0,
            Row::Hearts(h) => h.len().div_ceil(logic::HEARTS_PER_ROW) as f32 * (logic::HEART + 1.0),
            Row::Tool { .. } => logic::ICON + 1.0,
            Row::Items { items, more } => {
                logic::item_rows(items.len()) as f32 * logic::ITEM_SLOT + if *more > 0 { logic::LINE } else { 0.0 }
            }
        }
    }

    fn width(&self, draw: &dyn DrawContext) -> f32 {
        match self {
            Row::Text(t, _) => draw.text_width(t),
            Row::Bar { label, .. } => draw.text_width(label).max(80.0),
            Row::Hearts(h) => h.len().min(logic::HEARTS_PER_ROW) as f32 * logic::HEART_STEP + 1.0,
            Row::Tool { item, ok } => {
                let icon = if item.is_some() { logic::ICON + 3.0 } else { 0.0 };
                icon + draw.text_width(harvest_mark(*ok).0)
            }
            Row::Items { items, .. } => items.len().min(logic::ITEMS_PER_ROW) as f32 * logic::ITEM_SLOT,
        }
    }
}

/// Lo que se va a dibujar.
struct Panel {
    icon: Option<ItemKey>,
    rows: Vec<Row>,
}

fn tr(host: &dyn ClientHost, key: &str) -> Option<String> {
    host.translate(key).filter(|s| !s.is_empty())
}

fn tr_or(host: &dyn ClientHost, key: &str, fallback: &str) -> String {
    tr(host, key).unwrap_or_else(|| fallback.to_owned())
}

fn item_by_id(host: &dyn ClientHost, id: &str) -> Option<ItemKey> {
    let key = host.item_key(&Identifier::parse(id).ok()?)?;
    (key.id(host) != "minecraft:air").then_some(key)
}

fn mod_row(host: &dyn ClientHost, settings: &Settings, id: &str) -> Option<Row> {
    let _ = host;
    settings.show_mod.then(|| {
        let (ns, _) = logic::split_id(id);
        let known = MODS.get().map(Vec::as_slice).unwrap_or(&[]);
        Row::Text(logic::mod_name(ns, known), logic::MOD_COLOR)
    })
}

fn block_panel(host: &dyn ClientHost, settings: &Settings, pos: [i32; 3], state: BlockState) -> Option<Panel> {
    let block = state.block();
    let id = block.id(host);
    if id == "minecraft:air" || id == "minecraft:cave_air" || id == "minecraft:void_air" {
        return None;
    }
    let icon = host.block_item(block).filter(|k| k.id(host) != "minecraft:air");
    let name = tr(host, &logic::translation_key("block", &id))
        .or_else(|| icon.and_then(|k| tr(host, &logic::translation_key("item", &k.id(host)))))
        .unwrap_or_else(|| logic::pretty_path(&id));

    let mut rows = vec![Row::Text(name, logic::NAME_COLOR)];

    if settings.show_tool {
        tool_rows(host, state, &mut rows);
    }

    if settings.show_progress {
        let breaking = host.local_player().and_then(|p| p.block_breaking(host));
        if let Some(BlockBreakingState::Breaking { position, progress, .. }) = breaking
            && [position.x, position.y, position.z] == pos
            && progress > 0.0
        {
            let label = format!("{}: {}%", tr_or(host, "waila.breaking", "Breaking"), logic::percent(progress));
            rows.push(Row::Bar { label, fraction: progress.clamp(0.0, 1.0), color: 0xFFFF_FFFF });
        }
    }

    if settings.show_machine {
        let info = self::state(|s| s.info.clone()).filter(|i| i.pos() == pos);
        if let Some(info) = info {
            machine_rows(host, &info, &mut rows);
        }
    }

    rows.extend(mod_row(host, settings, &id));
    Some(Panel { icon, rows })
}

fn tool_rows(host: &dyn ClientHost, state: BlockState, rows: &mut Vec<Row>) {
    let block = state.block();
    let tool = logic::TOOLS.iter().find(|(tag, _)| host.block_in_tag(block, tag) == Some(true));
    let requires = host.block_states().requires_correct_tool(state).unwrap_or(false);
    if tool.is_none() && !requires {
        return;
    }
    let tier = logic::TIERS
        .iter()
        .find(|(tag, _)| host.block_in_tag(block, tag) == Some(true))
        .map(|(_, tier)| *tier);
    // Sin tipo conocido (bloque de otro mod que pide herramienta) solo sale la marca.
    let item = tool.and_then(|(_, tool)| item_by_id(host, &logic::tool_item(tool, tier)));
    let ok = host
        .local_player()
        .and_then(|p| p.has_correct_tool_for_drops(host, state))
        .unwrap_or(true);
    rows.push(Row::Tool { item, ok });
}

fn harvest_mark(ok: bool) -> (&'static str, u32) {
    if ok { ("\u{2714}", logic::GOOD_COLOR) } else { ("\u{2718}", logic::BAD_COLOR) }
}

fn machine_rows(host: &dyn ClientHost, info: &Info, rows: &mut Vec<Row>) {
    if let Some(energy) = &info.energy {
        let (amount, capacity) = (energy.amount.0, energy.capacity.0);
        rows.push(Row::Bar {
            label: logic::energy_text(amount, capacity),
            fraction: if capacity > 0 { amount as f32 / capacity as f32 } else { 0.0 },
            color: 0xFFE0_3030,
        });
    }
    for fluid in &info.fluids {
        let (amount, capacity) = (fluid.amount.0, fluid.capacity.0);
        let name = host.fluid_name(&fluid.id);
        let name = if name.is_empty() { logic::pretty_path(&fluid.id) } else { name };
        rows.push(Row::Bar {
            label: format!("{name}: {}", logic::fluid_amount_text(amount, capacity)),
            fraction: if capacity > 0 { amount as f32 / capacity as f32 } else { 1.0 },
            color: if fluid.id.contains("lava") { 0xFFFF_8020 } else { 0xFF30_60FF },
        });
    }
    let items: Vec<(ItemKey, i64)> = info
        .items
        .iter()
        .filter_map(|i| Some((item_by_id(host, &i.id)?, i.count.0)))
        .collect();
    if !items.is_empty() {
        let more = (info.distinct_items.0.max(0) as usize).saturating_sub(items.len());
        rows.push(Row::Items { items, more });
    }
}

fn entity_panel(host: &dyn ClientHost, settings: &Settings, entity: EntityRef) -> Option<Panel> {
    let kind = entity.kind(host)?;
    let id = kind.id(host);
    let type_name = tr(host, &logic::translation_key("entity", &id)).unwrap_or_else(|| logic::pretty_path(&id));
    let name = entity.name(host).filter(|n| !n.is_empty()).unwrap_or(type_name);

    let icon = if id == "minecraft:player" {
        item_by_id(host, "minecraft:player_head")
    } else {
        item_by_id(host, &format!("{id}_spawn_egg"))
    };

    let mut rows = vec![Row::Text(name, logic::NAME_COLOR)];
    // La vida de los mobs la manda el servidor; el cliente solo sabe la del propio jugador.
    let from_server = self::state(|s| s.info.clone())
        .filter(|i| i.entity.map(|id| id.0 as u32) == Some(entity.id()))
        .and_then(|i| i.health)
        .map(|h| h.values());
    let local = || {
        let living = host.living(entity)?;
        Some((living.health(host)?, living.max_health(host)?))
    };
    if settings.show_health
        && let Some((health, max)) = from_server.or_else(local)
    {
        match logic::hearts(health, max) {
            Some(hearts) => rows.push(Row::Hearts(hearts)),
            None => rows.push(Row::Text(
                format!("\u{2764} {}", logic::health_text(health, max)),
                logic::BAD_COLOR,
            )),
        }
    }
    rows.extend(mod_row(host, settings, &id));
    Some(Panel { icon, rows })
}

/// Nombres posibles de los sprites de corazón de vanilla; se recuerda el que funciona.
const HEART_SPRITES: [&str; 3] = ["hud/heart/", "minecraft:hud/heart/", "gui/sprites/hud/heart/"];
const UNKNOWN: usize = usize::MAX;
const NO_SPRITE: usize = usize::MAX - 1;
static HEART_PREFIX: AtomicUsize = AtomicUsize::new(UNKNOWN);

fn heart_sprite(draw: &mut dyn DrawContext, name: &str, at: [f32; 2]) -> bool {
    let dst = [at[0], at[1], logic::HEART, logic::HEART];
    let src = [0.0, 0.0, logic::HEART, logic::HEART];
    match HEART_PREFIX.load(Ordering::Relaxed) {
        NO_SPRITE => false,
        UNKNOWN => {
            for (i, prefix) in HEART_SPRITES.iter().enumerate() {
                if draw.sprite(&format!("{prefix}{name}"), src, dst, None) {
                    HEART_PREFIX.store(i, Ordering::Relaxed);
                    return true;
                }
            }
            HEART_PREFIX.store(NO_SPRITE, Ordering::Relaxed);
            false
        }
        i => draw.sprite(&format!("{}{name}", HEART_SPRITES[i]), src, dst, None),
    }
}

fn draw_hearts(draw: &mut dyn DrawContext, hearts: &[Heart], at: [f32; 2]) {
    for (i, heart) in hearts.iter().enumerate() {
        let x = at[0] + (i % logic::HEARTS_PER_ROW) as f32 * logic::HEART_STEP;
        let y = at[1] + (i / logic::HEARTS_PER_ROW) as f32 * (logic::HEART + 1.0);
        if heart_sprite(draw, "container", [x, y]) {
            match heart {
                Heart::Full => {
                    heart_sprite(draw, "full", [x, y]);
                }
                Heart::Half => {
                    heart_sprite(draw, "half", [x, y]);
                }
                Heart::Empty => {}
            }
        } else {
            // Sin sprites: corazones de texto.
            let color = match heart {
                Heart::Full => 0xFFFF_3030,
                Heart::Half => 0xFFFF_9090,
                Heart::Empty => 0xFF40_4040,
            };
            draw.text("\u{2764}", [x, y], color, true);
        }
    }
}

fn draw_panel(draw: &mut dyn DrawContext, panel: &Panel, placement: Placement) {
    let text_width = panel.rows.iter().map(|r| r.width(draw)).fold(0.0, f32::max);
    let rows_height: f32 = panel.rows.iter().map(Row::height).sum();
    let size = logic::box_size(text_width, 0.0, rows_height, panel.icon.is_some());
    let [x, y] = placement.origin(size, draw.size());
    let [w, h] = size;

    // Caja con el aspecto de los tooltips de vanilla.
    draw.fill([x + 1.0, y, w - 2.0, h], logic::BACKGROUND);
    draw.fill([x, y + 1.0, 1.0, h - 2.0], logic::BACKGROUND);
    draw.fill([x + w - 1.0, y + 1.0, 1.0, h - 2.0], logic::BACKGROUND);
    draw.fill_gradient([x + 1.0, y + 1.0, 1.0, h - 2.0], logic::BORDER_TOP, logic::BORDER_BOTTOM);
    draw.fill_gradient([x + w - 2.0, y + 1.0, 1.0, h - 2.0], logic::BORDER_TOP, logic::BORDER_BOTTOM);
    draw.fill([x + 1.0, y + 1.0, w - 2.0, 1.0], logic::BORDER_TOP);
    draw.fill([x + 1.0, y + h - 2.0, w - 2.0, 1.0], logic::BORDER_BOTTOM);

    let mut left = x + logic::PADDING;
    if let Some(icon) = panel.icon {
        let icon_y = y + ((h - logic::ICON) / 2.0).floor().min(logic::PADDING + 2.0);
        draw.item(icon, [left, icon_y], logic::ICON);
        left += logic::ICON + logic::ICON_GAP;
    }
    let mut cy = y + logic::PADDING + 1.0;
    for row in &panel.rows {
        match row {
            Row::Text(t, color) => draw.text(t, [left, cy], *color, true),
            Row::Bar { label, fraction, color } => {
                draw.text(label, [left, cy], logic::INFO_COLOR, true);
                let bar_w = row.width(draw);
                let by = cy + logic::LINE;
                draw.fill([left, by, bar_w, logic::BAR_HEIGHT], 0xFF20_2020);
                draw.fill([left, by, (bar_w * fraction).round(), logic::BAR_HEIGHT], *color);
            }
            Row::Hearts(hearts) => draw_hearts(draw, hearts, [left, cy]),
            Row::Tool { item, ok } => {
                let mut tx = left;
                if let Some(item) = item {
                    draw.item(*item, [left, cy], logic::ICON);
                    tx += logic::ICON + 3.0;
                }
                let (mark, color) = harvest_mark(*ok);
                draw.text(mark, [tx, cy + 4.0], color, true);
            }
            Row::Items { items, more } => {
                for (i, (key, count)) in items.iter().enumerate() {
                    let ix = left + (i % logic::ITEMS_PER_ROW) as f32 * logic::ITEM_SLOT;
                    let iy = cy + (i / logic::ITEMS_PER_ROW) as f32 * logic::ITEM_SLOT;
                    draw.item(*key, [ix, iy], logic::ICON);
                    if *count > 1 {
                        let text = logic::stack_count(*count);
                        let tw = draw.text_width(&text);
                        draw.text(&text, [ix + 17.0 - tw, iy + 9.0], 0xFFFF_FFFF, true);
                    }
                }
                if *more > 0 {
                    let ty = cy + logic::item_rows(items.len()) as f32 * logic::ITEM_SLOT;
                    draw.text(&format!("+{more}"), [left, ty], logic::INFO_COLOR, true);
                }
            }
        }
        cy += row.height();
    }
}

/// Cada frame, encima del HUD.
pub fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, gui_hidden: bool) {
    if gui_hidden || !host.playing() || !flag(host, "enabled") {
        return;
    }
    let settings = Settings::read(host);
    let panel = match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos, state, .. }) => block_panel(host, &settings, [pos.x, pos.y, pos.z], state),
        Some(CrosshairTarget::Entity { entity, .. }) => entity_panel(host, &settings, entity),
        _ => None,
    };
    if let Some(panel) = panel {
        draw_panel(draw, &panel, settings.placement);
    }
}
