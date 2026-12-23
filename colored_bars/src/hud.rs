//! Pinta las barras. La de armadura va encima de la del juego; con más de 20 de vida se oculta la capa
//! del juego, que apilaría filas de corazones, y se pinta entera con una sola fila.
use crate::bars::{self, FULL, HALF_WIDTH, Shake};
use mod_api::{ClientHost, DrawContext, EquipmentSlot, HealthInputs};
use std::borrow::Cow;
use std::sync::Mutex;

const WHITE: u32 = u32::MAX;
const HEART: &str = "colored_bars:gui/sprites/heart";
/// Cuánto se ve el golpe: la vida que había antes de él, en ms.
const TRAIL_MS: i64 = 1000;

#[derive(Default)]
struct State {
    /// Lo que suman la dureza y Protección, del último tick.
    toughness: f64,
    protection: u32,
    /// Los datos de este fotograma, hasta que se pinta la capa.
    frame: Option<Frame>,
    trail: Trail,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// Lo que se usa de `HealthInputs`, que no se puede copiar.
#[derive(Clone)]
struct Inputs {
    tick: i32,
    health: f32,
    max_health: f32,
    absorption: f32,
    armor: i32,
    food: i32,
    saturation: f32,
    /// `poisoned_`, `withered_`, `frozen_` o nada.
    kind: String,
    regeneration: bool,
    hunger: bool,
    hardcore: bool,
    air: i32,
    max_air: i32,
    under_water: bool,
    vehicle_hearts: i32,
}

impl Inputs {
    fn new(i: &HealthInputs) -> Self {
        // El tipo de corazón no tiene nombre público; el de depuración es el del dibujo.
        let kind = match format!("{:?}", i.kind).to_lowercase().as_str() {
            "normal" => String::new(),
            kind => format!("{kind}_"),
        };
        Self {
            tick: i.tick,
            health: i.health,
            max_health: i.max_health,
            absorption: i.absorption,
            armor: i.armor,
            food: i.food,
            saturation: i.saturation,
            kind,
            regeneration: i.regeneration,
            hunger: i.hunger,
            hardcore: i.hardcore,
            air: i.air,
            max_air: i.max_air,
            under_water: i.under_water,
            vehicle_hearts: i.vehicle_hearts,
        }
    }
}

/// Un icono de 9×9, o su mitad izquierda, teñido.
struct Icon {
    name: Cow<'static, str>,
    x: i32,
    y: i32,
    half: bool,
    color: u32,
}

#[derive(Clone)]
struct Frame {
    inputs: Inputs,
    armor: i32,
    /// La vida de antes del golpe, y si toca parpadeo.
    old: i32,
    blink: bool,
}

/// El parpadeo de `Hud.extractPlayerHealth`.
#[derive(Default)]
struct Trail {
    last: i32,
    shown: i32,
    since: i64,
    blink_until: i64,
}

impl Trail {
    fn update(&mut self, health: i32, tick: i64, millis: i64, hurt: bool) -> (i32, bool) {
        let blink = self.blink_until > tick && (self.blink_until - tick) / 3 % 2 == 1;
        if health != self.last && hurt {
            self.since = millis;
            self.blink_until = tick + if health < self.last { 20 } else { 10 };
        }
        if millis - self.since > TRAIL_MS {
            self.shown = health;
            self.since = millis;
        }
        self.last = health;
        (self.shown, blink)
    }
}

pub fn tick(host: &dyn ClientHost) {
    let Some(living) = host.local_player().and_then(|p| host.living(p.entity())) else { return };
    let toughness = living.attribute_value(host, "minecraft:armor_toughness").unwrap_or(0.0);
    let protection = [EquipmentSlot::Head, EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet]
        .into_iter()
        .filter_map(|slot| living.equipment(host, slot))
        .flat_map(|stack| stack.enchantments())
        .filter(|(id, _)| id == "minecraft:protection")
        .map(|(_, level)| level)
        .sum();
    with(|s| (s.toughness, s.protection) = (toughness, protection));
}

fn on(host: &dyn ClientHost, setting: &str) -> bool {
    host.setting_bool(setting).unwrap_or(true)
}

/// Apunta los datos de las barras de este fotograma.
pub fn prepare(host: &dyn ClientHost, inputs: &HealthInputs) {
    let colored = on(host, "armor");
    with(|s| {
        let armor = if colored { bars::armor_points(inputs.armor, s.toughness, s.protection) } else { inputs.armor };
        let (old, blink) =
            s.trail.update(inputs.health.ceil() as i32, i64::from(inputs.tick), inputs.millis, inputs.damage_cooldown);
        s.frame = Some(Frame { inputs: Inputs::new(inputs), armor, old, blink });
    });
}

/// Si la vida pasa de una barra.
fn takes_over(host: &dyn ClientHost, i: &Inputs) -> bool {
    let full = FULL as f32;
    (i.max_health > full || i.health > full || i.absorption > full) && on(host, "health")
}

/// Antes de la capa del juego: `true` si se ha pintado entera aquí y hay que ocultarla.
pub fn before(host: &dyn ClientHost, draw: &mut dyn DrawContext) -> bool {
    let Some(frame) = with(|s| s.frame.clone()) else { return false };
    if !takes_over(host, &frame.inputs) {
        return false;
    }
    let mut out = Vec::new();
    let [w, h] = size(draw);
    rows(&frame, w, h, &mut out);
    paint(draw, &out);
    with(|s| s.frame = None);
    true
}

/// Después de la capa del juego: la armadura de colores encima de la suya.
pub fn after(draw: &mut dyn DrawContext) {
    let Some(frame) = with(|s| s.frame.take()) else { return };
    if frame.armor == frame.inputs.armor {
        return;
    }
    let mut out = Vec::new();
    let [w, h] = size(draw);
    let hearts = frame.inputs.max_health.max(frame.old.max(frame.inputs.health.ceil() as i32) as f32);
    let rows = ((hearts + frame.inputs.absorption.ceil()) / FULL as f32).ceil() as i32;
    let row_height = (12 - rows).max(3);
    armor(frame.armor, w / 2 - 91, h - 39 - (rows - 1) * row_height - 10, &mut out);
    paint(draw, &out);
}

fn size(draw: &dyn DrawContext) -> [i32; 2] {
    draw.size().map(|v| v as i32)
}

fn paint(draw: &mut dyn DrawContext, icons: &[Icon]) {
    for icon in icons {
        let rect = [icon.x as f32, icon.y as f32, 9.0, 9.0];
        let clipped = icon.half && draw.push_clip([rect[0], rect[1], HALF_WIDTH as f32, 9.0]).is_ok();
        draw.gui_nine_slice(&icon.name, rect, icon.color);
        if clipped {
            let _ = draw.pop_clip();
        }
    }
}

fn sprite(name: impl Into<Cow<'static, str>>, x: i32, y: i32, half: bool, color: u32) -> Icon {
    Icon { name: name.into(), x, y, half, color }
}

fn armor(points: i32, left: i32, y: i32, out: &mut Vec<Icon>) {
    for slot in 0..10 {
        let x = left + slot * 8;
        let icons = bars::icons(points, slot);
        if icons == [None, None] {
            out.push(sprite("gui/sprites/hud/armor_empty", x, y, false, WHITE));
        }
        for icon in icons.into_iter().flatten() {
            out.push(match bars::armor_color(icon.lap) {
                None if icon.half => sprite("gui/sprites/hud/armor_half", x, y, false, WHITE),
                None => sprite("gui/sprites/hud/armor_full", x, y, false, WHITE),
                Some(color) => sprite("gui/sprites/hud/armor_full", x, y, icon.half, color),
            });
        }
    }
}

/// Los nombres de los corazones del juego: `poisoned_`, `withered_`, `frozen_`, `absorbing_`…
fn heart(prefix: &str, hardcore: bool, half: bool) -> String {
    let hardcore = if hardcore { "hardcore_" } else { "" };
    format!("gui/sprites/hud/heart/{prefix}{hardcore}{}", if half { "half" } else { "full" })
}

fn hearts(points: i32, slot: i32, x: i32, y: i32, prefix: &str, hardcore: bool, light: bool, out: &mut Vec<Icon>) {
    // Envenenado, marchito o congelado se tiene que notar: gana su color al de la vuelta.
    let status = !prefix.is_empty() && prefix != "absorbing_";
    for icon in bars::icons(points, slot).into_iter().flatten() {
        match bars::health_color(icon.lap).filter(|_| !status) {
            None => out.push(sprite(heart(prefix, hardcore, icon.half), x, y, false, WHITE)),
            Some(color) => {
                let color = if light { lighter(color) } else { color };
                out.push(sprite(HEART, x, y, icon.half, color));
            }
        }
    }
}

/// A medio camino del blanco: el parpadeo de un golpe.
fn lighter(color: u32) -> u32 {
    0xFF00_0000 | ((color & 0x00FE_FEFE) >> 1) + 0x007F_7F7F
}

/// `Hud.extractPlayerHealth` con una sola fila de corazones (y otra de absorción).
fn rows(frame: &Frame, w: i32, h: i32, out: &mut Vec<Icon>) {
    let i = &frame.inputs;
    let (left, right, base) = (w / 2 - 91, w / 2 + 91, h - 39);
    let mut shake = Shake::new(i.tick);
    let (health, absorption) = (i.health.ceil() as i32, i.absorption.ceil() as i32);
    let absorption_row = i32::from(absorption > 0) * 10;
    if frame.armor > 0 {
        armor(frame.armor, left, base - absorption_row - 10, out);
    }
    let container = match (i.hardcore, frame.blink) {
        (false, false) => "gui/sprites/hud/heart/container",
        (false, true) => "gui/sprites/hud/heart/container_blinking",
        (true, false) => "gui/sprites/hud/heart/container_hardcore",
        (true, true) => "gui/sprites/hud/heart/container_hardcore_blinking",
    };
    for slot in (0..((absorption + 1) / 2).min(10)).rev() {
        let (x, y) = (left + slot * 8, base - absorption_row);
        out.push(sprite(container, x, y, false, WHITE));
        let prefix = if i.kind == "withered_" { "withered_" } else { "absorbing_" };
        hearts(absorption, slot, x, y, prefix, i.hardcore, false, out);
    }
    let containers = ((i.max_health.max(frame.old.max(health) as f32) / 2.0).ceil() as i32).min(10);
    let wave = if i.regeneration { i.tick % (i.max_health.min(FULL as f32) + 5.0).ceil() as i32 } else { -1 };
    for slot in (0..containers).rev() {
        let x = left + slot * 8;
        let mut y = base;
        if health + absorption <= 4 {
            y += shake.next(2);
        }
        if slot == wave {
            y -= 2;
        }
        out.push(sprite(container, x, y, false, WHITE));
        if frame.blink && frame.old > health {
            hearts(frame.old, slot, x, y, &i.kind, i.hardcore, true, out);
        }
        hearts(health, slot, x, y, &i.kind, i.hardcore, false, out);
    }
    let mut air_y = base - 10;
    if i.vehicle_hearts == 0 {
        food(i, right, base, &mut shake, out);
        air_y -= 10;
    }
    air(i, right, air_y, &mut shake, out);
}

fn food(i: &Inputs, right: i32, base: i32, shake: &mut Shake, out: &mut Vec<Icon>) {
    let hunger = if i.hunger { "_hunger" } else { "" };
    for slot in 0..10 {
        let mut y = base;
        if i.saturation <= 0.0 && i.tick % (i.food * 3 + 1) == 0 {
            y += shake.next(3) - 1;
        }
        let x = right - slot * 8 - 9;
        out.push(sprite(format!("gui/sprites/hud/food_empty{hunger}"), x, y, false, WHITE));
        match i.food - slot * 2 {
            ..=0 => {}
            1 => out.push(sprite(format!("gui/sprites/hud/food_half{hunger}"), x, y, false, WHITE)),
            _ => out.push(sprite(format!("gui/sprites/hud/food_full{hunger}"), x, y, false, WHITE)),
        }
    }
}

/// `Hud.extractAirBubbles`; el sonido lo sigue haciendo el juego.
fn air(i: &Inputs, right: i32, y: i32, shake: &mut Shake, out: &mut Vec<Icon>) {
    let max = i.max_air.max(1);
    let air = i.air.clamp(0, max);
    if !i.under_water && air >= max {
        return;
    }
    let y = y - ((i.vehicle_hearts + 9) / 10 - 1) * 10;
    let bubble = |offset: i32| (((air + offset) * 10) as f32 / max as f32).ceil() as i32;
    let (full, popping) = (bubble(-2), bubble(0));
    let empty = 10 - bubble(i32::from(air != 0 && i.under_water));
    for b in 1..=10 {
        let x = right - (b - 1) * 8 - 9;
        if b <= full {
            out.push(sprite("gui/sprites/hud/air", x, y, false, WHITE));
        } else if full != popping && b == popping && i.under_water {
            out.push(sprite("gui/sprites/hud/air_bursting", x, y, false, WHITE));
        } else if b > 10 - empty {
            let wobble = if empty == 10 && i.tick % 2 == 0 { shake.next(2) } else { 0 };
            out.push(sprite("gui/sprites/hud/air_empty", x, y + wobble, false, WHITE));
        }
    }
}
