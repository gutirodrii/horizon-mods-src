//! Estado del mod, compartido entre hooks y con el mixin de dibujo. Todo va tras `Mutex`: un mismo
//! proceso tiene el cliente (ventana) y el servidor integrado en hilos distintos.

use crate::skin::{self, SKIN_BYTES};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// Una skin preparada para el atlas del juego.
#[derive(Debug, PartialEq, Eq)]
pub struct Skin {
    pub rgba: Arc<[u8]>,
    pub slim: bool,
    pub fingerprint: u64,
}

impl Skin {
    pub fn new(rgba: Vec<u8>, slim: bool) -> Arc<Self> {
        debug_assert_eq!(rgba.len(), SKIN_BYTES);
        let fingerprint = skin::fingerprint(&rgba);
        Arc::new(Self { rgba: rgba.into(), slim, fingerprint })
    }

    /// Nombre de la textura en el atlas: cambia si cambian los píxeles, así una skin nueva nunca
    /// reutiliza el hueco de la anterior.
    pub fn location(&self, uuid: u128) -> String {
        format!("custom_skin/{uuid:032x}/{:016x}", self.fingerprint)
    }
}

/// Lo que se sabe del PNG configurado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Sin ruta en la configuración.
    NotConfigured,
    /// La skin del PNG, ya en 64×64.
    Loaded(Arc<[u8]>),
    /// La ruta y por qué no se pudo usar.
    Failed(String, String),
}

/// Estado del cliente (la ventana).
#[derive(Debug)]
pub struct Client {
    pub source: Source,
    /// La skin propia que se dibuja y se envía (`None`: desactivada o sin PNG válido).
    pub own: Option<Arc<Skin>>,
    /// Skins de los demás jugadores, según el servidor.
    pub others: HashMap<u128, Arc<Skin>>,
    /// Huella de lo último enviado al servidor en esta conexión (`Some(None)`: se envió «ninguna»).
    pub sent: Option<Option<(u64, bool)>>,
    /// Ticks hasta reintentar un envío fallido, e intentos hechos.
    pub retry_in: u32,
    pub attempts: u32,
    /// Ya se avisó en el chat del error de carga en este mundo.
    pub warned: bool,
    pub in_world: bool,
}

impl Default for Client {
    fn default() -> Self {
        Self {
            source: Source::NotConfigured,
            own: None,
            others: HashMap::new(),
            sent: None,
            retry_in: 0,
            attempts: 0,
            warned: false,
            in_world: false,
        }
    }
}

impl Client {
    /// Recalcula la skin propia a partir del PNG y los ajustes.
    pub fn refresh_own(&mut self, enabled: bool, slim: bool) {
        let wanted = match (&self.source, enabled) {
            (Source::Loaded(rgba), true) => Some((rgba.clone(), slim)),
            _ => None,
        };
        let same = match (&self.own, &wanted) {
            (Some(own), Some((rgba, slim))) => own.rgba == *rgba && own.slim == *slim,
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.own = wanted.map(|(rgba, slim)| Skin::new(rgba.to_vec(), slim));
        }
    }

    /// Lo que hay que mandar al servidor ahora, si difiere de lo ya enviado.
    pub fn pending_upload(&self) -> Option<Option<(u64, bool)>> {
        let now = self.own.as_ref().map(|s| (s.fingerprint, s.slim));
        (self.sent != Some(now)).then_some(now)
    }

    /// Fuera de un mundo: se olvida todo lo de la conexión.
    pub fn leave_world(&mut self) {
        self.others.clear();
        self.sent = None;
        self.retry_in = 0;
        self.attempts = 0;
        self.warned = false;
        self.in_world = false;
    }

    /// La skin que se dibuja para `uuid` (la propia si es el jugador local).
    pub fn skin_for(&self, uuid: u128, is_local: bool) -> Option<Arc<Skin>> {
        if is_local { self.own.clone() } else { self.others.get(&uuid).cloned() }
    }
}

/// Estado del servidor: la skin que ha enviado cada jugador conectado.
#[derive(Debug, Default)]
pub struct Server {
    pub skins: HashMap<u128, (Arc<[u8]>, bool)>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);
static SERVER: Mutex<Option<Server>> = Mutex::new(None);
/// Texturas que el dibujo echó en falta en el atlas: nombre y 64×64 RGBA.
static UPLOADS: Mutex<Vec<(String, Arc<[u8]>)>> = Mutex::new(Vec::new());

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn with_client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    f(lock(&CLIENT).get_or_insert_with(Client::default))
}

pub fn with_server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    f(lock(&SERVER).get_or_insert_with(Server::default))
}

/// Para los mixins: pide que se suba una skin al atlas (una vez, aunque se dibuje varias).
pub fn want_upload(location: String, rgba: Arc<[u8]>) {
    let mut uploads = lock(&UPLOADS);
    if !uploads.iter().any(|(at, _)| *at == location) {
        uploads.push((location, rgba));
    }
}

/// Para los mixins: las subidas pendientes, que dejan de estarlo.
pub fn take_uploads() -> Vec<(String, Arc<[u8]>)> {
    std::mem::take(&mut *lock(&UPLOADS))
}
