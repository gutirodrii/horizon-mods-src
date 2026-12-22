//! Liftcraft: ascensores completos para Minecraft Horizon. Ver ENCARGO.md.
//!
//! - `model`, `queue`, `motion`, `machine`, `geometry`, `facing`, `screen`: lógica pura y comprobable.
//! - `server`: ascensores en marcha, vinculación, paneles y desplazamiento de la cabina.
//! - `client`: la interfaz del ascensor.
pub mod cabin;
pub mod config;
pub mod facing;
pub mod geometry;
pub mod machine;
pub mod model;
pub mod motion;
pub mod queue;
pub mod screen;

mod client;
mod flight;
mod server;
mod snapshot;

use mod_api::{
    self, BlockEntityPart, BlockKey, BlockPart, Hooks, HostSide, ItemKey, RegistrationContext, Registrar, ServerHost,
};
use std::sync::OnceLock;

pub const MOD_ID: &str = "liftcraft";
const CH_REQUEST: &str = "liftcraft:request";
const CH_VIEW: &str = "liftcraft:view";
/// Acción de la petición: solo sincronizar.
pub const ACTION_SYNC: i32 = 0;
/// Acción de la petición: enviar la cabina a la planta cuyo nivel es `floor`.
pub const ACTION_GO: i32 = 1;
/// Acción de la petición: renombrar la planta cuyo nivel es `floor` con `text`.
pub const ACTION_RENAME_FLOOR: i32 = 2;
/// Acción de la petición: renombrar el ascensor con `text`.
pub const ACTION_RENAME_LIFT: i32 = 3;

#[derive(Default)]
struct Mod;

/// Claves resueltas al registrar: comparar claves es más barato que comparar textos.
#[derive(Clone, Copy)]
pub(crate) struct Keys {
    pub core: BlockKey,
    pub platform: BlockKey,
    pub rail: BlockKey,
    pub glass: BlockKey,
    pub door: BlockKey,
    pub call_panel: BlockKey,
    pub selector: BlockKey,
    pub linker: ItemKey,
    pub air: [BlockKey; 3],
}

pub(crate) static KEYS: OnceLock<Keys> = OnceLock::new();
static VIEW_TOKEN: OnceLock<mod_api::ToClient<View>> = OnceLock::new();

/// Velocidad del ascensor en bloques por segundo.
pub(crate) fn config_speed() -> f64 {
    config::speed()
}

/// Petición de la interfaz al servidor.
#[derive(mod_api::PayloadCodec)]
pub struct Request {
    pub action: mod_api::VarInt,
    pub x: mod_api::VarInt,
    pub y: mod_api::VarInt,
    pub z: mod_api::VarInt,
    /// Identificador del ascensor, para encontrar su motor si ha cambiado de altura.
    pub id: String,
    /// Nivel (Y) de la planta pedida con `GO`.
    pub floor: mod_api::VarInt,
    /// Texto nuevo para las acciones de renombrar.
    pub text: String,
}

/// Una planta tal y como la ve la interfaz.
#[derive(Clone, mod_api::PayloadCodec)]
pub struct ViewFloor {
    pub name: String,
    pub y: mod_api::VarInt,
    /// La cabina está parada aquí.
    pub here: bool,
    /// Hacia aquí va la cabina o está en la cola.
    pub target: bool,
}

/// Lo que el servidor cuenta de un ascensor.
#[derive(Clone, mod_api::PayloadCodec)]
pub struct View {
    /// Abrir la pantalla (respuesta a un clic) o solo refrescarla.
    pub open: bool,
    /// `false`: el ascensor ya no es accesible y la pantalla debe cerrarse.
    pub valid: bool,
    pub name: String,
    pub id: String,
    pub x: mod_api::VarInt,
    pub y: mod_api::VarInt,
    pub z: mod_api::VarInt,
    /// `idle`, `up`, `down` o `blocked`.
    pub status: String,
    pub current_y: mod_api::VarInt,
    pub floors: Vec<ViewFloor>,
    pub queued: mod_api::VarInt,
    pub message: String,
    pub ok: bool,
}

impl View {
    pub fn closed() -> Self {
        Self {
            open: false,
            valid: false,
            name: String::new(),
            id: String::new(),
            x: mod_api::VarInt(0),
            y: mod_api::VarInt(0),
            z: mod_api::VarInt(0),
            status: String::new(),
            current_y: mod_api::VarInt(0),
            floors: Vec::new(),
            queued: mod_api::VarInt(0),
            message: String::new(),
            ok: false,
        }
    }
}

fn handle_request(req: Request, cx: &mut dyn mod_api::IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?;
    let host = cx.server_host().map_err(|e| format!("{e:?}"))?;
    let view = server::serve(host, player, &req).unwrap_or_else(View::closed);
    match VIEW_TOKEN.get() {
        Some(token) => token.reply(cx, &view).map(drop).map_err(|e| format!("{e:?}")),
        None => Ok(()),
    }
}

/// Envía una vista a un jugador (la respuesta al clic derecho no viene de una petición).
pub(crate) fn send_view(host: &mut dyn ServerHost, player: mod_api::PlayerRef, view: &View) {
    if let Some(token) = VIEW_TOKEN.get() {
        let _ = token.send(host, player, view);
    }
}

/// Hacia dónde mira (yaw) quien coloca el bloque. Un dispensador no tiene yaw: cuenta el de su cara,
/// y el norte si apunta arriba o abajo (`DirectionalPlaceContext.getHorizontalDirection`).
fn placer_yaw(source: &mod_api::PlacementSource) -> f32 {
    match source {
        mod_api::PlacementSource::Player { yaw, .. } => *yaw,
        mod_api::PlacementSource::Directional { direction } => match direction {
            mod_api::Direction::South => 0.0,
            mod_api::Direction::West => 90.0,
            mod_api::Direction::East => 270.0,
            _ => 180.0,
        },
        _ => 180.0,
    }
}

/// El panel de llamada y el panel interior se colocan mirando hacia quien los pone.
fn placement(host: &dyn mod_api::LevelHost, event: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
    let face = format!("{:?}", event.context.face).to_lowercase();
    let facing = facing::horizontal_face(&face).unwrap_or_else(|| facing::facing_toward_player(placer_yaw(&event.context.source)));
    host.state_with_property(event.state, "facing", facing).map(Some)
}

/// Motor del ascensor: bloque y entidad de bloque (una Part sirve a ambos).
struct Core;

#[mod_api::horizon_part]
impl BlockPart for Core {}

#[mod_api::horizon_part]
impl BlockEntityPart for Core {}

/// Panel de llamada: bloque y entidad de bloque con su vinculación.
struct CallPanel;

#[mod_api::horizon_part]
impl BlockPart for CallPanel {
    fn state_for_placement(&self, host: &dyn mod_api::LevelHost, event: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        placement(host, event)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for CallPanel {}

/// Panel de control interior (sin entidad de bloque: encuentra su motor por cercanía).
struct Selector;

#[mod_api::horizon_part]
impl BlockPart for Selector {
    fn state_for_placement(&self, host: &dyn mod_api::LevelHost, event: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        placement(host, event)
    }
}

/// Puerta corredera de ascensor: se abre y se cierra con la cabina.
struct Door;

#[mod_api::horizon_part]
impl BlockPart for Door {
    fn state_for_placement(&self, host: &dyn mod_api::LevelHost, event: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        placement(host, event)
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Clic derecho sobre un motor, un panel de llamada o un panel interior.
    fn right_click_block(&self, host: HostSide, event: &mut mod_api::RightClickBlockEvent<'_>) -> mod_api::Flow {
        server::on_right_click(host, event)
    }

    /// Los ascensores en marcha avanzan cada tick.
    fn server_tick(&self, host: &mut dyn ServerHost, _: &mut mod_api::ServerTickEvent<'_>) {
        server::tick(host);
    }

    fn server_stopped(&self, _: &mut dyn ServerHost, _: &mut mod_api::ServerStoppedEvent) {
        // Otro mundo en la misma partida no debe heredar colas ni selecciones.
        server::reset();
    }

    fn client_tick_pre(&self, host: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientTickPreEvent) {
        client::tick(host);
    }

    fn screen_render_post(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
        client::render(host, event);
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>,
    ) -> mod_api::Flow {
        client::click(host, event)
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenKeyPressedPreEvent<'_>,
    ) -> mod_api::Flow {
        client::key(host, event)
    }

    /// Nadie se baja de un asiento del ascensor mientras viaja.
    fn entity_mount(&self, _: &mut dyn ServerHost, event: &mut mod_api::EntityMountEvent<'_>) -> mod_api::Flow {
        flight::on_mount(event)
    }

    fn screen_char_typed_pre(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenCharTypedPreEvent<'_>,
    ) -> mod_api::Flow {
        client::typed(host, event)
    }

    /// El archivo de configuración del servidor (velocidad).
    fn register_configs(&self, _: HostSide, event: &mut mod_api::RegisterConfigsEvent<'_>) {
        event.configs.push(mod_api::Config::new(MOD_ID, mod_api::ConfigKind::Server, config::DEFAULT_TEXT));
    }

    fn config_loading(&self, _: HostSide, event: &mut mod_api::ConfigLoadingEvent<'_>) {
        if event.config.mod_id == MOD_ID && event.config.kind == mod_api::ConfigKind::Server {
            config::apply(&event.config.text);
        }
    }

    fn config_reloading(&self, _: HostSide, event: &mut mod_api::ConfigReloadingEvent<'_>) {
        if event.config.mod_id == MOD_ID && event.config.kind == mod_api::ConfigKind::Server {
            config::apply(&event.config.text);
        }
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let core = r.block_entity_type("elevator_core").blocks(&["elevator_core"]).build();
        // block_entity_part adjunta la Part también como parte del bloque.
        r.block_entity_part(&core, Core).expect("native block entity type");
        let panel = r.block_entity_type("call_panel").blocks(&["call_panel"]).build();
        r.block_entity_part(&panel, CallPanel).expect("native block entity type");
        let selector = r.block_key("liftcraft:floor_selector");
        r.block_part(selector, Selector);
        let door = r.block_key("liftcraft:elevator_door");
        r.block_part(door, Door);

        let _ = KEYS.set(Keys {
            core: r.block_key("liftcraft:elevator_core"),
            platform: r.block_key("liftcraft:elevator_platform"),
            rail: r.block_key("liftcraft:elevator_rail"),
            glass: r.block_key("liftcraft:elevator_glass"),
            door,
            call_panel: r.block_key("liftcraft:call_panel"),
            selector,
            linker: r.item_key(server::LINKER_ID),
            air: [r.block_key("minecraft:air"), r.block_key("minecraft:cave_air"), r.block_key("minecraft:void_air")],
        });
        let mut payloads = r.payload_handlers();
        let mut view = payloads.registrar("1");
        view.play_to_server_typed::<Request>(mod_api::PayloadId(CH_REQUEST.into()), handle_request);
        let token = view.play_to_client_typed::<View>(mod_api::PayloadId(CH_VIEW.into()), |value, _| {
            client::receive(value);
            Ok(())
        });
        let _ = VIEW_TOKEN.set(token);
    }
}
