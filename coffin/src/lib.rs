//! Coffin: al morir, las pertenencias van a un ataúd en el lugar de la muerte. Ver ENCARGO.md.
//!
//! - `model`: datos del ataúd y su formato NBT (puro).
//! - `placement`: dónde colocarlo (puro).
//! - `layout`: geometría de la pantalla (puro).
//! - `server`: muerte, apertura, recogida y protección.
//! - `client`: la pantalla del ataúd.
pub mod layout;
pub mod model;
pub mod placement;
pub mod room;
pub mod take;

mod client;
mod server;

use mod_api::{
    self, BlockEntityPart, BlockKey, Hooks, HostSide, RegistrationContext, Registrar, ServerHost,
};
use std::sync::OnceLock;

pub const MOD_ID: &str = "coffin";
pub const COFFIN_ID: &str = "coffin:coffin";
const CH_REQUEST: &str = "coffin:request";
const CH_VIEW: &str = "coffin:view";

/// Acciones de una petición de la pantalla.
pub const ACTION_SYNC: i32 = 0;
/// Coger el objeto `slot` (entero, o la mitad con `half`).
pub const ACTION_TAKE: i32 = 1;
/// Coger todo lo que quepa en el inventario.
pub const ACTION_TAKE_ALL: i32 = 2;

/// Bytes máximos de objetos en una página enviada al cliente (el límite de vanilla es 1 MiB).
pub const PAGE_BYTES: usize = 512 * 1024;

#[derive(Default)]
struct Mod;

/// Claves resueltas al registrar: comparar claves es más barato que comparar textos.
#[derive(Clone, Copy)]
pub(crate) struct Keys {
    pub coffin: BlockKey,
    pub air: [BlockKey; 3],
}

pub(crate) static KEYS: OnceLock<Keys> = OnceLock::new();
static VIEW_TOKEN: OnceLock<mod_api::ToClient<View>> = OnceLock::new();

/// Petición de la pantalla al servidor.
#[derive(mod_api::PayloadCodec)]
pub struct Request {
    pub action: mod_api::VarInt,
    pub x: mod_api::VarInt,
    pub y: mod_api::VarInt,
    pub z: mod_api::VarInt,
    /// Índice del primer objeto que muestra la pantalla.
    pub start: mod_api::VarInt,
    /// Objeto sobre el que se actúa (índice absoluto).
    pub slot: mod_api::VarInt,
    /// Solo la mitad del stack.
    pub half: bool,
}

/// Lo que el servidor cuenta de un ataúd: una página de objetos y el total.
#[derive(mod_api::PayloadCodec)]
pub struct View {
    /// Abrir la pantalla (respuesta al clic derecho) o solo refrescarla.
    pub open: bool,
    /// `false`: el ataúd ya no es accesible y la pantalla debe cerrarse.
    pub valid: bool,
    pub title: String,
    pub total: mod_api::VarInt,
    pub start: mod_api::VarInt,
    /// Objetos de la página como NBT de red (`ItemStack::to_nbt`).
    pub stacks: Vec<Vec<u8>>,
    pub message: String,
    pub ok: bool,
}

impl View {
    pub fn closed() -> Self {
        Self {
            open: false,
            valid: false,
            title: String::new(),
            total: mod_api::VarInt(0),
            start: mod_api::VarInt(0),
            stacks: Vec::new(),
            message: String::new(),
            ok: false,
        }
    }
}

/// Bloque y entidad de bloque del ataúd (una Part sirve a ambos).
pub(crate) struct Coffin;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Coffin {}

#[mod_api::horizon_part]
impl BlockEntityPart for Coffin {
    /// Los clientes solo saben de quién es y cuántos objetos hay: el contenido va por la pantalla,
    /// y solo a quien puede abrirla.
    fn block_entity_update_tag(&self, event: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<mod_api::Compound> {
        let mut out = mod_api::Compound::new();
        if let Some(meta) = model::read_meta(&event.entity.nbt) {
            out.insert("owner_name".into(), mod_api::Tag::String(meta.owner_name.as_str().into()));
        }
        out.insert("count".into(), mod_api::Tag::Int(model::item_count(&event.entity.nbt) as i32));
        Some(out)
    }

    /// El ataúd se retira del mundo: si guardaba objetos, se sueltan junto con el objeto de bloque.
    fn pre_remove_side_effects(&self, _: &mut dyn mod_api::LevelRandomHost, event: &mut mod_api::PreRemoveSideEffectsEvent<'_>) {
        server::on_remove([event.pos.x, event.pos.y, event.pos.z], &event.entity.nbt);
    }
}

fn handle_request(req: Request, cx: &mut dyn mod_api::IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?;
    let host = cx.server_host().map_err(|e| format!("{e:?}"))?;
    let view = server::serve(host, player, [req.x.0, req.y.0, req.z.0], &req).unwrap_or_else(View::closed);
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

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Muerte de un jugador: sus objetos van a un ataúd en vez de al suelo.
    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut mod_api::LivingDropsEvent<'_>) -> mod_api::Flow {
        server::on_drops(host, event);
        mod_api::Flow::Continue
    }

    /// Clic derecho sobre un ataúd: lo abre su dueño (o un operador).
    fn right_click_block(&self, host: HostSide, event: &mut mod_api::RightClickBlockEvent<'_>) -> mod_api::Flow {
        server::on_right_click(host, event)
    }

    /// Nadie que no sea su dueño (u operador) puede romperlo.
    fn break_block(&self, host: &mut dyn ServerHost, event: &mut mod_api::BreakBlockEvent<'_>) -> mod_api::Flow {
        server::on_break(host, event)
    }

    /// Suelta los objetos de los ataúdes que se retiraron (rotos, retirados por comando...).
    fn server_tick(&self, host: &mut dyn ServerHost, _: &mut mod_api::ServerTickEvent<'_>) {
        server::flush_orphans(host);
    }

    /// El fuego no lo quema.
    fn block_burn(&self, host: &dyn mod_api::LevelHost, event: &mut mod_api::BlockBurnEvent) -> mod_api::Flow {
        server::on_burn(host, event)
    }

    /// Ninguna explosión lo destruye.
    fn explosion_detonate(&self, host: &mut dyn ServerHost, event: &mut mod_api::ExplosionDetonateEvent<'_>) {
        server::on_explosion(host, event);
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

    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenMouseScrolledPreEvent<'_>,
    ) -> mod_api::Flow {
        client::scrolled(host, event)
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn mod_api::ClientHost,
        event: &mut mod_api::ScreenKeyPressedPreEvent<'_>,
    ) -> mod_api::Flow {
        client::key(host, event)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ty = r.block_entity_type("coffin").blocks(&["coffin"]).build();
        // block_entity_part adjunta Coffin también como parte del bloque.
        r.block_entity_part(&ty, Coffin).expect("native block entity type");
        let _ = KEYS.set(Keys {
            coffin: r.block_key(COFFIN_ID),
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
