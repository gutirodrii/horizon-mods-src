//! Durability Alerts: avisa en pantalla (y con un sonido discreto, si quieres) cuando algo de lo
//! que llevas puesto o en las manos está a punto de romperse.
//!
//! - `logic`: categorías, umbrales y antispam (puro, con tests).
//! - `notify`: la cola de notificaciones, su opacidad y su estilo (puro, con tests).
//! - Este archivo: los hooks (revisión cada pocos ticks, dibujado en el HUD) y los ajustes.
use std::sync::Mutex;
use std::time::Instant;

use mod_api::{
    ClientHost, ClientTickPostEvent, Corner, EquipmentSlot, Hooks, ItemStack, Registrar,
    RegistrationContext, RenderGuiPostEvent, SettingSpec, SoundPlay, Text,
};

mod logic;
mod notify;

use logic::{ARMOR_SLOTS, Category, Config, Level, Reading, SLOT_COUNT, Tracker, classify};
use notify::{Notice, Queue};

/// Id del mod: su carpeta de ajustes.
pub const ID: &str = "durability_alerts";
/// Los huecos que se vigilan, en el orden de `logic::SLOT_NAMES`.
const SLOTS: [EquipmentSlot; SLOT_COUNT] = [
    EquipmentSlot::MainHand,
    EquipmentSlot::OffHand,
    EquipmentSlot::Head,
    EquipmentSlot::Chest,
    EquipmentSlot::Legs,
    EquipmentSlot::Feet,
];
/// Cada cuántos ticks se revisan los huecos (cada 4 son 5 revisiones por segundo).
const SCAN_EVERY: u32 = 4;
/// Las esquinas, en el orden de las opciones del ajuste `position`.
const CORNERS: [(Corner, &str); 4] = [
    (Corner::TopLeft, "top_left"),
    (Corner::TopRight, "top_right"),
    (Corner::BottomLeft, "bottom_left"),
    (Corner::BottomRight, "bottom_right"),
];
const LINE_HEIGHT: f32 = 10.0;
const TEXT_GRAY: u32 = 0xFFC8_C8C8;
const TEXT_WHITE: u32 = 0xFFFF_FFFF;

/// Los ajustes de la página del mod en Options > Mods: (ajuste, encabezado).
pub fn settings() -> Vec<(SettingSpec, &'static str)> {
    const ALERTS: &str = "durability_alerts.category.alerts";
    const NOTICES: &str = "durability_alerts.category.notices";
    const SOUNDS: &str = "durability_alerts.category.sounds";
    const ITEMS: &str = "durability_alerts.category.items";
    let mut all = vec![
        (
            SettingSpec::toggle("preventive_enabled", "durability_alerts.setting.preventive_enabled", true)
                .tooltip("durability_alerts.setting.preventive_enabled.tooltip"),
            ALERTS,
        ),
        (
            SettingSpec::range("preventive_threshold", "durability_alerts.setting.preventive_threshold", 1.0, 99.0, 1.0, 20.0)
                .tooltip("durability_alerts.setting.preventive_threshold.tooltip"),
            ALERTS,
        ),
        (
            SettingSpec::toggle("critical_enabled", "durability_alerts.setting.critical_enabled", true)
                .tooltip("durability_alerts.setting.critical_enabled.tooltip"),
            ALERTS,
        ),
        (
            SettingSpec::range("critical_threshold", "durability_alerts.setting.critical_threshold", 1.0, 99.0, 1.0, 5.0)
                .tooltip("durability_alerts.setting.critical_threshold.tooltip"),
            ALERTS,
        ),
        (
            SettingSpec::toggle("visual", "durability_alerts.setting.visual", true)
                .tooltip("durability_alerts.setting.visual.tooltip"),
            NOTICES,
        ),
        (
            SettingSpec::choice(
                "position",
                "durability_alerts.setting.position",
                CORNERS.map(|(_, name)| format!("durability_alerts.corner.{name}")),
                1,
            )
            .tooltip("durability_alerts.setting.position.tooltip"),
            NOTICES,
        ),
        (
            SettingSpec::range("duration", "durability_alerts.setting.duration", 2.0, 15.0, 1.0, 6.0)
                .tooltip("durability_alerts.setting.duration.tooltip"),
            NOTICES,
        ),
        (
            SettingSpec::toggle("sound_preventive", "durability_alerts.setting.sound_preventive", true)
                .tooltip("durability_alerts.setting.sound_preventive.tooltip"),
            SOUNDS,
        ),
        (
            SettingSpec::toggle("sound_critical", "durability_alerts.setting.sound_critical", true)
                .tooltip("durability_alerts.setting.sound_critical.tooltip"),
            SOUNDS,
        ),
        (
            SettingSpec::range("volume", "durability_alerts.setting.volume", 0.0, 100.0, 5.0, 40.0)
                .tooltip("durability_alerts.setting.volume.tooltip"),
            SOUNDS,
        ),
    ];
    for category in Category::ALL {
        let key = category.setting_key();
        all.push((
            SettingSpec::toggle(key, format!("durability_alerts.setting.{key}"), true)
                .tooltip(format!("durability_alerts.setting.{key}.tooltip")),
            ITEMS,
        ));
    }
    all
}

/// Lo que los ajustes dicen ahora de las alertas.
fn read_config(host: &dyn ClientHost) -> Config {
    let flag = |key: &str, default: bool| host.setting_bool(key).unwrap_or(default);
    let number = |key: &str, default: f64| host.setting_f64(key).unwrap_or(default);
    let mut categories = [true; 6];
    for category in Category::ALL {
        categories[category.index()] = flag(category.setting_key(), true);
    }
    Config {
        preventive_on: flag("preventive_enabled", true),
        critical_on: flag("critical_enabled", true),
        preventive_pct: number("preventive_threshold", 20.0),
        critical_pct: number("critical_threshold", 5.0),
        categories,
    }
}

/// Número guardado en un componente (`minecraft:max_damage`).
fn tag_number(tag: &mod_api::Tag) -> Option<u32> {
    use mod_api::Tag;
    let n = match tag {
        Tag::Byte(v) => i64::from(*v),
        Tag::Short(v) => i64::from(*v),
        Tag::Int(v) => i64::from(*v),
        Tag::Long(v) => *v,
        _ => return None,
    };
    u32::try_from(n).ok()
}

fn has(patch: &mod_api::Compound, key: &str) -> bool {
    value(patch, key).is_some()
}

fn value<'a>(patch: &'a mod_api::Compound, key: &str) -> Option<&'a mod_api::Tag> {
    patch.iter().find(|(k, _)| k.to_string_lossy() == key).map(|(_, v)| v)
}

/// Durabilidad máxima de una pila (su propio componente si lo cambia, si no la del objeto);
/// `None` si no tiene durabilidad o es irrompible.
fn max_durability(host: &dyn ClientHost, stack: &ItemStack) -> Option<u32> {
    let patch = stack.components().map(|c| c.as_nbt());
    if let Some(patch) = patch {
        if has(patch, "!minecraft:max_damage") || has(patch, "minecraft:unbreakable") {
            return None;
        }
        if let Some(max) = value(patch, "minecraft:max_damage").and_then(tag_number) {
            return (max > 0).then_some(max);
        }
    }
    host.max_damage(stack.item()).filter(|max| *max > 0)
}

/// Lo que se ve de la pila de un hueco; `None` si no tiene durabilidad.
fn read_stack(host: &dyn ClientHost, stack: &ItemStack) -> Option<Reading> {
    let max = max_durability(host, stack)?;
    let item = stack.item().id(host);
    if item.is_empty() {
        return None;
    }
    Some(Reading { item, max, remaining: max.saturating_sub(stack.damage()) })
}

/// Un texto traducido del mod, con la traducción del juego o, si falla, el texto de respaldo.
fn translated(host: &dyn ClientHost, key: &str, args: &[&str], fallback: String) -> String {
    let text = Text::translate(key, args.iter().map(|a| Text::literal(*a)).collect());
    host.text_string(&text).unwrap_or(fallback)
}

/// La notificación de una alerta que acaba de saltar.
fn make_notice(host: &dyn ClientHost, stack: &ItemStack, reading: &Reading, level: Level) -> Notice<ItemStack> {
    let name = host.hover_name(stack);
    let pct = reading.percent_shown().to_string();
    let (title_key, title_fallback) = match level {
        Level::Preventive => ("durability_alerts.alert.preventive", "Preventive alert"),
        Level::Critical => ("durability_alerts.alert.critical", "Critical alert!"),
    };
    Notice {
        stack: stack.clone(),
        level,
        title: translated(host, title_key, &[], title_fallback.to_owned()),
        headline: translated(
            host,
            "durability_alerts.alert.headline",
            &[&name, &pct],
            format!("{name} at {pct}% durability!"),
        ),
        detail: translated(
            host,
            "durability_alerts.alert.detail",
            &[&reading.remaining.to_string(), &reading.max.to_string()],
            format!("{} / {} uses left", reading.remaining, reading.max),
        ),
    }
}

/// Los sonidos de cada alerta: discretos, en el canal de interfaz y a un volumen que parte del
/// ajuste. La crítica son dos notas suaves; la preventiva, una.
fn play_alert_sound(host: &dyn ClientHost, level: Level) {
    let volume = host.setting_f64("volume").unwrap_or(40.0).clamp(0.0, 100.0) as f32 / 100.0;
    if volume <= 0.0 {
        return;
    }
    match level {
        Level::Preventive => {
            let sound = SoundPlay::ui("minecraft:block.note_block.chime").with_volume(0.5 * volume);
            host.play_local_sound(&sound, 0);
        }
        Level::Critical => {
            let first = SoundPlay::ui("minecraft:block.note_block.bell").with_volume(0.6 * volume);
            let second = SoundPlay::ui("minecraft:block.note_block.bell")
                .with_volume(0.6 * volume)
                .with_pitch(0.75);
            host.play_local_sound(&first, 0);
            host.play_local_sound(&second, 5);
        }
    }
}

struct State {
    tracker: Tracker,
    queue: Queue<ItemStack>,
    ticks: u32,
    /// Reloj de las notificaciones.
    start: Instant,
}

impl Default for State {
    fn default() -> Self {
        Self { tracker: Tracker::default(), queue: Queue::default(), ticks: 0, start: Instant::now() }
    }
}

#[derive(Default)]
struct Mod {
    // Nunca se mantiene cogido durante una llamada al host: una llamada al host puede disparar
    // otro hook de este mismo mod.
    state: Mutex<State>,
}

impl Mod {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Mira los huecos y devuelve las alertas que acaban de saltar con su pila y lectura.
    fn scan(&self, host: &dyn ClientHost, living: mod_api::LivingRef, config: &Config) -> Vec<(ItemStack, Reading, Level)> {
        // Primero se lee todo del host, sin tener el estado cogido.
        let mut seen: Vec<(Option<(ItemStack, Reading)>, bool)> = Vec::with_capacity(SLOT_COUNT);
        for (i, slot) in SLOTS.iter().enumerate() {
            let in_armor = ARMOR_SLOTS.contains(&i);
            let found = living.equipment(host, *slot).and_then(|stack| {
                let reading = read_stack(host, &stack)?;
                let category = classify(&reading.item, in_armor);
                config.category_on(category).then_some((stack, reading))
            });
            seen.push((found, in_armor));
        }
        let mut state = self.state();
        let mut fired = Vec::new();
        for (i, (found, _)) in seen.into_iter().enumerate() {
            let reading = found.as_ref().map(|(_, r)| r.clone());
            if let Some(level) = state.tracker.observe(i, reading, config)
                && let Some((stack, reading)) = found
            {
                fired.push((stack, reading, level));
            }
        }
        fired
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for (setting, heading) in settings() {
            let key = setting.key.clone();
            // Solo falla un ajuste mal formado, y los tests comprueban todos.
            if r.register_setting(setting).is_ok() {
                let _ = r.categorize_setting(&key, heading);
            }
        }
    }

    /// Cada pocos ticks: mira lo que llevas y deja avisos nuevos en la cola.
    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let host: &dyn ClientHost = &*host;
        if !host.on(ID) {
            return;
        }
        let Some(player) = host.local_player() else {
            // Fuera de un mundo: se olvida todo, para que al volver cada objeto gastado avise.
            let mut state = self.state();
            state.tracker.clear();
            state.queue.clear();
            state.ticks = 0;
            return;
        };
        {
            let mut state = self.state();
            state.ticks = state.ticks.wrapping_add(1);
            if state.ticks % SCAN_EVERY != 1 {
                return;
            }
        }
        let Some(living) = host.living(player.entity()) else { return };
        let config = read_config(host);
        let fired = self.scan(host, living, &config);
        if fired.is_empty() {
            return;
        }
        let visual = host.setting_bool("visual").unwrap_or(true);
        let sound_on = |level: Level| match level {
            Level::Preventive => host.setting_bool("sound_preventive").unwrap_or(true),
            Level::Critical => host.setting_bool("sound_critical").unwrap_or(true),
        };
        let notices: Vec<_> = fired
            .iter()
            .filter(|_| visual)
            .map(|(stack, reading, level)| make_notice(host, stack, reading, *level))
            .collect();
        if !notices.is_empty() {
            let mut state = self.state();
            for notice in notices {
                state.queue.push(notice);
            }
        }
        // Un solo sonido de cada tipo por revisión, aunque salten varias alertas a la vez.
        for level in [Level::Preventive, Level::Critical] {
            if fired.iter().any(|(_, _, l)| *l == level) && sound_on(level) {
                play_alert_sound(host, level);
            }
        }
    }

    /// Dibuja las notificaciones en la esquina elegida.
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        let (now, shown) = {
            let mut state = self.state();
            if state.queue.is_empty() {
                return;
            }
            let now = state.start.elapsed().as_secs_f64();
            let duration = host.setting_f64("duration").unwrap_or(6.0).clamp(1.0, 60.0);
            let shown = state.queue.advance(now, duration).to_vec();
            (now, (shown, duration))
        };
        let (shown, duration) = shown;
        let corner = CORNERS[host
            .setting_choice("position")
            .map_or(1, |i| i as usize)
            .min(CORNERS.len() - 1)]
        .0;
        let draw = &mut *event.draw;
        for item in &shown {
            let age = now - item.since;
            let alpha = notify::fade(age, duration);
            if alpha <= 0.0 {
                continue;
            }
            let notice = &item.notice;
            let style = notify::style(notice.level);
            let widths = [
                draw.text_width(&notice.title),
                draw.text_width(&notice.headline),
                draw.text_width(&notice.detail),
            ];
            let [w, h] = notify::box_size(&style, widths, LINE_HEIGHT);
            let (x, y) = event.corners.place(corner, w, h);
            let accent_alpha = if style.pulses { alpha * notify::pulse(age) } else { alpha };
            let accent = notify::with_alpha(style.accent, accent_alpha);
            draw.fill([x, y, w, h], notify::with_alpha(style.background, alpha));
            let b = style.border;
            draw.fill([x, y, w, b], accent);
            draw.fill([x, y + h - b, w, b], accent);
            draw.fill([x, y + b, b, h - 2.0 * b], accent);
            draw.fill([x + w - b, y + b, b, h - 2.0 * b], accent);
            let icon_x = x + b + style.padding;
            if alpha > 0.35 {
                draw.item_stack(&notice.stack, [icon_x, y + (h - style.icon) / 2.0], style.icon);
            }
            let text_x = icon_x + style.icon + style.padding;
            let text_y = y + (h - (LINE_HEIGHT * 3.0 + 2.0)) / 2.0;
            draw.text(&notice.title, [text_x, text_y], notify::with_alpha(style.title_color, alpha), true);
            draw.text(&notice.headline, [text_x, text_y + LINE_HEIGHT], notify::with_alpha(TEXT_WHITE, alpha), true);
            draw.text(&notice.detail, [text_x, text_y + 2.0 * LINE_HEIGHT + 2.0], notify::with_alpha(TEXT_GRAY, alpha), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_is_one_the_game_takes() {
        let all = settings();
        for (setting, heading) in &all {
            assert_eq!(setting.check(), Ok(()), "{}", setting.key);
            assert!(!heading.is_empty());
        }
        let mut keys: Vec<_> = all.iter().map(|(s, _)| s.key.clone()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), all.len(), "a key is registered twice");
    }

    #[test]
    fn the_defaults_are_the_ones_of_the_brief() {
        use mod_api::SettingValue::{Choice, Range, Toggle};
        let all = settings();
        let default = |key: &str| all.iter().find(|(s, _)| s.key == key).unwrap().0.read(None);
        assert_eq!(default("preventive_threshold"), Range(20.0));
        assert_eq!(default("critical_threshold"), Range(5.0));
        assert_eq!(default("preventive_enabled"), Toggle(true));
        assert_eq!(default("critical_enabled"), Toggle(true));
        assert_eq!(default("visual"), Toggle(true));
        assert_eq!(default("sound_preventive"), Toggle(true));
        assert_eq!(default("sound_critical"), Toggle(true));
        assert_eq!(default("position"), Choice(1));
        for category in Category::ALL {
            assert_eq!(default(category.setting_key()), Toggle(true));
        }
        // Los umbrales por defecto de `Config` son los de los ajustes.
        let config = Config::default();
        assert_eq!((config.preventive_pct, config.critical_pct), (20.0, 5.0));
    }

    #[test]
    fn the_sliders_cover_a_useful_range() {
        use mod_api::SettingKind::Range;
        for (setting, _) in settings() {
            if let Range { min, max, default, .. } = setting.kind {
                assert!(min <= default && default <= max, "{}", setting.key);
            }
        }
    }

    /// Todas las claves de traducción que usa el mod, en los dos idiomas.
    fn translation_keys() -> Vec<String> {
        let mut keys: Vec<String> = [
            "alert.preventive",
            "alert.critical",
            "alert.headline",
            "alert.detail",
            "category.alerts",
            "category.notices",
            "category.sounds",
            "category.items",
        ]
        .iter()
        .map(|k| format!("{ID}.{k}"))
        .collect();
        for (setting, heading) in settings() {
            keys.push(setting.label.clone());
            keys.extend(setting.tooltip.clone());
            if let mod_api::SettingKind::Choice { options, .. } = &setting.kind {
                keys.extend(options.iter().cloned());
            }
            keys.push(heading.to_owned());
        }
        keys.sort();
        keys.dedup();
        keys
    }

    #[test]
    fn every_translation_key_exists_in_both_languages() {
        let files = [
            ("en_us", include_str!("../assets/durability_alerts/lang/en_us.json")),
            ("es_es", include_str!("../assets/durability_alerts/lang/es_es.json")),
        ];
        for (lang, text) in files {
            for key in translation_keys() {
                assert!(text.contains(&format!("\"{key}\":")), "{lang} lacks {key}");
            }
        }
    }

    #[test]
    fn the_language_files_are_balanced_and_agree() {
        let en = include_str!("../assets/durability_alerts/lang/en_us.json");
        let es = include_str!("../assets/durability_alerts/lang/es_es.json");
        let keys = |t: &str| -> Vec<String> {
            t.lines()
                .filter_map(|l| l.trim().strip_prefix('"')?.split("\":").next().map(str::to_owned))
                .collect()
        };
        assert_eq!(keys(en), keys(es), "the two files hold the same keys in the same order");
        for text in [en, es] {
            assert!(text.trim_start().starts_with('{') && text.trim_end().ends_with('}'));
        }
    }

    #[test]
    fn the_headline_takes_the_name_and_the_percent_in_order() {
        for text in [
            include_str!("../assets/durability_alerts/lang/en_us.json"),
            include_str!("../assets/durability_alerts/lang/es_es.json"),
        ] {
            let line = text.lines().find(|l| l.contains("alert.headline")).unwrap();
            let (name, pct) = (line.find("%1$s"), line.find("%2$s"));
            assert!(name.is_some() && pct.is_some() && name < pct, "{line}");
        }
    }

    #[test]
    fn tag_numbers_read_every_integer_width() {
        use mod_api::Tag;
        assert_eq!(tag_number(&Tag::Int(250)), Some(250));
        assert_eq!(tag_number(&Tag::Short(7)), Some(7));
        assert_eq!(tag_number(&Tag::Byte(3)), Some(3));
        assert_eq!(tag_number(&Tag::Long(1 << 20)), Some(1 << 20));
        assert_eq!(tag_number(&Tag::Int(-1)), None);
        assert_eq!(tag_number(&Tag::End), None);
    }
}
