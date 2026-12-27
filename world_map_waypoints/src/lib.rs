//! World Map & Waypoints: mapa del mundo que se descubre explorando y marcadores propios.
//! Ver ENCARGO.md.
//!
//! - Explorar: `client` elige chunks, `scan` los lee y `blocks` sabe de qué color es cada bloque.
//! - Guardar: `region` es un trozo del mapa y su archivo (`lz` lo comprime), `atlas` lleva los de un
//!   mundo y `worker` es el hilo que lee, escribe y pinta.
//! - Enseñar: `paint` pinta teselas, `tiles` reparte las texturas, `view` es el zoom, `ui` la pantalla,
//!   `hud` la brújula y los marcadores en el mundo.
//! - Los marcadores (`waypoints`) viven en el cliente, por mundo; `session` decide qué mundo es.
//! - El servidor, si tiene el mod, dice qué mundo es y qué estructuras ha visto el jugador (`server`, `net`,
//!   `structures`). Sin él, el resto funciona igual, y un servidor con el mod deja entrar a quien no lo tiene.
//! - Nada en el mod teletransporta.
pub mod atlas;
pub mod blocks;
mod client;
pub mod colors;
pub mod hud;
pub mod i18n;
pub mod lz;
pub mod net;
pub mod paint;
pub mod region;
pub mod scan;
mod server;
pub mod session;
pub mod structures;
pub mod tiles;
pub mod ui;
pub mod view;
pub mod waypoints;
pub mod worker;

use mod_api::{
    self, ClientHost, Flow, Hooks, IPayloadContext, KeyConflictContext, KeyRegistration, Registrar, RegistrationContext,
    ServerHost, SettingSpec,
};
use net::{AskWorldMsg, HelloMsg, StructuresMsg, WorldMsg, CH_ASK_WORLD, CH_HELLO, CH_STRUCTURES, CH_WORLD};

pub const MOD_ID: &str = "world_map_waypoints";
/// Id de la tecla que abre el mapa, dentro del mod.
pub const KEY_OPEN: &str = "open";
const DEFAULT_KEY: &str = "key.keyboard.m";
/// La que apunta un marcador donde se está.
pub const KEY_MARK: &str = "mark";
const DEFAULT_MARK: &str = "key.keyboard.n";

fn handle_hello(msg: HelloMsg, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?;
    server::hello(player, msg.radius.0);
    Ok(())
}

fn handle_ask(_: AskWorldMsg, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    server::ask_world(cx.player().map_err(|e| format!("{e:?}"))?);
    Ok(())
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, cx: &RegistrationContext) {
        r.register_key_mapping(
            KeyRegistration::new(KEY_OPEN, DEFAULT_KEY).label("key.world_map_waypoints.open").context(KeyConflictContext::InGame),
        );
        r.register_key_mapping(
            KeyRegistration::new(KEY_MARK, DEFAULT_MARK).label("key.world_map_waypoints.mark").context(KeyConflictContext::InGame),
        );
        let text = |key: &str| format!("world_map_waypoints.{key}");
        let toggle = |key: &str| {
            SettingSpec::toggle(key, text(&format!("setting.{key}")), true).tooltip(text(&format!("setting.{key}.tooltip")))
        };
        // Waila ocupa el centro de arriba: con él, el HUD empieza a la derecha.
        let waila = cx.mods().iter().any(|m| m.namespaces().into_iter().any(|n| n == "waila"));
        let position = if waila { hud::Position::Right } else { hud::Position::Center };
        let settings = [
            SettingSpec::range(
                "explore_radius",
                text("setting.explore_radius"),
                f64::from(net::RADIUS_MIN),
                f64::from(net::RADIUS_MAX),
                1.0,
                f64::from(net::RADIUS_DEFAULT),
            )
            .tooltip(text("setting.explore_radius.tooltip")),
            toggle("hud"),
            toggle("hud_compass"),
            toggle("hud_world"),
            SettingSpec::choice(
                "hud_position",
                text("setting.hud_position"),
                hud::Position::KEYS.map(|k| text(&format!("hud_position.{k}"))),
                position as usize,
            )
            .tooltip(text("setting.hud_position.tooltip")),
            toggle("death_waypoints"),
            toggle("arrival"),
        ];
        for s in settings {
            if let Err(e) = r.register_setting(s) {
                eprintln!("[world_map_waypoints] ajuste no registrado: {e:?}");
            }
        }
        let mut payloads = r.payload_handlers();
        // Opcional: sin esto, con el mod puesto no se podría entrar en un servidor que no lo tenga.
        let mut view = payloads.registrar("1").optional();
        view.play_to_server_typed::<HelloMsg>(mod_api::PayloadId(CH_HELLO.into()), handle_hello);
        let token = view.play_to_client_typed::<StructuresMsg>(mod_api::PayloadId(CH_STRUCTURES.into()), |msg, _| {
            client::receive_structures(msg);
            Ok(())
        });
        let _ = server::STRUCTURES.set(token);
        view.play_to_server_typed::<AskWorldMsg>(mod_api::PayloadId(CH_ASK_WORLD.into()), handle_ask);
        let token = view.play_to_client_typed::<WorldMsg>(mod_api::PayloadId(CH_WORLD.into()), |msg, _| {
            client::receive_world(msg.id);
            Ok(())
        });
        let _ = server::WORLD.set(token);
    }

    // --- Servidor -------------------------------------------------------------------------

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut mod_api::ServerTickEvent<'_>) {
        if matches!(event.phase, mod_api::ServerTickPhase::ServerTickStart { .. }) {
            server::tick(host);
        }
    }

    fn server_stopped(&self, _: &mut dyn ServerHost, _: &mut mod_api::ServerStoppedEvent) {
        server::stopped();
    }

    // --- Cliente --------------------------------------------------------------------------

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut mod_api::ClientTickPostEvent) {
        client::tick(host);
    }

    fn client_player_logging_out(&self, host: &mut dyn ClientHost, _: &mut mod_api::ClientPlayerLoggingOutEvent) {
        client::logging_out(&*host);
    }

    fn client_stopping(&self, host: &mut dyn ClientHost, _: &mut mod_api::ClientStoppingEvent) {
        client::logging_out(&*host);
    }

    fn client_resources_reloaded(&self, _: &mut dyn ClientHost, _: &mut mod_api::ClientResourcesReloadedEvent) {
        client::resources_reloaded();
    }

    fn render_frame(&self, host: &dyn ClientHost, _: &mut mod_api::RenderFrameEvent) -> Flow {
        client::gui_only_frame(host)
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
        client::render(host, event);
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        client::mouse_pressed(host, event)
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        client::mouse_released(host, event)
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenMouseDraggedPreEvent<'_>) -> Flow {
        client::mouse_dragged(host, event)
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> Flow {
        client::scrolled(host, event)
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
        client::key_pressed(host, event)
    }

    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenCharTypedPreEvent<'_>) -> Flow {
        client::char_typed(host, event)
    }

    /// Brújula, destino y marcadores en el mundo.
    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
        client::hud(host, event);
    }
}
