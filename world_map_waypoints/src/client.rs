//! Lado cliente: explorar, guardar, la pantalla del mapa con su entrada y el HUD.
//!
//! Regla del estado: mientras una función lo usa, el estado está fuera de su cerrojo. Llamar al juego
//! puede disparar otro hook del mod; ese encuentra el hueco vacío y no hace nada, en vez de bloquearse.
use crate::atlas::{server_folder, Atlas, Want};
use crate::blocks::{Blocks, Look};
use crate::hud::{self, Options, Position};
use crate::i18n::Lang;
use crate::net::{self, AskWorldMsg, HelloMsg, StructuresMsg};
use crate::paint::Mode;
use crate::scan::{Scan, Shape, Source, Step};
use crate::session::{self, Next, Place, Wait};
use crate::tiles::{self, TileKey, Tiles};
use crate::ui::{self, Editor, Hit, Hits, Model};
use crate::view::View;
use crate::waypoints::{self, Arrival, Waypoint, COLORS};
use crate::worker;
use crate::{KEY_MARK, KEY_OPEN, MOD_ID};
use mod_api::client::widgets::{TextField, Widgets};
use mod_api::{BlockState, ChunkDeltaCursor, ClientHost, DynamicTextureError, EntityRef, Flow, Heightmap, Identifier, LevelRef};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Tiempo de lectura de chunks por tick.
const SCAN_BUDGET: Duration = Duration::from_micros(2000);
/// Ticks antes de releer un chunk que cambia.
const RESCAN: u64 = 100;
const SAVE_EVERY: u64 = 20 * 20;
/// Teselas que se suben por tick y las que se pueden estar pintando.
const UPLOADS: usize = 12;
const PAINTING: usize = 24;
/// Una tesela con datos nuevos se repinta como mucho cada tantos ticks.
const REPAINT: u64 = 10;
const VANILLA_DIMS: [&str; 3] = ["minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"];

/// Lo que el jugador deja puesto en el mapa; vale para todos los mundos.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Prefs {
    mode: Mode,
    grid: bool,
    structures: bool,
    panel: bool,
    zoom: f64,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { mode: Mode::Terrain, grid: false, structures: true, panel: true, zoom: crate::view::ZOOM_DEFAULT }
    }
}

impl Prefs {
    fn encode(&self) -> String {
        let mode = if self.mode == Mode::Biomes { "biomes" } else { "terrain" };
        format!("mode={mode}\ngrid={}\nstructures={}\npanel={}\nzoom={}\n", self.grid, self.structures, self.panel, self.zoom)
    }

    fn decode(text: &str) -> Prefs {
        let mut p = Prefs::default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            match k {
                "mode" => p.mode = if v == "biomes" { Mode::Biomes } else { Mode::Terrain },
                "grid" => p.grid = v == "true",
                "structures" => p.structures = v == "true",
                "panel" => p.panel = v == "true",
                "zoom" => p.zoom = v.parse().unwrap_or(p.zoom),
                _ => {}
            }
        }
        p
    }
}

struct Drag {
    start: [f32; 2],
    on: Hit,
    moved: bool,
}

#[derive(Default)]
struct Screen {
    open: bool,
    close: bool,
    view: View,
    viewed: String,
    search: Option<(Widgets, mod_api::client::widgets::WidgetId)>,
    editor: Option<Editor>,
    /// Abierta solo para apuntar un marcador: al acabar se cierra.
    quick: bool,
    /// La tecla que la abrió, hasta que se suelte: su repetición no debe escribir en el nombre.
    held: Option<String>,
    menu: bool,
    confirm: bool,
    scroll: f32,
    selected: Option<u32>,
    picked: Option<[i32; 3]>,
    hits: Hits,
    size: [f32; 2],
    mouse: [f32; 2],
    drag: Option<Drag>,
    rows: Vec<u32>,
    dims: Vec<String>,
    /// Último dibujo, en milisegundos.
    drawn: u64,
}

#[derive(Default)]
struct State {
    /// Dónde se está, aunque su mapa aún no esté abierto.
    place: Option<Place>,
    wait: Wait,
    /// La clave del mapa abierto.
    world: Option<String>,
    atlas: Option<Atlas>,
    lang: Lang,
    prefs: Prefs,
    prefs_read: bool,
    prefs_dirty: bool,
    clock: u64,
    last_save: u64,

    // Exploración.
    blocks: Blocks,
    /// Con qué tabla de colores se han leído los chunks cargados.
    colored: Option<u64>,
    roster: Option<(LevelRef, ChunkDeltaCursor)>,
    loaded: HashSet<(i32, i32)>,
    pending: HashSet<(i32, i32)>,
    scanned: HashMap<(u16, (i32, i32)), u64>,
    job: Option<(u16, Scan)>,
    hello: Option<(String, i32)>,
    was_alive: bool,
    arrival: Arrival,

    screen: Screen,
    tiles: Tiles,
    painting: usize,
}

struct Shelf {
    state: Option<Box<State>>,
    busy: bool,
}

static STATE: Mutex<Shelf> = Mutex::new(Shelf { state: None, busy: false });
/// Lo que manda el servidor espera aquí al siguiente tick.
static INBOX: Mutex<Vec<StructuresMsg>> = Mutex::new(Vec::new());
/// El identificador del mundo que ha mandado el servidor.
static ANSWER: Mutex<Option<String>> = Mutex::new(None);

/// Devuelve el estado a su sitio pase lo que pase.
struct Loan(Option<Box<State>>);

impl Drop for Loan {
    fn drop(&mut self) {
        let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
        g.state = self.0.take();
        g.busy = false;
    }
}

/// Presta el estado; `None` si ya está prestado (un hook dentro de otro).
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let mut loan = {
        let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if std::mem::replace(&mut g.busy, true) {
            return None;
        }
        Loan(Some(g.state.take().unwrap_or_default()))
    };
    loan.0.as_deref_mut().map(f)
}

fn click(host: &dyn ClientHost) {
    let _ = host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.button.click"), 0);
}

/// Pies y giro del jugador local.
fn pose(host: &dyn ClientHost) -> Option<([f64; 3], f32)> {
    let e = EntityRef::from(host.local_player()?);
    Some((e.position(host)?, e.rotation(host).map_or(0.0, |r| r[0])))
}

fn block_of(p: [f64; 3]) -> [i32; 3] {
    p.map(|v| v.floor() as i32)
}

fn explore_radius(host: &dyn ClientHost) -> i32 {
    net::clamp_radius(host.setting_f64("explore_radius").map_or(net::RADIUS_DEFAULT, |r| r.round() as i32))
}

fn flag(host: &dyn ClientHost, key: &str) -> bool {
    host.setting_bool(key).unwrap_or(true)
}

fn is_open(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD_ID)
}

// ---------------------------------------------------------------------------------------------
// Dónde vive cada mundo.

/// El mundo en el que se está. El mapa de uno propio va dentro de él (se copia y se borra con el mundo).
fn world_place(host: &dyn ClientHost) -> Option<Place> {
    let s = host.client_session().client_server()?;
    let game = host.instance_dir();
    if let Some(folder) = s.save_folder.filter(|f| !f.is_empty()) {
        let save = game.join("saves").join(&folder);
        if save.is_dir() {
            return Some(Place::Own { key: format!("sp_{folder}"), dir: save.join("horizon-mod-data").join(MOD_ID) });
        }
    }
    Some(Place::Guest { address: s.address.or(s.name).filter(|n| !n.is_empty()).unwrap_or_else(|| "local".into()) })
}

fn send<T: mod_api::PayloadCodec>(host: &dyn ClientHost, channel: &str, msg: &T) {
    if let Ok(bytes) = mod_api::encode_payload(msg, 64) {
        let _ = host.queue_payload_to_server(&mod_api::PayloadId(channel.into()), mod_api::PayloadBytes(bytes));
    }
}

/// Si el servidor tiene un canal del mod; `None` mientras se negocia la conexión.
fn channel(host: &dyn ClientHost, id: &str) -> Option<bool> {
    host.server_connection_type().map(|_| host.has_channel(&mod_api::PayloadId(id.into())))
}

fn mod_dir(host: &dyn ClientHost) -> PathBuf {
    host.instance_dir().join("horizon-mod-data").join(MOD_ID)
}

impl State {
    /// Sigue en qué mundo se está y abre su mapa en cuanto se sabe cuál es.
    fn locate(&mut self, host: &dyn ClientHost) {
        let place = world_place(host);
        if place != self.place {
            if self.place.is_some() {
                self.leave(host);
            }
            self.place = place;
        }
        if self.atlas.is_some() {
            return;
        }
        match self.place.clone() {
            None => {}
            Some(Place::Own { key, dir }) => {
                let old = key.clone();
                self.enter(host, key, dir, &old);
            }
            Some(Place::Guest { address }) => {
                let answer = ANSWER.lock().unwrap_or_else(|e| e.into_inner()).clone();
                match self.wait.step(self.clock, channel(host, net::CH_ASK_WORLD), answer.as_deref()) {
                    Next::Wait => {}
                    Next::Ask => send(host, net::CH_ASK_WORLD, &AskWorldMsg { version: mod_api::VarInt(1) }),
                    Next::Open(id) => {
                        let folder = server_folder(&address);
                        let dir = session::guest_dir(&mod_dir(host).join("worlds"), &folder, id.as_deref());
                        self.enter(host, id.map_or(folder.clone(), |id| format!("id_{id}")), dir, &folder);
                    }
                }
            }
        }
    }

    /// `old`: la clave con la que la versión 0.1 guardaba los marcadores de este mundo.
    fn enter(&mut self, host: &dyn ClientHost, key: String, dir: PathBuf, old: &str) {
        if !std::mem::replace(&mut self.prefs_read, true) {
            self.prefs = std::fs::read_to_string(mod_dir(host).join("prefs.txt")).map(|t| Prefs::decode(&t)).unwrap_or_default();
        }
        let new = !dir.join("waypoints.txt").exists();
        let mut atlas = Atlas::open(dir);
        // Marcadores de la versión 0.1, que los guardaba en otro sitio.
        let file = mod_dir(host).join("worlds").join(waypoints::sanitize(old)).join("waypoints.txt");
        if new && let Ok(text) = std::fs::read_to_string(&file) {
            atlas.book = waypoints::decode(&text);
            atlas.touch_book();
            // Otro mundo con la misma dirección no los hereda también.
            if key != old {
                let _ = std::fs::rename(&file, file.with_extension("txt.imported"));
            }
        }
        self.lang.refresh();
        self.atlas = Some(atlas);
        self.world = Some(key);
    }

    /// Guarda y olvida el mundo; la tabla de colores y las texturas sirven para el siguiente.
    fn leave(&mut self, host: &dyn ClientHost) {
        self.save_prefs(host);
        if let Some(a) = self.atlas.take() {
            a.close();
        }
        self.world = None;
        self.place = None;
        self.wait = Wait::default();
        *ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = None;
        INBOX.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.arrival = Arrival::default();
        self.roster = None;
        self.loaded.clear();
        self.pending.clear();
        self.scanned.clear();
        self.job = None;
        self.hello = None;
        self.was_alive = false;
        self.screen = Screen::default();
        self.tiles.clear();
        self.painting = 0;
    }

    fn save_prefs(&mut self, host: &dyn ClientHost) {
        if std::mem::take(&mut self.prefs_dirty)
            && let Err(e) = worker::write_atomic(&mod_dir(host).join("prefs.txt"), self.prefs.encode().as_bytes())
        {
            eprintln!("[world_map_waypoints] no se guardaron las preferencias: {e}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Exploración.

struct GameSource<'a> {
    host: &'a dyn ClientHost,
    level: LevelRef,
    blocks: &'a Blocks,
    /// El último bloque visto: casi siempre se repite.
    last: Option<(BlockState, Look)>,
}

impl Source for GameSource<'_> {
    fn surface(&mut self, chunk: (i32, i32)) -> Option<Vec<(i32, Look, String)>> {
        let at: Vec<(i32, i32)> = (0..256).map(|i| (chunk.0 * 16 + i % 16, chunk.1 * 16 + i / 16)).collect();
        let cols = self.host.client_surface_columns(&at, Heightmap::WorldSurface).ok()?;
        cols.into_iter().map(|c| c.map(|c| (c.height, self.blocks.look(c.block), c.biome))).collect()
    }
    fn floors(&mut self, columns: &[(i32, i32)]) -> Vec<Option<i32>> {
        if columns.is_empty() {
            return Vec::new();
        }
        match self.host.client_surface_columns(columns, Heightmap::OceanFloor) {
            Ok(v) => v.into_iter().map(|c| c.map(|c| c.height)).collect(),
            Err(_) => vec![None; columns.len()],
        }
    }
    fn look(&mut self, pos: [i32; 3]) -> Option<Look> {
        let state = self.level.block_state(self.host, pos)?;
        if let Some((s, look)) = self.last
            && s == state
        {
            return Some(look);
        }
        let look = self.blocks.look(state);
        self.last = Some((state, look));
        Some(look)
    }
    fn biome(&mut self, pos: [i32; 3]) -> Option<String> {
        self.level.client_biome(self.host, pos)
    }
    fn tint(&mut self, pos: [i32; 3]) -> Option<u32> {
        let state = self.level.block_state(self.host, pos)?;
        let look = self.blocks.look(state);
        self.host.block_tint_color(state, look.tint.max(0), pos)
    }
}

impl State {
    fn explore(&mut self, host: &dyn ClientHost) {
        let Some(level) = host.level(host.dimension()) else { return };
        let Some((me, _)) = pose(host) else { return };
        let since = self.roster.filter(|(l, _)| *l == level).map(|(_, c)| c);
        if since.is_none() {
            self.loaded.clear();
            self.pending.clear();
            self.job = None;
        }
        if let Some(d) = host.level_chunk_deltas(level, since) {
            self.roster = Some((level, d.cursor));
            if d.full {
                self.loaded.clear();
                self.pending.clear();
            }
            for c in d.changes {
                let pos = (c.pos[0], c.pos[1]);
                if c.loaded {
                    self.loaded.insert(pos);
                    self.pending.insert(pos);
                } else {
                    self.loaded.remove(&pos);
                    self.pending.remove(&pos);
                }
            }
        }
        if !self.blocks.step(host) {
            return;
        }
        // Otro paquete de recursos: lo que está cargado se vuelve a leer con sus colores.
        let version = self.blocks.version();
        if self.colored.replace(version.unwrap_or(0)).is_some_and(|v| Some(v) != version) {
            self.pending.extend(self.loaded.iter().copied());
            self.job = None;
        }
        let Some(atlas) = self.atlas.as_mut() else { return };
        let dim = atlas.dim(host.dimension());
        let Some((min_y, height)) = level.height(host) else { return };
        let ceiling = level.dimension_type(host).is_some_and(|t| t.has_ceiling);
        // Sobre el techo del Nether hay otros 128 bloques vacíos.
        let height = if ceiling { level.logical_height(host).unwrap_or(height).min(height) } else { height };
        let shape = Shape { min_y, max_y: min_y + height, ceiling };
        let b = block_of(me);
        let center = (b[0] >> 4, b[2] >> 4);
        let radius = explore_radius(host);
        let far = |c: &(i32, i32)| (c.0 - center.0).pow(2) + (c.1 - center.1).pow(2);
        let mut queue: Vec<(i32, i32)> = self
            .pending
            .iter()
            .filter(|c| far(c) <= radius * radius + radius)
            .filter(|c| self.scanned.get(&(dim, **c)).is_none_or(|t| self.clock >= t + RESCAN))
            .copied()
            .collect();
        queue.sort_unstable_by_key(|c| std::cmp::Reverse(far(c)));

        let started = Instant::now();
        let in_time = || started.elapsed() < SCAN_BUDGET;
        let mut source = GameSource { host, level, blocks: &self.blocks, last: None };
        while in_time() {
            let mut scan = match self.job.take().filter(|(d, _)| *d == dim) {
                Some((_, s)) => s,
                None => match queue.pop() {
                    Some(c) => {
                        self.pending.remove(&c);
                        Scan::new(c, shape)
                    }
                    None => break,
                },
            };
            match scan.step(&mut source, in_time) {
                Step::More => self.job = Some((dim, scan)),
                Step::Done => {
                    let chunk = scan.chunk;
                    self.scanned.insert((dim, chunk), self.clock);
                    atlas.put_chunk(dim, chunk, scan.finish(), self.clock);
                }
                // Si sigue ahí, se vuelve a intentar.
                Step::Gone => {
                    if self.loaded.contains(&scan.chunk) {
                        self.pending.insert(scan.chunk);
                        self.scanned.insert((dim, scan.chunk), self.clock);
                    }
                }
            }
        }
        if self.scanned.len() > 20_000 {
            let now = self.clock;
            self.scanned.retain(|_, t| *t + RESCAN > now);
        }
    }

    fn say_hello(&mut self, host: &dyn ClientHost) {
        let Some(world) = &self.world else { return };
        let key = (world.clone(), explore_radius(host));
        if self.hello.as_ref() == Some(&key) {
            return;
        }
        if host.has_channel(&mod_api::PayloadId(net::CH_HELLO.into())) {
            send(host, net::CH_HELLO, &HelloMsg { radius: mod_api::VarInt(key.1) });
        }
        self.hello = Some(key);
    }

    fn check_death(&mut self, host: &dyn ClientHost) {
        let Some(player) = host.local_player() else { return };
        let e = EntityRef::from(player);
        let Some(health) = host.living(e).and_then(|l| l.health(host)) else { return };
        let alive = health > 0.0;
        if !std::mem::replace(&mut self.was_alive, alive) || alive || !flag(host, "death_waypoints") {
            return;
        }
        let (Some(pos), Some(atlas)) = (e.position(host), self.atlas.as_mut()) else { return };
        let day = host.clock().map_or(1, |c| c.day_time.div_euclid(24_000) + 1);
        let name = self.lang.with(host, "death", &day.to_string());
        let id = atlas.book.add_death(block_of(pos), host.dimension(), &name);
        if atlas.book.target.is_none() {
            atlas.book.target = Some(id);
        }
        atlas.save_book();
    }

    /// Al llegar al destino se deja de seguir; el marcador se queda.
    fn check_arrival(&mut self, host: &mut dyn ClientHost) {
        let (Some((me, _)), Some(atlas)) = (pose(&*host), self.atlas.as_mut()) else { return };
        let Some(id) = self.arrival.step(&atlas.book, host.dimension(), me) else { return };
        if !self.was_alive || !flag(&*host, "arrival") {
            return;
        }
        let name = atlas.book.get(id).map_or(String::new(), |w| w.name.clone());
        atlas.book.target = None;
        atlas.save_book();
        let line = self.lang.with(&*host, "arrived", &name);
        let _ = host.show_action_bar(mod_api::Text::literal(line));
    }
}

/// El identificador del mundo que manda el servidor.
pub fn receive_world(id: String) {
    *ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
}

/// Estructuras que manda el servidor.
pub fn receive_structures(msg: StructuresMsg) {
    let mut inbox = INBOX.lock().unwrap_or_else(|e| e.into_inner());
    if inbox.len() < 1024 {
        inbox.push(msg);
    }
}

// ---------------------------------------------------------------------------------------------
// Tick.

pub fn tick(host: &mut dyn ClientHost) {
    with(|s| {
        s.clock += 1;
        s.locate(&*host);
        let Some(atlas) = s.atlas.as_mut() else { return };
        let messages = std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()));
        for m in messages.iter().filter(|m| !m.dimension.is_empty() && m.dimension.len() < 128) {
            for st in m.structures() {
                atlas.add_structure(&m.dimension, st);
            }
        }

        // Las teclas abren el mapa o apuntan dónde se está (con el juego en marcha y sin otra pantalla).
        if host.mod_screen().is_none() {
            let (map, mark) = (host.consume_click(MOD_ID, KEY_OPEN), host.consume_click(MOD_ID, KEY_MARK));
            if (map || mark) && host.playing() && host.mod_screen_open(MOD_ID) {
                s.opened(&*host);
                if !map && let Some((p, _)) = pose(&*host) {
                    s.screen.quick = true;
                    s.screen.held = host.mod_key(MOD_ID, KEY_MARK).map(|k| k.0).filter(|k| host.is_key_down(k));
                    s.create(&*host, block_of(p), host.dimension());
                }
            }
        }
        if s.screen.held.as_ref().is_some_and(|k| !host.is_key_down(k)) {
            s.screen.held = None;
        }
        let open = is_open(&*host);
        if s.screen.open && !open {
            s.closed(&*host);
        }
        s.screen.open = open;
        if std::mem::take(&mut s.screen.close) && open {
            host.mod_screen_close(MOD_ID);
        }

        s.say_hello(&*host);
        s.explore(&*host);
        s.check_death(&*host);
        s.check_arrival(host);
        s.refresh_tiles(host, open);
        if s.clock >= s.last_save + SAVE_EVERY {
            s.last_save = s.clock;
            if let Some(a) = s.atlas.as_mut() {
                a.save();
            }
        }
        if s.clock % 40 == 0
            && let Some(a) = s.atlas.as_mut()
        {
            a.trim(s.clock);
        }
    });
}

pub fn logging_out(host: &dyn ClientHost) {
    with(|s| s.leave(host));
}

pub fn resources_reloaded() {
    with(|s| s.lang.refresh());
}

impl State {
    fn opened(&mut self, host: &dyn ClientHost) {
        self.lang.refresh();
        let mut view = View::default();
        view.set_zoom(self.prefs.zoom);
        if let Some((p, _)) = pose(host) {
            view.go_to([p[0], p[2]]);
        }
        let mut search = Widgets::new();
        let mut field = TextField::new([0.0; 4], 40);
        field.suggestion = Some(self.lang.get(host, "search"));
        field.message = self.lang.get(host, "search");
        let id = search.add_text_field(field);
        let selected = self.screen.selected;
        self.screen =
            Screen { open: true, view, viewed: host.dimension().to_owned(), search: Some((search, id)), selected, ..Screen::default() };
    }

    fn closed(&mut self, host: &dyn ClientHost) {
        self.screen.editor = None;
        self.screen.drag = None;
        self.save_prefs(host);
    }

    /// El trozo de mundo a la vista y el nivel de detalle que le toca, para un zoom.
    fn sight(&self, ppb: f64, scale: f32) -> (u8, [f64; 2], [f64; 2]) {
        let sc = &self.screen;
        let map = ui::layout(sc.size, self.prefs.panel).map;
        let half = [f64::from(map[2]) / ppb / 2.0, f64::from(map[3]) / ppb / 2.0];
        let c = sc.view.center;
        let level = tiles::pick_level(ppb, f64::from(scale), [map[2], map[3]], self.tiles.cap);
        (level, [c[0] - half[0], c[1] - half[1]], [c[0] + half[0], c[1] + half[1]])
    }

    /// Pide las teselas que faltan y sube las que ya están pintadas.
    fn refresh_tiles(&mut self, host: &mut dyn ClientHost, open: bool) {
        let now = self.clock;
        if open && self.screen.size[0] > 0.0 {
            let scale = host.gui_scale().unwrap_or(2).max(1) as f32;
            let (level, lo, hi) = self.sight(self.screen.view.target().exp2(), scale);
            let Some(atlas) = self.atlas.as_mut() else { return };
            let dim = atlas.dim(&self.screen.viewed);
            let map = ui::layout(self.screen.size, self.prefs.panel).map;
            if ui::inside(map, self.screen.mouse) {
                let c = self.screen.view.to_world(map, self.screen.mouse);
                atlas.ask_block(dim, c[0].floor() as i32, c[1].floor() as i32, now);
            }
            for key in tiles::covering(dim, self.prefs.mode, level, lo, hi).into_iter().take(self.tiles.cap) {
                self.tiles.touch(&key, now);
                match atlas.want(&key, now) {
                    Want::Nothing => {
                        if self.tiles.known.get(&key).is_none_or(|k| k.slot.is_some()) {
                            self.tiles.painted_empty(key, 0, now);
                        }
                    }
                    Want::Wait => {}
                    Want::Ready(sig) => {
                        if self.painting < PAINTING && self.tiles.wants(&key, sig, now, REPAINT) {
                            atlas.paint(key, sig);
                            self.tiles.requested(key, sig);
                            self.painting += 1;
                        }
                    }
                }
            }
            if self.tiles.known.len() > 4000 {
                self.tiles.known.retain(|_, k| k.slot.is_some() || k.pending.is_some());
            }
        }
        let Some(atlas) = self.atlas.as_mut() else { return };
        for (key, sig, rgba) in atlas.collect(now, UPLOADS) {
            self.painting = self.painting.saturating_sub(1);
            match rgba {
                Some(px) => upload(&mut self.tiles, host, key, sig, now, &px),
                None => self.tiles.painted_empty(key, sig, now),
            }
        }
    }
}

fn texture(slot: usize) -> String {
    format!("{MOD_ID}:tile/{slot}")
}

fn upload(tiles: &mut Tiles, host: &mut dyn ClientHost, key: TileKey, sig: u64, now: u64, px: &[u8]) {
    let Some((slot, fresh)) = tiles.place(key, sig, now) else { return };
    let Ok(id) = Identifier::parse(&texture(slot)) else { return };
    let side = crate::paint::TILE as u32;
    let made = if fresh { host.create_dynamic_texture(&id, side, side, px) } else { host.update_dynamic_texture(&id, side, side, px) };
    let result = match made {
        // Creada en una sesión anterior, o perdida al recargar los recursos.
        Err(DynamicTextureError::NameTaken) => host.update_dynamic_texture(&id, side, side, px),
        Err(DynamicTextureError::Unknown) => host.create_dynamic_texture(&id, side, side, px),
        other => other,
    };
    if let Err(e) = result {
        eprintln!("[world_map_waypoints] el juego no acepta más teselas ({} en uso): {e:?}", tiles.cap);
        tiles.refused(slot);
    }
}

// ---------------------------------------------------------------------------------------------
// Pantalla.

/// El mapa a pantalla completa no necesita dibujar el mundo detrás.
pub fn gui_only_frame(host: &dyn ClientHost) -> Flow {
    if is_open(host) { Flow::Cancel } else { Flow::Continue }
}

pub fn render(host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
    if !is_open(host) {
        return;
    }
    with(|s| s.draw(host, &mut *event.draw, event.screen.mouse));
}

impl State {
    fn typing(&self) -> bool {
        self.screen.editor.is_some() || self.screen.search.as_ref().is_some_and(|(w, _)| w.focused().is_some())
    }

    /// Animación del zoom y desplazamiento con las teclas, a la velocidad de los fotogramas.
    fn animate(&mut self, host: &dyn ClientHost) {
        let now = host.millis();
        let dt = (now.saturating_sub(self.screen.drawn) as f64 / 1000.0).min(0.1);
        self.screen.drawn = now;
        self.screen.view.animate(dt);
        if self.typing() {
            return;
        }
        let down = |keys: [&str; 2]| f64::from(u8::from(keys.iter().any(|k| host.is_key_down(k))));
        let x = down(["key.keyboard.a", "key.keyboard.left"]) - down(["key.keyboard.d", "key.keyboard.right"]);
        let y = down(["key.keyboard.w", "key.keyboard.up"]) - down(["key.keyboard.s", "key.keyboard.down"]);
        if x != 0.0 || y != 0.0 {
            let fast = if host.is_key_down("key.keyboard.left.shift") { 700.0 } else { 260.0 };
            self.screen.view.pan(x * fast * dt, y * fast * dt);
        }
    }

    fn draw(&mut self, host: &dyn ClientHost, d: &mut dyn mod_api::DrawContext, mouse: [f32; 2]) {
        self.screen.size = d.size();
        self.screen.mouse = mouse;
        self.animate(host);
        let scale = host.gui_scale().unwrap_or(2).max(1) as f32;
        let (level, lo, hi) = self.sight(self.screen.view.ppb(), scale);
        let Some(atlas) = self.atlas.as_ref() else { return };
        let me = pose(host);
        let here = host.dimension().to_owned();
        let viewed = self.screen.viewed.clone();
        let dim = atlas.find(&viewed);

        self.screen.dims = dimension_list(atlas, &here);
        let query = self.screen.search.as_ref().and_then(|(w, id)| w.text_field(*id)).map_or(String::new(), |f| f.value().to_owned());
        let lang = &self.lang;
        self.screen.rows = waypoints::list_rows(&atlas.book, &query, &viewed, me.map(|(p, _)| (p, here.as_str())), |w| {
            let icon = waypoints::ICONS.get(usize::from(w.icon)).copied().unwrap_or("flag");
            format!("{} {}", lang.get(host, &format!("icon.{icon}")), lang.dimension(host, &w.dimension))
        });
        if self.screen.selected.is_some_and(|id| atlas.book.get(id).is_none()) {
            self.screen.selected = None;
        }
        let l = ui::layout(self.screen.size, self.prefs.panel);
        let open_row = self.screen.selected.is_some_and(|id| self.screen.rows.contains(&id));
        self.screen.scroll = ui::clamp_scroll(self.screen.scroll, self.screen.rows.len(), open_row, l.list[3]);

        let mode = self.prefs.mode;
        let tiles = dim.map_or(Vec::new(), |dim| {
            // Con todo lo del nivel justo a punto, sobra lo de los otros.
            let ready = tiles::covering(dim, mode, level, lo, hi).iter().all(|k| self.tiles.known.get(k).is_some_and(|k| k.at > 0));
            self.tiles
                .to_draw(dim, mode, level, lo, hi)
                .into_iter()
                .filter(|(k, _)| !ready || k.level == level)
                .map(|(k, slot)| {
                    let (at, side) = k.blocks();
                    (texture(slot), at, side)
                })
                .collect()
        });
        let under = dim.and_then(|dim| {
            let c = self.screen.view.to_world(l.map, mouse);
            let (c, biome) = atlas.column(dim, c[0].floor() as i32, c[1].floor() as i32)?;
            (c.height != crate::region::VOID).then(|| (i32::from(c.height), lang.biome(host, biome)))
        });
        let model = Model {
            host,
            lang,
            size: self.screen.size,
            mouse,
            view: &self.screen.view,
            scale,
            tiles,
            viewed: &viewed,
            dimensions: &self.screen.dims,
            dim: dim.map(|d| &atlas.dims()[usize::from(d)]),
            menu_open: self.screen.menu,
            player: me.filter(|_| here == viewed),
            player_dim: &here,
            me: me.map(|m| m.0),
            book: &atlas.book,
            rows: &self.screen.rows,
            scroll: self.screen.scroll,
            selected: self.screen.selected,
            confirm: self.screen.confirm,
            mode,
            grid: self.prefs.grid,
            structures_on: self.prefs.structures,
            hud_on: flag(host, "hud"),
            panel: self.prefs.panel,
            picked: self.screen.picked,
            under,
        };
        let Some((search, id)) = self.screen.search.as_mut() else { return };
        let empty = query.is_empty() && search.focused().is_none();
        if let Some(f) = search.text_field_mut(*id) {
            f.rect = l.search;
            f.suggestion = empty.then(|| lang.get(host, "search"));
        }
        self.screen.hits = ui::render(d, &model, search, self.screen.editor.as_mut());
    }

    // --- Acciones -----------------------------------------------------------------------------

    fn surface_at(&self, x: i32, z: i32, fallback: i32) -> i32 {
        let found = self.atlas.as_ref().and_then(|a| a.column(a.find(&self.screen.viewed)?, x, z));
        found.filter(|(c, _)| c.height != crate::region::VOID).map_or(fallback, |(c, _)| i32::from(c.height) + 1)
    }

    /// El bloque bajo el cursor, a ras de suelo.
    fn point(&self, host: &dyn ClientHost, mouse: [f32; 2]) -> [i32; 3] {
        let c = self.screen.view.to_world(ui::layout(self.screen.size, self.prefs.panel).map, mouse);
        let (x, z) = (c[0].floor() as i32, c[1].floor() as i32);
        let fallback = pose(host).map_or(64, |(p, _)| p[1].floor() as i32);
        [x, self.surface_at(x, z, fallback), z]
    }

    fn create(&mut self, host: &dyn ClientHost, pos: [i32; 3], dimension: &str) {
        let Some(atlas) = self.atlas.as_ref() else { return };
        let n = atlas.book.list.len();
        let mut w = Waypoint::new(0, &self.lang.with(host, "default_name", &(n + 1).to_string()), pos, dimension);
        w.color = COLORS[n % 12];
        self.edit(host, &w, None);
    }

    fn edit(&mut self, host: &dyn ClientHost, w: &Waypoint, id: Option<u32>) {
        let mut e = Editor::new(w, id);
        e.focus_name(host);
        self.screen.editor = Some(e);
        self.screen.menu = false;
        self.screen.drag = None;
        self.blur(host);
    }

    fn blur(&mut self, host: &dyn ClientHost) {
        if let Some((w, _)) = self.screen.search.as_mut() {
            w.set_focus(host, None);
        }
    }

    fn save_editor(&mut self) {
        let (Some(e), Some(atlas)) = (self.screen.editor.as_mut(), self.atlas.as_mut()) else { return };
        let id = e.id.unwrap_or_else(|| atlas.book.fresh_id());
        match e.build(id) {
            Ok(w) => {
                self.screen.selected = Some(id);
                self.screen.picked = None;
                atlas.book.upsert(w);
                atlas.save_book();
                self.close_editor();
            }
            Err(key) => e.error = Some(key),
        }
    }

    fn close_editor(&mut self) {
        self.screen.editor = None;
        self.screen.close |= std::mem::take(&mut self.screen.quick);
    }

    /// Cambia la dimensión que se ve, pasando el centro por la escala del Nether si hace falta.
    fn show_dimension(&mut self, host: &dyn ClientHost, to: String) {
        let from = std::mem::replace(&mut self.screen.viewed, to.clone());
        if from == to {
            return;
        }
        let [x, z] = self.screen.view.center;
        let center = match (from.as_str(), to.as_str()) {
            ("minecraft:overworld", "minecraft:the_nether") => [x / 8.0, z / 8.0],
            ("minecraft:the_nether", "minecraft:overworld") => [x * 8.0, z * 8.0],
            _ if to == host.dimension() => pose(host).map_or([x, z], |(p, _)| [p[0], p[2]]),
            _ => [0.0, 0.0],
        };
        self.screen.view.go_to(center);
        self.screen.picked = None;
        self.screen.scroll = 0.0;
    }

    fn change(&mut self, id: u32, f: impl FnOnce(&mut Waypoint)) {
        if let Some(a) = self.atlas.as_mut()
            && let Some(w) = a.book.get_mut(id)
        {
            f(w);
            a.save_book();
        }
    }

    fn zoom(&mut self, at: [f32; 2], steps: f64) {
        let map = ui::layout(self.screen.size, self.prefs.panel).map;
        self.screen.view.zoom_at(map, at, steps);
        self.prefs.zoom = self.screen.view.target();
        self.prefs_dirty = true;
    }

    /// Pulsar una zona. Devuelve si suena el clic.
    fn press(&mut self, host: &dyn ClientHost, hit: Hit, button: i32, mouse: [f32; 2]) -> bool {
        let map = ui::layout(self.screen.size, self.prefs.panel).map;
        let middle = [map[0] + map[2] / 2.0, map[1] + map[3] / 2.0];
        if !matches!(hit, Hit::Delete(_) | Hit::DeleteYes(_)) {
            self.screen.confirm = false;
        }
        if !matches!(hit, Hit::Dimension | Hit::PickDimension(_)) {
            self.screen.menu = false;
        }
        self.prefs_dirty |= matches!(hit, Hit::Mode | Hit::Grid | Hit::Structures | Hit::Panel);
        match hit {
            Hit::Map if button == 1 => {
                let p = self.point(host, mouse);
                self.screen.picked = Some(p);
                let dim = self.screen.viewed.clone();
                self.create(host, p, &dim);
            }
            Hit::Marker(id) if button == 1 => {
                self.screen.selected = Some(id);
                if let Some(w) = self.atlas.as_ref().and_then(|a| a.book.get(id)).cloned() {
                    self.edit(host, &w, Some(id));
                }
            }
            Hit::Map | Hit::Marker(_) => {
                self.screen.drag = Some(Drag { start: mouse, on: hit, moved: false });
                return false;
            }
            Hit::Nothing | Hit::Search => return false,
            Hit::Dimension => self.screen.menu = !self.screen.menu,
            Hit::PickDimension(i) => {
                self.screen.menu = false;
                if let Some(d) = self.screen.dims.get(i).cloned() {
                    self.show_dimension(host, d);
                }
            }
            Hit::Mode => self.prefs.mode = if self.prefs.mode == Mode::Terrain { Mode::Biomes } else { Mode::Terrain },
            Hit::Grid => self.prefs.grid = !self.prefs.grid,
            Hit::Structures => self.prefs.structures = !self.prefs.structures,
            Hit::Panel => self.prefs.panel = !self.prefs.panel,
            Hit::Hud => {
                host.set_setting(MOD_ID, "hud", if flag(host, "hud") { "false" } else { "true" });
            }
            Hit::ZoomIn => self.zoom(middle, 1.0),
            Hit::ZoomOut => self.zoom(middle, -1.0),
            Hit::Center => self.center(host),
            Hit::Close => self.screen.close = true,
            Hit::AddHere => {
                if let Some((p, _)) = pose(host) {
                    self.create(host, block_of(p), host.dimension());
                }
            }
            Hit::AddPoint => {
                if let Some(p) = self.screen.picked {
                    let dim = self.screen.viewed.clone();
                    self.create(host, p, &dim);
                }
            }
            Hit::Row(id) => {
                let Some(w) = self.atlas.as_ref().and_then(|a| a.book.get(id)).cloned() else { return false };
                if self.screen.selected == Some(id) {
                    self.screen.selected = None;
                } else {
                    self.screen.selected = Some(id);
                    self.show_dimension(host, w.dimension);
                    self.screen.view.go_to([f64::from(w.pos[0]) + 0.5, f64::from(w.pos[2]) + 0.5]);
                }
            }
            Hit::Target(id) => {
                if let Some(a) = self.atlas.as_mut() {
                    a.book.target = (a.book.target != Some(id)).then_some(id);
                    a.save_book();
                }
            }
            Hit::Visible(id) => self.change(id, |w| w.visible = !w.visible),
            Hit::OnHud(id) => self.change(id, |w| w.hud = !w.hud),
            Hit::Edit(id) => {
                if let Some(w) = self.atlas.as_ref().and_then(|a| a.book.get(id)).cloned() {
                    self.edit(host, &w, Some(id));
                }
            }
            Hit::Delete(_) => self.screen.confirm = true,
            Hit::DeleteNo => {}
            Hit::DeleteYes(id) => {
                self.screen.confirm = false;
                if let Some(a) = self.atlas.as_mut() {
                    a.book.remove(id);
                    a.save_book();
                }
            }
            _ => return self.press_editor(host, hit),
        }
        true
    }

    fn press_editor(&mut self, host: &dyn ClientHost, hit: Hit) -> bool {
        let dims = &self.screen.dims;
        let Some(e) = self.screen.editor.as_mut() else { return false };
        match hit {
            Hit::Color(i) => e.color = COLORS[usize::from(i) % COLORS.len()],
            Hit::Icon(i) => e.icon = i,
            Hit::EditDimension(step) if !dims.is_empty() => {
                let i = dims.iter().position(|d| *d == e.dimension).unwrap_or(0) as i32;
                e.dimension = dims[(i + step).rem_euclid(dims.len() as i32) as usize].clone();
            }
            Hit::EditHere => {
                if let Some((p, _)) = pose(host) {
                    e.set_position(block_of(p));
                    e.dimension = host.dimension().to_owned();
                }
            }
            Hit::EditVisible => e.visible = !e.visible,
            Hit::EditHud => e.hud = !e.hud,
            Hit::Save => self.save_editor(),
            Hit::Cancel => self.close_editor(),
            _ => return false,
        }
        true
    }

    fn center(&mut self, host: &dyn ClientHost) {
        self.show_dimension(host, host.dimension().to_owned());
        if let Some((p, _)) = pose(host) {
            self.screen.view.go_to([p[0], p[2]]);
        }
    }
}

/// Las de vanilla, las que tienen mapa o marcadores y la actual.
fn dimension_list(atlas: &Atlas, current: &str) -> Vec<String> {
    let mut out: Vec<String> = VANILLA_DIMS.map(str::to_owned).to_vec();
    let extra = atlas.dims().iter().filter(|d| !d.is_empty()).map(|d| d.id.as_str());
    for d in extra.chain(atlas.book.list.iter().map(|w| w.dimension.as_str())).chain([current]) {
        if !d.is_empty() && !out.iter().any(|o| o == d) {
            out.push(d.to_owned());
        }
    }
    out
}

pub fn mouse_pressed(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
    if !is_open(host) {
        return Flow::Continue;
    }
    let (mouse, button, mods) = (event.screen.mouse, event.button, event.modifiers);
    let sound = with(|s| {
        if button != 0 && button != 1 {
            return false;
        }
        let hit = ui::hit_at(&s.screen.hits, mouse);
        // El campo de texto decide solo si gana o pierde el foco.
        if let Some(e) = s.screen.editor.as_mut() {
            e.fields.mouse_pressed(host, mouse, button, mods);
        } else if let Some((w, _)) = s.screen.search.as_mut() {
            w.mouse_pressed(host, mouse, button, mods);
        }
        hit.is_some_and(|h| s.press(host, h, button, mouse))
    });
    if sound == Some(true) {
        click(host);
    }
    Flow::Cancel
}

pub fn mouse_released(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
    if !is_open(host) {
        return Flow::Continue;
    }
    let (mouse, button) = (event.screen.mouse, event.button);
    with(|s| {
        if let Some(e) = s.screen.editor.as_mut() {
            e.fields.mouse_released(button);
        }
        if let Some((w, _)) = s.screen.search.as_mut() {
            w.mouse_released(button);
        }
        let Some(drag) = s.screen.drag.take() else { return };
        if drag.moved || button != 0 {
            return;
        }
        match drag.on {
            Hit::Marker(id) => {
                s.screen.selected = Some(id);
                s.screen.picked = None;
                // Que se vea en la lista.
                if let Some(i) = s.screen.rows.iter().position(|r| *r == id) {
                    let view_h = ui::layout(s.screen.size, s.prefs.panel).list[3];
                    let y = i as f32 * ui::ROW_H;
                    s.screen.scroll = s.screen.scroll.clamp((y + ui::ROW_H + ui::ROW_TOOLS - view_h).max(0.0), y.max(0.0));
                }
            }
            _ => s.screen.picked = if s.screen.picked.is_some() { None } else { Some(s.point(host, mouse)) },
        }
    });
    Flow::Cancel
}

pub fn mouse_dragged(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseDraggedPreEvent<'_>) -> Flow {
    if !is_open(host) {
        return Flow::Continue;
    }
    let (mouse, delta, button) = (event.screen.mouse, event.delta, event.button);
    with(|s| {
        if let Some(e) = s.screen.editor.as_mut() {
            e.fields.mouse_dragged(host, mouse, button);
            return;
        }
        let Some(drag) = s.screen.drag.as_mut() else {
            if let Some((w, _)) = s.screen.search.as_mut() {
                w.mouse_dragged(host, mouse, button);
            }
            return;
        };
        let total = [mouse[0] - drag.start[0], mouse[1] - drag.start[1]];
        if drag.moved {
            s.screen.view.pan(f64::from(delta[0]), f64::from(delta[1]));
        } else if total[0].abs() > 2.0 || total[1].abs() > 2.0 {
            drag.moved = true;
            s.screen.view.pan(f64::from(total[0]), f64::from(total[1]));
        }
    });
    Flow::Cancel
}

pub fn scrolled(host: &dyn ClientHost, event: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> Flow {
    if !is_open(host) {
        return Flow::Continue;
    }
    let (mouse, dy) = (event.screen.mouse, event.scroll[1]);
    with(|s| {
        if s.screen.editor.is_some() {
            return;
        }
        let l = ui::layout(s.screen.size, s.prefs.panel);
        if ui::inside(l.map, mouse) {
            s.zoom(mouse, dy.clamp(-3.0, 3.0) * 0.5);
        } else {
            s.screen.scroll -= dy as f32 * ui::ROW_H;
        }
    });
    Flow::Cancel
}

pub fn key_pressed(host: &dyn ClientHost, event: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
    if !is_open(host) {
        return Flow::Continue;
    }
    let (key, mods) = (event.key, event.modifiers);
    let map_key = host.mod_key(MOD_ID, KEY_OPEN).map(|k| k.0);
    with(|s| {
        let escape = key == "key.keyboard.escape";
        let enter = matches!(key, "key.keyboard.enter" | "key.keyboard.keypad.enter");
        if s.screen.held.as_deref() == Some(key) {
            return Flow::Cancel;
        }
        if s.screen.editor.is_some() {
            if escape {
                s.close_editor();
            } else if enter {
                s.save_editor();
            } else if let Some(e) = s.screen.editor.as_mut() {
                e.fields.key_pressed(host, key, mods);
                e.error = None;
            }
            return Flow::Cancel;
        }
        if s.typing() {
            if escape || enter {
                s.blur(host);
            } else if let Some((w, _)) = s.screen.search.as_mut() {
                w.key_pressed(host, key, mods);
                s.screen.scroll = 0.0;
            }
            return Flow::Cancel;
        }
        if escape {
            // Primero se cierra lo que esté abierto encima del mapa; si no hay nada, el mapa.
            let over = std::mem::take(&mut s.screen.menu) | std::mem::take(&mut s.screen.confirm) | s.screen.picked.take().is_some();
            return if over { Flow::Cancel } else { Flow::Continue };
        }
        if Some(key) == map_key.as_deref() {
            s.screen.close = true;
            return Flow::Cancel;
        }
        let map = ui::layout(s.screen.size, s.prefs.panel).map;
        let middle = [map[0] + map[2] / 2.0, map[1] + map[3] / 2.0];
        match key {
            "key.keyboard.equal" | "key.keyboard.keypad.add" => s.zoom(middle, 0.5),
            "key.keyboard.minus" | "key.keyboard.keypad.subtract" => s.zoom(middle, -0.5),
            "key.keyboard.space" => s.center(host),
            _ => {}
        }
        Flow::Cancel
    })
    .unwrap_or(Flow::Cancel)
}

pub fn char_typed(host: &dyn ClientHost, event: &mut mod_api::ScreenCharTypedPreEvent<'_>) -> Flow {
    if !is_open(host) {
        return Flow::Continue;
    }
    let c = event.c;
    with(|s| {
        if s.screen.held.is_some() {
            return;
        }
        if let Some(e) = s.screen.editor.as_mut() {
            e.fields.char_typed(host, c);
            e.error = None;
        } else if let Some((w, _)) = s.screen.search.as_mut() {
            // Mover el mapa con las letras no es buscar: la lista se queda donde está.
            if w.focused().is_some() {
                w.char_typed(host, c);
                s.screen.scroll = 0.0;
            }
        }
    });
    Flow::Cancel
}

// ---------------------------------------------------------------------------------------------
// HUD.

pub fn hud(host: &dyn ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
    if event.gui_hidden || host.current_screen().is_some() || host.mod_screen().is_some() || !flag(host, "hud") {
        return;
    }
    let Some((me, yaw)) = pose(host) else { return };
    // La cámara va suave entre ticks; el giro del jugador, a saltos.
    let (me, yaw) = host.camera().map_or((me, yaw), |c| ([c.position[0], me[1], c.position[2]], c.yaw));
    let options = Options {
        compass: flag(host, "hud_compass"),
        world: flag(host, "hud_world"),
        position: Position::from_index(host.setting_choice("hud_position").unwrap_or(0)),
    };
    with(|s| {
        let Some(atlas) = s.atlas.as_ref() else { return };
        let plan = hud::plan(&atlas.book, host.dimension(), me, yaw);
        hud::draw(&mut *event.batch, host, &s.lang, &plan, me, yaw, &options);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_round_trip() {
        let p = Prefs { mode: Mode::Biomes, grid: true, structures: false, panel: false, zoom: -1.5 };
        assert_eq!(Prefs::decode(&p.encode()), p);
        assert_eq!(Prefs::decode("zoom=x\nbasura"), Prefs::default());
    }

    #[test]
    fn a_hook_inside_another_does_not_block() {
        assert_eq!(with(|s| {
            s.clock = 7;
            with(|_| ())
        }), Some(None));
        assert_eq!(with(|s| s.clock), Some(7));
    }
}
