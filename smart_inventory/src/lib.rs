//! Smart Inventory: ordenar, Quick Stack, Restock y Deposit All para el inventario y los cofres.
//!
//! - `model`: la lógica pura (qué queda en cada casilla tras cada operación). Es lo que cubren los tests.
//! - `adapter`: del juego al modelo (tipos, límites por casilla, bloqueos).
//! - `server`: peticiones, transacciones, bloqueos/favoritos guardados con el jugador y deshacer.
//! - `client`/`ui`: botones, candados, tooltips y atajos.
//!
//! Atajos: Alt+clic en una casilla la bloquea; Ctrl+Alt+clic marca el objeto como favorito;
//! clic derecho en Ordenar cambia el criterio; Ctrl+Z deshace mientras no se haya tocado nada.
mod adapter;
mod client;
mod model;
mod server;
mod ui;
mod wire;

use mod_api::{self, Flow, Hooks, RegistrationContext, Registrar, SettingSpec};

/// Canal de las peticiones del cliente al servidor.
pub(crate) const CHANNEL: &str = "smart_inventory:action";
/// Canal con el que el servidor cuenta al cliente el estado.
const VIEW_CHANNEL: &str = "smart_inventory:view";

#[derive(Default)]
struct Mod;

fn settings() -> Vec<SettingSpec> {
    vec![
        SettingSpec::toggle(client::SETTING_HOTBAR, "smart_inventory.setting.hotbar_fixed", true)
            .tooltip("smart_inventory.setting.hotbar_fixed.tooltip"),
        SettingSpec::toggle(client::SETTING_FAVORITES, "smart_inventory.setting.favorites_fixed", true)
            .tooltip("smart_inventory.setting.favorites_fixed.tooltip"),
        SettingSpec::choice(
            client::SETTING_CRITERION,
            "smart_inventory.setting.sort_criterion",
            [
                "smart_inventory.criterion.category",
                "smart_inventory.criterion.name",
                "smart_inventory.criterion.type",
                "smart_inventory.criterion.count",
                "smart_inventory.criterion.durability",
            ],
            0,
        )
        .tooltip("smart_inventory.setting.sort_criterion.tooltip"),
    ]
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let mut payloads = r.payload_handlers();
        let mut view = payloads.registrar("1");
        view.play_to_server_typed::<wire::Action>(mod_api::PayloadId(CHANNEL.into()), server::handle);
        let token = view.play_to_client_typed::<wire::View>(mod_api::PayloadId(VIEW_CHANNEL.into()), |value, _| {
            client::receive(&value);
            Ok(())
        });
        let _ = server::VIEW.set(token);
        for setting in settings() {
            // Solo se rechaza un ajuste mal formado, y los tests comprueban todos.
            let _ = r.register_setting(setting);
        }
    }

    /// Las peticiones de los jugadores se atienden aquí, fuera de su turno.
    fn server_tick(&self, host: &mut dyn mod_api::ServerHost, event: &mut mod_api::ServerTickEvent<'_>) {
        if matches!(event.phase, mod_api::ServerTickPhase::ServerTickStart { .. }) {
            server::run_queued(host);
        }
    }

    /// Cerrar el menú confirma lo último que se hizo: ya no se puede deshacer.
    fn player_container_close(&self, _: &mut dyn mod_api::ServerHost, event: &mut mod_api::PlayerContainerCloseEvent<'_>) {
        server::forget_undo(event.player);
    }

    fn client_tick_pre(&self, host: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientTickPreEvent) {
        client::tick(host);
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

    fn screen_closing(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenClosingEvent<'_>) {
        client::closing(host, event);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_is_accepted_by_the_registrar() {
        let specs = settings();
        assert_eq!(specs.len(), 3);
        for spec in specs {
            assert_eq!(spec.check(), Ok(()), "{}", spec.key);
        }
    }

    #[test]
    fn criterion_setting_lists_every_criterion_in_order() {
        let spec = settings().into_iter().find(|s| s.key == client::SETTING_CRITERION).unwrap();
        let mod_api::SettingKind::Choice { options, default } = spec.kind else { panic!("no es una lista") };
        assert_eq!(options.len(), model::Criterion::ALL.len());
        assert_eq!(default, model::Criterion::Category.index() as usize);
    }
}
