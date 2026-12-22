//! Inventory Trash: una casilla de basura junto al inventario y los contenedores.
//!
//! - SUPR sobre una casilla con objeto manda la pila entera a la basura, sin pasar por el suelo.
//!   El cliente lo pide con un payload; el servidor lo apunta y lo hace en el siguiente tick,
//!   porque el juego no deja tocar el menú de un jugador mientras procesa su paquete.
//! - La basura guarda un solo objeto, recuperable con un clic (vuelve al cursor) hasta que otro
//!   ocupe su lugar; entonces el anterior se pierde.
//! - El contenido vive en el servidor, en los datos persistentes del jugador (se guarda con él y
//!   sobrevive a la muerte), y se manda al cliente con un payload para dibujarlo.
mod client;
mod logic;
mod server;
mod wire;

use mod_api::{self, Flow, Hooks, RegistrationContext, Registrar};

/// Canal de las peticiones del cliente al servidor.
pub(crate) const CHANNEL: &str = "inventory_trash:action";
/// Canal con el que el servidor cuenta al cliente qué hay en la basura.
const VIEW_CHANNEL: &str = "inventory_trash:view";

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let mut payloads = r.payload_handlers();
        let mut view = payloads.registrar("1");
        view.play_to_server_typed::<server::Action>(mod_api::PayloadId(CHANNEL.into()), server::handle);
        let token = view.play_to_client_typed::<server::View>(mod_api::PayloadId(VIEW_CHANNEL.into()), |value, _| {
            client::receive(value);
            Ok(())
        });
        let _ = server::VIEW.set(token);
    }

    /// Las peticiones de los jugadores se atienden aquí, fuera de su turno.
    fn server_tick(&self, host: &mut dyn mod_api::ServerHost, event: &mut mod_api::ServerTickEvent<'_>) {
        if matches!(event.phase, mod_api::ServerTickPhase::ServerTickStart { .. }) {
            server::run_queued(host);
        }
    }

    fn client_tick_pre(&self, host: &mut dyn mod_api::ClientHost, event: &mut mod_api::ClientTickPreEvent) {
        client::tick(host, event);
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        client::key_pressed(host, event)
    }

    fn container_mouse_input_pre(
        &self,
        host: &mut dyn mod_api::ClientHost,
        event: &mut mod_api::ContainerMouseInputPreEvent,
    ) -> Flow {
        client::container_mouse(host, event)
    }

    fn screen_render_background(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenRenderBackgroundEvent<'_>,
    ) {
        client::render_background(host, event);
    }

    fn screen_render_foreground(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenRenderForegroundEvent<'_>,
    ) {
        client::render_foreground(host, event);
    }

    fn screen_render_post(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
        client::render_post(host, event);
    }
}
