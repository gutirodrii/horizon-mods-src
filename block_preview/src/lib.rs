//! Block Preview: una previsualización semitransparente del bloque que vas a colocar, en el sitio y
//! con la orientación con que Minecraft lo colocaría al hacer clic derecho.
//!
//! - `placement`: las reglas de colocación de vanilla (losas, escaleras, troncos, vallas, muros,
//!   puertas, camas, antorchas...), puras y con tests.
//! - `ghost`: convierte las caras con textura de un bloque en celdas de color translúcidas.
//! - `client`: lee el mundo, calcula el plan y lo dibuja; ajustes y la tecla que abre la pantalla.
//! - `gui`: la pantalla del mod, desde la que se controla todo (una sola tecla).
//! - `net`/`server`: en modo manual el cliente avisa al servidor y este orienta el bloque al colocarlo.
mod client;
mod geom;
mod ghost;
mod gui;
mod net;
mod placement;
mod server;

use mod_api::{
    self, ClientHost, ClientModifiers, ClientTickPreEvent, Flow, Hooks, KeyConflictContext,
    KeyRegistration, PayloadId, Registrar, RegistrationContext, RenderLevelStageEvent,
    ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenRenderPostEvent, ServerHost, ServerTickEvent,
    ServerTickPhase, SettingSpec,
};

#[derive(Default)]
struct Mod;

/// Los ajustes de Opciones > Mods > Block Preview.
pub(crate) fn settings() -> Vec<SettingSpec> {
    vec![
        SettingSpec::toggle("enabled", "block_preview.setting.enabled", true)
            .tooltip("block_preview.setting.enabled.tooltip"),
        SettingSpec::range(
            "opacity",
            "block_preview.setting.opacity",
            10.0,
            90.0,
            5.0,
            45.0,
        )
        .tooltip("block_preview.setting.opacity.tooltip"),
        SettingSpec::toggle("outline", "block_preview.setting.outline", true)
            .tooltip("block_preview.setting.outline.tooltip"),
        SettingSpec::toggle("manual", "block_preview.setting.manual", false)
            .tooltip("block_preview.setting.manual.tooltip"),
    ]
}

/// La única tecla del mod: abre la pantalla desde la que se controla todo: (id, etiqueta, tecla).
pub(crate) const KEYS: [(&str, &str, &str); 1] =
    [("menu", "block_preview.key.menu", "key.keyboard.b")];

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for spec in settings() {
            let _ = r.register_setting(spec);
        }
        for (id, label, key) in KEYS {
            r.register_key_mapping(
                KeyRegistration::new(id, key)
                    .label(label)
                    .category("block_preview.category")
                    .context(KeyConflictContext::InGame)
                    .modifiers(ClientModifiers::new(0)),
            );
        }
        // Opcional: contra un servidor sin el mod, la previsualización funciona igual y solo la
        // rotación manual no llega a la colocación definitiva.
        let mut payloads = r.payload_handlers();
        let mut view = payloads.registrar("1").optional();
        let manual = view.play_to_server_typed::<net::Manual>(
            PayloadId(net::MANUAL_CHANNEL.into()),
            server::handle,
        );
        let _ = net::MANUAL.set(manual);
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        client::tick(host);
    }

    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        client::render(host, event);
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        client::render_screen(host, event);
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        client::click(host, event)
    }

    fn screen_mouse_button_released_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonReleasedPreEvent<'_>,
    ) -> Flow {
        client::release(host, event)
    }

    fn screen_mouse_dragged_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        client::drag(host, event)
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        client::key(host, event)
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            server::run_queued(host);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::gui;

    #[test]
    fn settings_are_valid() {
        for spec in super::settings() {
            spec.check().expect("ajuste válido");
        }
    }

    #[test]
    fn settings_keys_are_unique() {
        let mut keys: Vec<String> = super::settings().into_iter().map(|s| s.key).collect();
        keys.sort();
        let n = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), n);
    }

    #[test]
    fn every_translation_exists_in_both_languages() {
        let mut needed: Vec<String> = vec!["block_preview.category".into()];
        for spec in super::settings() {
            needed.push(spec.label.clone());
            needed.extend(spec.tooltip.clone());
        }
        for (_, label, _) in super::KEYS {
            needed.push(label.to_owned());
        }
        for (key, _) in gui::TEXT_KEYS {
            needed.push(key.to_owned());
        }
        for prop in [
            "facing", "axis", "half", "type", "hinge", "face", "rotation",
        ] {
            needed.push(format!("block_preview.gui.prop.{prop}"));
        }
        for (name, lang) in [
            (
                "en_us",
                include_str!("../assets/block_preview/lang/en_us.json"),
            ),
            (
                "es_es",
                include_str!("../assets/block_preview/lang/es_es.json"),
            ),
        ] {
            let parsed = parse_flat_json(lang);
            for key in &needed {
                assert!(parsed.contains_key(key), "{name}: falta {key}");
            }
        }
    }

    /// Lector mínimo de un JSON plano `{"clave": "valor", ...}` (los ficheros de idioma).
    fn parse_flat_json(text: &str) -> std::collections::BTreeMap<String, String> {
        let mut out = std::collections::BTreeMap::new();
        for line in text.lines() {
            let line = line.trim().trim_end_matches(',');
            if let Some((k, v)) = line.split_once("\": \"") {
                out.insert(
                    k.trim_start_matches('"').to_owned(),
                    v.trim_end_matches('"').to_owned(),
                );
            }
        }
        out
    }
}
