//! custom_skin: tu skin desde un PNG local, visible para todos los jugadores con el mod.
//!
//! - Cliente: lee el PNG de `config/custom_skin.toml` y los ajustes (activar, modelo clásico/slim)
//!   de Opciones > Mods; dibuja la skin propia y la envía al servidor (`custom_skin:upload`).
//! - Servidor: guarda la skin de cada jugador y la reparte a todos (`custom_skin:skin`), también a
//!   quien entra después.
//! - Dibujo: un mixin en `Game::drawn_skin` (src/mixins/drawn_skin.rs, ver horizon-mod.toml)
//!   pregunta a [`drawn_skin`] por cada jugador y, si hay skin personalizada, la usa; otro en
//!   `Game::update_remote_skins` (src/mixins/upload_skins.rs) mete en el atlas las que falten.
use mod_api::{
    self, ClientHost, ClientTickPostEvent, Config, ConfigKind, ConfigLoadingEvent, ConfigReloadingEvent, Hooks,
    HostSide, IPayloadContext, PayloadId, PayloadSendError, PlayerLoggedInEvent, PlayerLoggedOutEvent,
    RegisterConfigsEvent, RegistrationContext, Registrar, ServerHost, SettingSpec, Text, ToClient, ToServer,
};
use std::sync::{Arc, OnceLock};

pub mod net;
pub mod png;
pub mod skin;
pub mod state;

use net::{Pixels, PlayerSkin, Upload};
use state::{Skin, Source, with_client, with_server};

pub const MOD_ID: &str = "custom_skin";
const CONFIG_FILE: &str = "custom_skin.toml";
const SETTING_ENABLED: &str = "enabled";
const SETTING_MODEL: &str = "model";
/// Ticks entre reintentos de envío y número máximo de intentos por cambio.
const RETRY_TICKS: u32 = 40;
const MAX_ATTEMPTS: u32 = 5;

static UPLOAD: OnceLock<ToServer<Upload>> = OnceLock::new();
static SKIN: OnceLock<ToClient<PlayerSkin>> = OnceLock::new();

/// Los ajustes de Opciones > Mods > custom_skin.
pub fn settings() -> [SettingSpec; 2] {
    [
        SettingSpec::toggle(SETTING_ENABLED, "custom_skin.setting.enabled", true)
            .tooltip("custom_skin.setting.enabled.tooltip"),
        SettingSpec::choice(
            SETTING_MODEL,
            "custom_skin.setting.model",
            ["custom_skin.setting.model.classic", "custom_skin.setting.model.slim"],
            0,
        )
        .tooltip("custom_skin.setting.model.tooltip"),
    ]
}

/// Lo que el mixin de dibujo necesita de una skin personalizada.
pub struct DrawnSkin {
    /// Nombre de la textura en el atlas de skins.
    pub location: String,
    /// 64×64 RGBA.
    pub rgba: Arc<[u8]>,
    /// Brazos de 3 píxeles.
    pub slim: bool,
}

/// Para el mixin: la skin personalizada del jugador `uuid` (`is_local`: es el de esta ventana).
pub fn drawn_skin(uuid: u128, is_local: bool) -> Option<DrawnSkin> {
    let skin = with_client(|c| c.skin_for(uuid, is_local))?;
    Some(DrawnSkin { location: skin.location(uuid), rgba: skin.rgba.clone(), slim: skin.slim })
}

/// Lee la configuración y el PNG que nombra.
pub fn load_source(config_text: &str) -> Source {
    match skin::parse_config_path(config_text) {
        Ok(None) => Source::NotConfigured,
        Ok(Some(path)) => match skin::load_file(std::path::Path::new(&path)) {
            Ok(rgba) => Source::Loaded(rgba.into()),
            Err(e) => Source::Failed(path, e),
        },
        Err(e) => Source::Failed(CONFIG_FILE.into(), e),
    }
}

fn apply_config(text: &str) {
    let source = load_source(text);
    with_client(|c| {
        c.source = source;
        c.warned = false;
    });
}

// ---- Red ---------------------------------------------------------------------------------

/// Servidor: un jugador manda su skin; se guarda y se reparte a todos.
fn on_upload(value: Upload, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let uuid = cx.player().map_err(|e| format!("{e:?}"))?.uuid();
    let host = cx.server_host().map_err(|e| format!("{e:?}"))?;
    let entry = value.pixels.map(|p| (Arc::<[u8]>::from(p.0), value.slim));
    let changed = with_server(|s| match &entry {
        Some(e) => s.skins.insert(uuid, e.clone()).as_ref() != Some(e),
        None => s.skins.remove(&uuid).is_some(),
    });
    if changed && let Some(token) = SKIN.get() {
        let pixels = entry.as_ref().map(|(rgba, _)| Pixels(rgba.to_vec()));
        let msg = PlayerSkin::new(uuid, pixels, entry.is_some_and(|(_, slim)| slim));
        let _ = token.send_to_all(host, &msg);
    }
    Ok(())
}

/// Cliente: el servidor dice la skin de un jugador.
fn on_player_skin(value: PlayerSkin, _: &mut dyn IPayloadContext) -> Result<(), String> {
    let uuid = value.uuid();
    with_client(|c| match value.pixels {
        Some(Pixels(rgba)) => {
            let same = c.others.get(&uuid).is_some_and(|s| *s.rgba == *rgba && s.slim == value.slim);
            if !same {
                c.others.insert(uuid, Skin::new(rgba, value.slim));
            }
        }
        None => {
            c.others.remove(&uuid);
        }
    });
    Ok(())
}

/// Cliente, cada tick: mantiene la skin propia al día y la envía cuando cambia.
fn client_tick(host: &mut dyn ClientHost) {
    if host.local_player().is_none() {
        with_client(|c| {
            if c.in_world {
                c.leave_world();
            }
        });
        return;
    }
    let enabled = host.setting_bool(SETTING_ENABLED).unwrap_or(true);
    let slim = host.setting_choice(SETTING_MODEL).unwrap_or(0) == 1;
    let (upload, warning) = with_client(|c| {
        c.in_world = true;
        c.refresh_own(enabled, slim);
        let warning = match (&c.source, enabled, c.warned) {
            (Source::Failed(path, error), true, false) => {
                c.warned = true;
                Some(format!("[custom_skin] No se pudo cargar la skin «{path}»: {error}"))
            }
            _ => None,
        };
        let upload = if c.retry_in > 0 {
            c.retry_in -= 1;
            None
        } else {
            c.pending_upload().map(|key| (key, c.own.clone()))
        };
        (upload, warning)
    });
    if let Some(warning) = warning {
        let _ = host.chat_line(Text::literal(warning));
    }
    let (Some((key, own)), Some(token)) = (upload, UPLOAD.get()) else {
        return;
    };
    let msg = Upload {
        pixels: own.as_ref().map(|s| Pixels(s.rgba.to_vec())),
        slim: own.as_ref().is_some_and(|s| s.slim),
    };
    let result = token.send(host, &msg);
    with_client(|c| match result {
        // Enviado, o el servidor no tiene el mod: la skin se sigue viendo en local.
        Ok(_) | Err(PayloadSendError::UnsupportedPeer(_)) => {
            c.sent = Some(key);
            c.attempts = 0;
        }
        Err(_) => {
            c.attempts += 1;
            if c.attempts >= MAX_ATTEMPTS {
                c.sent = Some(key);
                c.attempts = 0;
            } else {
                c.retry_in = RETRY_TICKS;
            }
        }
    });
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for setting in settings() {
            let _ = r.register_setting(setting);
        }
        let mut payloads = r.payload_handlers();
        let mut view = payloads.registrar("1").optional();
        let upload = view.play_to_server_typed::<Upload>(PayloadId(net::CH_UPLOAD.into()), on_upload);
        let _ = UPLOAD.set(upload);
        let skin = view.play_to_client_typed::<PlayerSkin>(PayloadId(net::CH_SKIN.into()), on_player_skin);
        let _ = SKIN.set(skin);
    }

    fn register_configs(&self, _: HostSide, event: &mut RegisterConfigsEvent<'_>) {
        event.configs.push(Config::new(MOD_ID, ConfigKind::Client, skin::CONFIG_DEFAULT).file(CONFIG_FILE));
    }

    fn config_loading(&self, _: HostSide, event: &mut ConfigLoadingEvent<'_>) {
        if event.config.mod_id == MOD_ID {
            apply_config(&event.config.text);
        }
    }

    fn config_reloading(&self, _: HostSide, event: &mut ConfigReloadingEvent<'_>) {
        if event.config.mod_id == MOD_ID {
            apply_config(&event.config.text);
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        client_tick(host);
    }

    /// Quien entra recibe las skins de los que ya estaban.
    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        let (Some(player), Some(token)) = (host.player(event.player), SKIN.get()) else {
            return;
        };
        let skins: Vec<_> = with_server(|s| s.skins.iter().map(|(u, e)| (*u, e.clone())).collect());
        for (uuid, (rgba, slim)) in skins {
            let _ = token.send(host, player, &PlayerSkin::new(uuid, Some(Pixels(rgba.to_vec())), slim));
        }
    }

    /// Quien sale deja de tener skin personalizada para los demás.
    fn player_logged_out(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        let uuid = event.player;
        if with_server(|s| s.skins.remove(&uuid).is_some())
            && let Some(token) = SKIN.get()
        {
            let _ = token.send_to_all(host, &PlayerSkin::new(uuid, None, false));
        }
    }
}

#[cfg(test)]
mod tests;
