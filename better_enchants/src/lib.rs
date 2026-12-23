//! Better Enchants: encantamientos de nivel más alto y con más efecto, y en la descripción de cada
//! objeto lo que hacen de verdad.
//!
//! - `levels`: los niveles y los números de cada encantamiento (puro).
//! - `data`: los pone sobre los encantamientos del juego al cargar el mundo (puro).
//! - `server`: protección por encima del tope de vanilla y recargo del yunque.
//! - `client`: el yunque del cliente, y saber si el servidor tiene el mod.
//! - `tooltip`: las descripciones.
mod client;
mod data;
mod levels;
mod server;
mod tooltip;

use std::sync::OnceLock;

use mod_api::{
    self, AnvilUpdateEvent, ClientHost, ClientPlayerLoggingOutEvent, DataPackFilesEvent, Flow, Hooks, HostSide, Identifier,
    ItemTooltipEvent, LevelRandomHost, LivingDamagePreEvent, PackType, PayloadCodec, PayloadId,
    PlayerLoggedInEvent, RegistrationContext, Registrar, ServerHost,
    ServerTickEvent, ToClient,
};

/// «Este servidor usa los niveles de Better Enchants», a quien entra. El cliente no lo puede ver
/// solo: el juego no aplica en él los cambios de un datapack a los encantamientos que ya conoce.
#[derive(PayloadCodec, Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub version: i32,
}

static HELLO: OnceLock<ToClient<Hello>> = OnceLock::new();

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let mut payloads = r.payload_handlers();
        let mut view = payloads.registrar("1").optional();
        let hello = view.play_to_client_typed::<Hello>(PayloadId("better_enchants:hello".into()), |_, _| {
            client::set_active(true);
            Ok(())
        });
        let _ = HELLO.set(hello);
    }

    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        if let (Some(player), Some(token)) = (host.player(event.player), HELLO.get()) {
            let _ = token.send(host, player, &Hello { version: 1 });
        }
    }

    fn client_player_logging_out(&self, _: &mut dyn ClientHost, _: &mut ClientPlayerLoggingOutEvent) {
        client::set_active(false);
    }

    /// Al abrir un mundo y en cada `/reload`. Un datapack del mundo con el mismo encantamiento manda
    /// sobre esto.
    fn data_pack_files(&self, host: &mut dyn ServerHost, event: &mut DataPackFilesEvent<'_>) {
        for raised in levels::RAISED {
            let (id, key) = data::paths(raised);
            let source = Identifier::parse(&id).ok().and_then(|id| host.resource(PackType::ServerData, &id));
            match source.and_then(|source| data::raise(raised, &source)) {
                Some(file) => event.files.push((key, file)),
                None => eprintln!("better_enchants: {id} se queda como en el juego: no se pudo leer o ha cambiado de forma"),
            }
        }
    }

    fn server_tick(&self, host: &mut dyn ServerHost, _: &mut ServerTickEvent<'_>) {
        server::tick(host);
    }

    fn living_damage_pre(&self, level: &mut dyn LevelRandomHost, event: &mut LivingDamagePreEvent<'_>) {
        server::damage(level, event);
    }

    fn anvil_update(&self, side: HostSide, event: &mut AnvilUpdateEvent<'_>) -> Flow {
        if let HostSide::Client(host) = side {
            client::anvil(host, event);
        }
        if let Some(output) = event.update.output.as_mut() {
            server::anvil(output);
        }
        Flow::Continue
    }

    fn item_tooltip(&self, host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
        tooltip::edit(host, event);
    }
}
