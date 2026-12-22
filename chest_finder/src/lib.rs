//! Chest Finder: busca objetos en los cofres, cofres trampa, barriles y shulker boxes cercanos sin
//! abrirlos, y señala dónde está el que elijas. Ver ENCARGO.md.
//!
//! El servidor es el único que lee contenedores (solo en chunks ya cargados, sin modificar nada) y
//! manda una instantánea al cliente; el cliente la filtra, la agrupa y la dibuja.
mod client;
pub mod guide;
pub mod model;
pub mod scan;
pub mod search;
pub mod ui;

use mod_api::{
    self, Flow, Hooks, IPayloadContext, KeyConflictContext, KeyRegistration, PlayerRef, Registrar, RegistrationContext,
    ServerHost, SettingSpec,
};
use model::{RequestMsg, SnapshotMsg, RADIUS_DEFAULT, RADIUS_MAX, RADIUS_MIN};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const MOD_ID: &str = "chest_finder";
/// Id de la tecla que abre el buscador, dentro del mod.
pub const KEY_OPEN: &str = "open";
const DEFAULT_KEY: &str = "key.keyboard.g";
const CH_REQUEST: &str = "chest_finder:request";
const CH_SNAPSHOT: &str = "chest_finder:snapshot";
/// Tamaño máximo de una respuesta; muy por debajo del límite del juego para paquetes del servidor.
const MAX_REPLY_BYTES: usize = 600_000;
/// Un jugador no puede pedir un escaneo más a menudo que esto.
const MIN_SCAN_GAP: Duration = Duration::from_millis(400);

static SNAPSHOT: OnceLock<mod_api::ToClient<SnapshotMsg>> = OnceLock::new();
static LAST_SCAN: Mutex<Option<HashMap<PlayerRef, Instant>>> = Mutex::new(None);

/// ¿Puede este jugador escanear ahora? Registra el momento si puede.
fn allow_scan(player: PlayerRef, now: Instant) -> bool {
    let mut g = LAST_SCAN.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    match map.get(&player) {
        Some(last) if now.duration_since(*last) < MIN_SCAN_GAP => false,
        _ => {
            map.insert(player, now);
            true
        }
    }
}

/// El servidor atiende una petición: escanea los contenedores cargados cerca del jugador y responde.
fn handle_request(req: RequestMsg, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?;
    if !allow_scan(player, Instant::now()) {
        return Ok(());
    }
    let host: &mut dyn ServerHost = cx.server_host().map_err(|e| format!("{e:?}"))?;
    // El radio lo acota el servidor: un cliente modificado no puede pedir más de 64 bloques.
    let Some(mut snapshot) = scan::collect(host, player, req.radius.0) else { return Ok(()) };
    let msg = snapshot.to_wire_within(MAX_REPLY_BYTES);
    match SNAPSHOT.get() {
        Some(token) => token.reply(cx, &msg).map(drop).map_err(|e| format!("{e:?}")),
        None => Ok(()),
    }
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.register_key_mapping(
            KeyRegistration::new(KEY_OPEN, DEFAULT_KEY).label("key.chest_finder.open").context(KeyConflictContext::InGame),
        );
        let _ = r.register_setting(
            SettingSpec::range(
                "radius",
                "chest_finder.setting.radius",
                f64::from(RADIUS_MIN),
                f64::from(RADIUS_MAX),
                1.0,
                f64::from(RADIUS_DEFAULT),
            )
            .tooltip("chest_finder.setting.radius.tooltip"),
        );
        let mut payloads = r.payload_handlers();
        let mut view = payloads.registrar("1");
        view.play_to_server_typed::<RequestMsg>(mod_api::PayloadId(CH_REQUEST.into()), handle_request);
        let token = view.play_to_client_typed::<SnapshotMsg>(mod_api::PayloadId(CH_SNAPSHOT.into()), |value, _| {
            client::receive(value);
            Ok(())
        });
        let _ = SNAPSHOT.set(token);
    }

    fn client_tick_pre(&self, host: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientTickPreEvent) {
        client::tick(host);
    }

    fn client_level_load(&self, _: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientLevelLoadEvent<'_>) {
        client::level_changed();
    }

    fn screen_render_post(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
        client::render(host, event);
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        client::click(host, event)
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> Flow {
        client::scroll(host, event)
    }

    fn screen_key_pressed_pre(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
        client::key(host, event)
    }

    fn screen_char_typed_pre(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenCharTypedPreEvent<'_>) -> Flow {
        client::typed(host, event)
    }

    /// Indicador de dirección, distancia y coordenadas del contenedor señalado.
    fn gui_render_post(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
        client::hud(host, event);
    }

    /// Contorno pulsante del contenedor señalado.
    fn render_level_stage(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::RenderLevelStageEvent<'_>) {
        client::world(host, event);
    }

    fn server_stopped(&self, _: &mut dyn ServerHost, _: &mut mod_api::ServerStoppedEvent) {
        *LAST_SCAN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}
