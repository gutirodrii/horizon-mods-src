//! Equipment HUD: el equipo del jugador (casco, peto, pantalones, botas y las dos manos) siempre
//! a la vista, con su icono y su durabilidad.
//!
//! - `model`: lógica pura y con tests (desgaste, colores, qué se enseña, disposición, esquinas,
//!   qué pantallas lo ocultan).
//! - `hud`: lee el equipo del jugador, lee los ajustes y dibuja la capa del HUD.
//! - Ajustes en Opciones > Mods > Equipment HUD; la tecla para ocultarlo, en Controles.
mod hud;
mod model;

use mod_api::{
    self, ClientHost, ClientModifiers, ClientTickPreEvent, GuiLayerDrawEvent, Hooks,
    KeyConflictContext, KeyRegistration, RegisterGuiLayersEvent, Registrar, RegistrationContext,
    SettingSpec,
};

pub const MOD_ID: &str = "equipment_hud";

/// Claves de los ajustes (Opciones > Mods).
pub mod setting {
    pub const ENABLED: &str = "enabled";
    pub const CORNER: &str = "corner";
    pub const ORIENTATION: &str = "orientation";
    pub const MODE: &str = "mode";
    pub const SHOW_PERCENT: &str = "show_percent";
    pub const SHOW_EMPTY: &str = "show_empty";
    pub const SHOW_COUNTS: &str = "show_counts";
    pub const SCALE: &str = "scale";
    pub const OPACITY: &str = "opacity";
    pub const SPACING: &str = "spacing";
    pub const HIDE_INVENTORY: &str = "hide_inventory";
    pub const HIDE_MENUS: &str = "hide_menus";
    pub const HIDE_CHAT: &str = "hide_chat";
}

const CATEGORY_DISPLAY: &str = "equipment_hud.category.display";
const CATEGORY_LAYOUT: &str = "equipment_hud.category.layout";
const CATEGORY_HIDING: &str = "equipment_hud.category.hiding";

/// La tecla que oculta y vuelve a mostrar el HUD: (id, etiqueta, tecla por defecto).
const TOGGLE_KEY: (&str, &str, &str) = ("toggle", "equipment_hud.key.toggle", "key.keyboard.h");

/// Los ajustes de Opciones > Mods > Equipment HUD, cada uno con su grupo.
pub(crate) fn settings() -> Vec<(SettingSpec, &'static str)> {
    use setting::*;
    let d = model::Config::default();
    vec![
        (
            SettingSpec::toggle(ENABLED, "equipment_hud.setting.enabled", d.enabled)
                .tooltip("equipment_hud.setting.enabled.tooltip"),
            CATEGORY_DISPLAY,
        ),
        (
            SettingSpec::choice(
                MODE,
                "equipment_hud.setting.mode",
                [
                    "equipment_hud.mode.bar",
                    "equipment_hud.mode.percent",
                    "equipment_hud.mode.numbers",
                ],
                0,
            )
            .tooltip("equipment_hud.setting.mode.tooltip"),
            CATEGORY_DISPLAY,
        ),
        (
            SettingSpec::toggle(SHOW_PERCENT, "equipment_hud.setting.show_percent", d.show_percent)
                .tooltip("equipment_hud.setting.show_percent.tooltip"),
            CATEGORY_DISPLAY,
        ),
        (
            SettingSpec::toggle(SHOW_COUNTS, "equipment_hud.setting.show_counts", d.show_counts)
                .tooltip("equipment_hud.setting.show_counts.tooltip"),
            CATEGORY_DISPLAY,
        ),
        (
            SettingSpec::toggle(SHOW_EMPTY, "equipment_hud.setting.show_empty", d.show_empty)
                .tooltip("equipment_hud.setting.show_empty.tooltip"),
            CATEGORY_DISPLAY,
        ),
        (
            SettingSpec::choice(
                CORNER,
                "equipment_hud.setting.corner",
                [
                    "equipment_hud.corner.top_left",
                    "equipment_hud.corner.top_right",
                    "equipment_hud.corner.bottom_left",
                    "equipment_hud.corner.bottom_right",
                ],
                0,
            )
            .tooltip("equipment_hud.setting.corner.tooltip"),
            CATEGORY_LAYOUT,
        ),
        (
            SettingSpec::choice(
                ORIENTATION,
                "equipment_hud.setting.orientation",
                ["equipment_hud.orientation.vertical", "equipment_hud.orientation.horizontal"],
                0,
            )
            .tooltip("equipment_hud.setting.orientation.tooltip"),
            CATEGORY_LAYOUT,
        ),
        (
            SettingSpec::range(
                SCALE,
                "equipment_hud.setting.scale",
                50.0,
                200.0,
                5.0,
                (d.scale * 100.0).round() as f64,
            )
                .tooltip("equipment_hud.setting.scale.tooltip"),
            CATEGORY_LAYOUT,
        ),
        (
            SettingSpec::range(
                OPACITY,
                "equipment_hud.setting.opacity",
                10.0,
                100.0,
                5.0,
                (d.opacity * 100.0).round() as f64,
            )
            .tooltip("equipment_hud.setting.opacity.tooltip"),
            CATEGORY_LAYOUT,
        ),
        (
            SettingSpec::range(SPACING, "equipment_hud.setting.spacing", 0.0, 12.0, 1.0, d.spacing as f64)
                .tooltip("equipment_hud.setting.spacing.tooltip"),
            CATEGORY_LAYOUT,
        ),
        (
            SettingSpec::toggle(HIDE_INVENTORY, "equipment_hud.setting.hide_inventory", d.hide_in_inventory)
                .tooltip("equipment_hud.setting.hide_inventory.tooltip"),
            CATEGORY_HIDING,
        ),
        (
            SettingSpec::toggle(HIDE_MENUS, "equipment_hud.setting.hide_menus", d.hide_in_menus)
                .tooltip("equipment_hud.setting.hide_menus.tooltip"),
            CATEGORY_HIDING,
        ),
        (
            SettingSpec::toggle(HIDE_CHAT, "equipment_hud.setting.hide_chat", d.hide_in_chat)
                .tooltip("equipment_hud.setting.hide_chat.tooltip"),
            CATEGORY_HIDING,
        ),
    ]
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for (spec, category) in settings() {
            let key = spec.key.clone();
            if r.register_setting(spec).is_ok() {
                let _ = r.categorize_setting(&key, category);
            }
        }
        let (id, label, key) = TOGGLE_KEY;
        r.register_key_mapping(
            KeyRegistration::new(id, key)
                .label(label)
                .category("equipment_hud.category.keys")
                .context(KeyConflictContext::InGame)
                .modifiers(ClientModifiers::new(0)),
        );
    }

    fn register_gui_layers(&self, _: &RegistrationContext, event: &mut RegisterGuiLayersEvent<'_>) {
        hud::register_layers(event);
    }

    /// Cada tick: la tecla alterna entre ocultar y mostrar el HUD. El dibujo lee el equipo en cada
    /// fotograma, así que cambiar de herramienta, equipar, desgastar o reparar se ve al instante.
    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        while host.consume_click(MOD_ID, TOGGLE_KEY.0) {
            hud::toggle_hidden();
        }
    }

    fn gui_layer_draw(&self, host: &dyn ClientHost, event: &mut GuiLayerDrawEvent<'_>) {
        hud::draw_layer(host, event.layer, event.draw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_valid_and_unique() {
        let mut keys = std::collections::HashSet::new();
        for (spec, _) in settings() {
            spec.check().unwrap_or_else(|e| panic!("ajuste {:?} inválido: {e}", spec.key));
            assert!(keys.insert(spec.key.clone()), "clave repetida: {}", spec.key);
        }
    }

    #[test]
    fn every_setting_has_a_label_and_tooltip_in_both_languages() {
        for (name, text) in [
            ("en_us", include_str!("../assets/equipment_hud/lang/en_us.json")),
            ("es_es", include_str!("../assets/equipment_hud/lang/es_es.json")),
        ] {
            let lang: std::collections::HashMap<String, String> =
                parse_lang(text).unwrap_or_else(|| panic!("{name}.json no es válido"));
            for (spec, category) in settings() {
                assert!(lang.contains_key(&spec.label), "{name}: falta {}", spec.label);
                if let Some(tooltip) = &spec.tooltip {
                    assert!(lang.contains_key(tooltip), "{name}: falta {tooltip}");
                }
                assert!(lang.contains_key(category), "{name}: falta {category}");
                if let mod_api::SettingKind::Choice { options, .. } = &spec.kind {
                    for option in options {
                        assert!(lang.contains_key(option), "{name}: falta {option}");
                    }
                }
            }
            assert!(lang.contains_key(TOGGLE_KEY.1), "{name}: falta {}", TOGGLE_KEY.1);
            assert!(lang.contains_key("equipment_hud.category.keys"), "{name}: falta la categoría de teclas");
        }
    }

    #[test]
    fn defaults_in_settings_match_the_model_defaults() {
        let d = model::Config::default();
        for (spec, _) in settings() {
            match (spec.key.as_str(), &spec.kind) {
                (setting::SCALE, mod_api::SettingKind::Range { default, .. }) => {
                    assert_eq!(*default, (f64::from(d.scale) * 100.0).round())
                }
                (setting::OPACITY, mod_api::SettingKind::Range { default, .. }) => {
                    assert_eq!(*default, (f64::from(d.opacity) * 100.0).round())
                }
                (setting::SHOW_PERCENT, mod_api::SettingKind::Toggle { default }) => {
                    assert_eq!(*default, d.show_percent)
                }
                _ => {}
            }
        }
    }

    /// Un JSON plano de cadena a cadena, sin dependencias: lo justo para comprobar las claves.
    fn parse_lang(text: &str) -> Option<std::collections::HashMap<String, String>> {
        let mut map = std::collections::HashMap::new();
        for line in text.lines() {
            let line = line.trim().trim_end_matches(',');
            if line == "{" || line == "}" || line.is_empty() {
                continue;
            }
            let (key, value) = line.split_once("\":")?;
            let key = key.trim().strip_prefix('"')?;
            let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
            map.insert(key.to_string(), value.to_string());
        }
        Some(map)
    }
}
