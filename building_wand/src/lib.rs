//! Building Wand: una varita para construir líneas, paredes, suelos y cubos de una sola acción,
//! gastando el material del inventario. Ver ENCARGO.md.
//!
//! - `shape`: las formas (puras): de dos puntos y un modo salen las posiciones.
//! - `plan`: qué posiciones se rellenan, cuáles no y por qué, y los contadores (puro).
//! - `config`: los límites configurables (`config/building_wand.toml`).
//! - `world`: lee el mundo del juego para el plan.
//! - `net` / `server`: el cliente pide y el servidor valida, construye y gasta el material.
//! - `client` / `gui`: clics con la varita, previsualización fantasma, contadores y panel.
mod client;
mod config;
mod gui;
mod net;
mod plan;
mod server;
mod shape;
mod world;

use mod_api::{
    self, ClientHost, ClientModifiers, ClientTickPreEvent, ConfigKind, Flow, Hooks, HostSide,
    KeyConflictContext, KeyRegistration, PayloadId, Registrar, RegistrationContext,
    RenderLevelStageEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenRenderPostEvent,
};

pub const MOD_ID: &str = "building_wand";

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register_configs(&self, _: HostSide, event: &mut mod_api::RegisterConfigsEvent<'_>) {
        event.configs.push(
            mod_api::Config::new(MOD_ID, ConfigKind::Common, config::DEFAULT_TOML).file(config::FILE),
        );
    }

    fn config_loading(&self, _: HostSide, event: &mut mod_api::ConfigLoadingEvent<'_>) {
        if event.config.mod_id == MOD_ID && event.config.kind == ConfigKind::Common {
            config::set(&event.config.text);
        }
    }

    fn config_reloading(&self, _: HostSide, event: &mut mod_api::ConfigReloadingEvent<'_>) {
        if event.config.mod_id == MOD_ID && event.config.kind == ConfigKind::Common {
            config::set(&event.config.text);
        }
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for (id, label, key) in client::KEYS {
            r.register_key_mapping(
                KeyRegistration::new(id, key)
                    .label(label)
                    .category("building_wand.category")
                    .context(KeyConflictContext::InGame)
                    .modifiers(ClientModifiers::new(0)),
            );
        }
        let mut payloads = r.payload_handlers();
        let mut view = payloads.registrar("1");
        view.play_to_server_typed::<net::BuildRequest>(
            PayloadId(net::BUILD_CHANNEL.into()),
            server::handle,
        );
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        client::tick(host);
    }

    fn interaction_key_mapping_triggered(
        &self,
        host: &mut dyn ClientHost,
        event: &mut mod_api::InteractionKeyMappingTriggeredEvent,
    ) -> Flow {
        client::interaction(host, event)
    }

    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        client::render(host, event);
    }

    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
        client::hud(host, event);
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

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        client::key(host, event)
    }
}

#[cfg(test)]
mod tests {
    use crate::shape::Mode;

    /// Todas las claves `building_wand.*` que aparecen escritas en el código.
    fn keys_in_code() -> Vec<String> {
        let mut out = Vec::new();
        for src in [
            include_str!("lib.rs"),
            include_str!("client.rs"),
            include_str!("gui.rs"),
            include_str!("server.rs"),
        ] {
            for part in src.split('"').skip(1).step_by(2) {
                if part.starts_with("building_wand.") && !part.contains('{') && !part.ends_with('.') {
                    out.push(part.to_owned());
                }
            }
        }
        out
    }

    fn parse(text: &str) -> std::collections::BTreeMap<String, String> {
        let mut out = std::collections::BTreeMap::new();
        for line in text.lines() {
            let line = line.trim().trim_end_matches(',');
            if let Some((k, v)) = line.split_once("\": \"") {
                out.insert(k.trim_start_matches('"').to_owned(), v.trim_end_matches('"').to_owned());
            }
        }
        out
    }

    #[test]
    fn every_translation_exists_in_both_languages() {
        let mut needed = keys_in_code();
        for m in Mode::ALL {
            needed.push(format!("building_wand.mode.{}", m.key()));
        }
        for (_, label, _) in crate::client::KEYS {
            needed.push(label.to_owned());
        }
        needed.push("item.building_wand.building_wand".into());
        assert!(needed.len() > 30, "se encontraron las claves del código");
        for (name, text) in [
            ("en_us", include_str!("../assets/building_wand/lang/en_us.json")),
            ("es_es", include_str!("../assets/building_wand/lang/es_es.json")),
        ] {
            let lang = parse(text);
            for key in &needed {
                assert!(lang.contains_key(key), "{name}: falta {key}");
            }
        }
    }

    #[test]
    fn both_languages_have_the_same_keys() {
        let en = parse(include_str!("../assets/building_wand/lang/en_us.json"));
        let es = parse(include_str!("../assets/building_wand/lang/es_es.json"));
        let a: Vec<_> = en.keys().collect();
        let b: Vec<_> = es.keys().collect();
        assert_eq!(a, b);
    }

    #[test]
    fn the_item_data_matches_the_wand_id() {
        let item = include_str!("../data/building_wand/horizon/item/building_wand.json");
        assert!(item.contains("\"max_stack_size\": 1"));
        let recipe = include_str!("../data/building_wand/recipe/building_wand.json");
        assert!(recipe.contains(crate::server::WAND_ID));
        assert_eq!(crate::server::WAND_ID, format!("{}:building_wand", crate::MOD_ID));
    }

    #[test]
    fn the_texture_is_a_square_png() {
        let png = include_bytes!("../assets/building_wand/textures/item/building_wand.png");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
        let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
        assert_eq!(w, h);
        assert!(w == 16 || w == 32);
    }
}
