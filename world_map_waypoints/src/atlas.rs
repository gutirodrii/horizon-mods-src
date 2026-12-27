//! El mapa de un mundo: qué regiones hay en memoria y en el disco, qué falta por guardar y qué necesita
//! cada tesela. No llama al juego; el disco y la pintura pasan por el hilo trabajador.
//!
//! Regla de oro: nunca se escribe en una región sin haber leído antes la del disco o saber que no
//! existe. Mientras se lee, los chunks nuevos esperan. Con los marcadores y las estructuras, igual: si su
//! archivo no se puede leer, lo nuevo se queda en memoria hasta que se pueda sumar a lo que había.
use crate::paint::{self, Hood, Overview, OVERVIEW_LEVEL};
use crate::region::{self, ChunkScan, Key, Region};
use crate::structures::{self, Structure};
use crate::tiles::TileKey;
use crate::waypoints::{self, Book};
use crate::worker::{self, Done, Job, Loaded, Source, What, Worker};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Regiones completas en memoria (medio MiB cada una).
const MAX_REGIONS: usize = 110;
const MAX_OVERVIEWS: usize = 1600;
/// Resúmenes pedidos a la vez.
const MAX_OVERVIEW_JOBS: usize = 24;
/// Ticks entre dos resúmenes de la misma región.
const OVERVIEW_EVERY: u64 = 30;
/// Ticks antes de volver a intentar una lectura fallida.
const RETRY: u64 = 100;

#[derive(Default)]
struct Slot {
    region: Arc<Region>,
    rev: u64,
    saved: u64,
    /// Revisión que se está escribiendo.
    saving: Option<u64>,
    used: u64,
}

#[derive(Default)]
struct OverviewSlot {
    overview: Option<Arc<Overview>>,
    /// Revisión de la región de la que salió (0 = del disco).
    from: u64,
    stamp: u64,
    pending: bool,
    /// La región cambió y salió de memoria mientras se resumía: el resultado ya no vale.
    outdated: bool,
    /// No volver a intentarlo antes de este tick (falló).
    retry: u64,
    at: u64,
    used: u64,
}

pub struct Dim {
    pub id: String,
    dir: PathBuf,
    pub structures: Vec<Structure>,
    structures_dirty: bool,
    /// `structures.txt` existe pero no se pudo leer.
    structures_locked: bool,
    /// Regiones que tienen archivo.
    on_disk: HashSet<Key>,
    regions: HashMap<Key, Slot>,
    overviews: HashMap<Key, OverviewSlot>,
    loading: HashSet<Key>,
    retry_at: HashMap<Key, u64>,
    waiting: HashMap<Key, Vec<((i32, i32), Box<ChunkScan>)>>,
}

pub struct Atlas {
    dir: PathBuf,
    worker: Worker,
    dims: Vec<Dim>,
    stamp: u64,
    overview_jobs: usize,
    pub book: Book,
    book_dirty: bool,
    /// `waypoints.txt` existe pero no se pudo leer: `book` solo tiene lo creado desde entonces.
    book_locked: bool,
}

/// Lo que falta para pintar una tesela.
pub enum Want {
    /// Aún no hay nada con qué pintarla.
    Wait,
    /// No hay nada explorado ahí.
    Nothing,
    Ready(u64),
}

/// `minecraft:the_nether` ↔ `minecraft+the_nether`: distinto para cada dimensión y se puede deshacer.
pub fn dimension_folder(id: &str) -> String {
    id.replace(':', "+").replace('/', "=")
}

fn folder_dimension(name: &str) -> Option<String> {
    name.contains('+').then(|| name.replace('+', ":").replace('=', "/"))
}

fn mix(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29)
}

impl Dim {
    fn open(id: &str, dir: PathBuf) -> Dim {
        let on_disk = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .filter_map(|e| region::parse_file_name(&e.ok()?.file_name().to_string_lossy()))
            .collect();
        let mut d = Dim {
            id: id.to_owned(),
            dir,
            structures: Vec::new(),
            structures_dirty: false,
            structures_locked: true,
            on_disk,
            regions: HashMap::new(),
            overviews: HashMap::new(),
            loading: HashSet::new(),
            retry_at: HashMap::new(),
            waiting: HashMap::new(),
        };
        d.unlock_structures();
        d
    }

    fn structures_path(&self) -> PathBuf {
        self.dir.join("structures.txt")
    }

    /// Lee las estructuras guardadas, si aún no se pudo, y les suma las vistas entre tanto.
    fn unlock_structures(&mut self) -> bool {
        if self.structures_locked
            && let Ok(stored) = worker::read_text(&self.structures_path())
        {
            self.structures_locked = false;
            let seen = std::mem::take(&mut self.structures);
            self.structures = stored.map(|(t, _)| structures::decode(&t)).unwrap_or_default();
            for s in seen {
                self.structures_dirty |= structures::add(&mut self.structures, s);
            }
        }
        !self.structures_locked
    }

    fn exists(&self, key: Key) -> bool {
        self.regions.contains_key(&key) || self.on_disk.contains(&key) || self.waiting.contains_key(&key)
    }

    /// ¿Tiene algo explorado?
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty() && self.on_disk.is_empty()
    }

    fn hood(&self, key: Key) -> Hood {
        let mut h = Hood::default();
        for (i, slot) in h.0.iter_mut().enumerate() {
            let k = (key.0 + i as i32 % 3 - 1, key.1 + i as i32 / 3 - 1);
            match self.regions.get(&k) {
                Some(s) => *slot = Some(s.region.clone()),
                None if self.exists(k) => h.1 |= 1 << i,
                None => {}
            }
        }
        h
    }
}

impl Atlas {
    /// Abre (sin leer aún las regiones) el mapa guardado en `dir`.
    pub fn open(dir: PathBuf) -> Atlas {
        let mut dims: Vec<Dim> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let e = e.ok()?;
                let id = folder_dimension(&e.file_name().to_string_lossy())?;
                e.path().is_dir().then(|| Dim::open(&id, e.path()))
            })
            .collect();
        dims.sort_by(|a, b| a.id.cmp(&b.id));
        let mut a = Atlas {
            dir,
            worker: Worker::start(),
            dims,
            stamp: 0,
            overview_jobs: 0,
            book: Book { next_id: provisional_id(), ..Book::default() },
            book_dirty: false,
            book_locked: true,
        };
        a.unlock_book();
        a
    }

    fn book_path(&self) -> PathBuf {
        self.dir.join("waypoints.txt")
    }

    /// Lee los marcadores guardados, si aún no se pudo, y les suma los creados entre tanto.
    fn unlock_book(&mut self) -> bool {
        if self.book_locked {
            match load_book(&self.book_path()) {
                Ok((stored, clean)) => {
                    self.book_locked = false;
                    let made = std::mem::replace(&mut self.book, stored);
                    self.book_dirty |= !clean || !made.list.is_empty();
                    self.book.absorb(made);
                }
                Err(e) => eprintln!("[world_map_waypoints] no se pueden leer los marcadores, se reintenta: {e}"),
            }
        }
        !self.book_locked
    }

    pub fn dims(&self) -> &[Dim] {
        &self.dims
    }

    pub fn find(&self, id: &str) -> Option<u16> {
        self.dims.iter().position(|d| d.id == id).map(|i| i as u16)
    }

    pub fn dim(&mut self, id: &str) -> u16 {
        self.find(id).unwrap_or_else(|| {
            self.dims.push(Dim::open(id, self.dir.join(dimension_folder(id))));
            (self.dims.len() - 1) as u16
        })
    }

    fn next_stamp(&mut self) -> u64 {
        self.stamp += 1;
        self.stamp
    }

    /// Guarda los marcadores ya, en el hilo trabajador.
    pub fn save_book(&mut self) {
        self.book_dirty = true;
        if self.unlock_book() {
            self.book_dirty = false;
            self.worker.send(Job::Text { what: What::Book, path: self.book_path(), text: waypoints::encode(&self.book) });
        }
    }

    pub fn touch_book(&mut self) {
        self.book_dirty = true;
    }

    fn request(&mut self, dim: u16, key: Key, now: u64) {
        let d = &mut self.dims[usize::from(dim)];
        if d.regions.contains_key(&key) || d.loading.contains(&key) || d.retry_at.get(&key).is_some_and(|t| now < *t) {
            return;
        }
        if d.on_disk.contains(&key) {
            d.loading.insert(key);
            self.worker.send(Job::Load { dim, key, path: d.dir.join(region::file_name(key)) });
        } else if d.waiting.contains_key(&key) {
            self.install(dim, key, Region::default(), now);
        }
    }

    fn install(&mut self, dim: u16, key: Key, region: Region, now: u64) {
        let rev = self.next_stamp();
        let d = &mut self.dims[usize::from(dim)];
        d.regions.insert(key, Slot { region: Arc::new(region), rev, saved: rev, saving: None, used: now });
        for (chunk, scan) in d.waiting.remove(&key).unwrap_or_default() {
            self.put(dim, key, chunk, &scan, now);
        }
    }

    fn put(&mut self, dim: u16, key: Key, chunk: (i32, i32), scan: &ChunkScan, now: u64) {
        let stamp = self.stamp + 1;
        let Some(slot) = self.dims[usize::from(dim)].regions.get_mut(&key) else { return };
        slot.used = now;
        if Arc::make_mut(&mut slot.region).put(chunk.0 & (region::CHUNKS - 1), chunk.1 & (region::CHUNKS - 1), scan) {
            slot.rev = stamp;
            self.stamp = stamp;
        }
    }

    /// Apunta un chunk recién visto.
    pub fn put_chunk(&mut self, dim: u16, chunk: (i32, i32), scan: ChunkScan, now: u64) {
        let key = region::of_chunk(chunk);
        let d = &mut self.dims[usize::from(dim)];
        if d.regions.contains_key(&key) {
            self.put(dim, key, chunk, &scan, now);
        } else {
            let w = d.waiting.entry(key).or_default();
            w.retain(|(c, _)| *c != chunk);
            w.push((chunk, Box::new(scan)));
            self.request(dim, key, now);
        }
    }

    /// Altura y bioma de una columna, si está explorada y en memoria.
    pub fn column(&self, dim: u16, x: i32, z: i32) -> Option<(region::Column, &str)> {
        let r = &self.dims[usize::from(dim)].regions.get(&region::of_block(x, z))?.region;
        let c = r.column(x & (region::SIZE - 1), z & (region::SIZE - 1))?;
        Some((c, r.biome_id(c.biome)))
    }

    /// Pide la región de un bloque (para saber su altura aunque se mire de lejos).
    pub fn ask_block(&mut self, dim: u16, x: i32, z: i32, now: u64) {
        let key = region::of_block(x, z);
        if let Some(s) = self.dims[usize::from(dim)].regions.get_mut(&key) {
            s.used = now;
        } else {
            self.request(dim, key, now);
        }
    }

    pub fn add_structure(&mut self, dim: &str, s: Structure) {
        let ix = self.dim(dim);
        let d = &mut self.dims[usize::from(ix)];
        if structures::add(&mut d.structures, s) {
            d.structures_dirty = true;
        }
    }

    // --- Teselas ------------------------------------------------------------------------------

    fn detail_region(tile: &TileKey) -> (Key, i32, i32) {
        let side = paint::tile_blocks(tile.level);
        let (x, z) = (tile.x * side, tile.z * side);
        let key = region::of_block(x, z);
        (key, x - key.0 * region::SIZE, z - key.1 * region::SIZE)
    }

    fn overview_keys(tile: &TileKey) -> impl Iterator<Item = Key> + use<> {
        let n = paint::regions_across(tile.level);
        let (x, z) = (tile.x * n, tile.z * n);
        (0..n * n).map(move |i| (x + i % n, z + i / n))
    }

    /// Prepara lo que necesita una tesela a la vista y dice si ya se puede pintar.
    pub fn want(&mut self, tile: &TileKey, now: u64) -> Want {
        if tile.level < OVERVIEW_LEVEL {
            let (key, x, z) = Self::detail_region(tile);
            if !self.dims[usize::from(tile.dim)].exists(key) {
                return Want::Nothing;
            }
            // Las vecinas solo hacen falta si la tesela toca ese borde.
            let side = paint::tile_blocks(tile.level);
            let mut sig = 0;
            for i in 0..9 {
                let (dx, dz) = (i % 3 - 1, i / 3 - 1);
                let edge = |d: i32, at: i32| d == 0 || (d < 0 && at == 0) || (d > 0 && at + side == region::SIZE);
                if !edge(dx, x) || !edge(dz, z) {
                    continue;
                }
                let k = (key.0 + dx, key.1 + dz);
                self.request(tile.dim, k, now);
                if let Some(s) = self.dims[usize::from(tile.dim)].regions.get_mut(&k) {
                    s.used = now;
                    sig = mix(sig, s.rev);
                } else {
                    sig = mix(sig, 0);
                }
            }
            return if self.dims[usize::from(tile.dim)].regions.contains_key(&key) { Want::Ready(sig) } else { Want::Wait };
        }
        let (mut any, mut ready, mut sig) = (false, false, 0);
        for key in Self::overview_keys(tile) {
            if !self.dims[usize::from(tile.dim)].exists(key) {
                sig = mix(sig, 0);
                continue;
            }
            any = true;
            self.refresh_overview(tile.dim, key, now);
            let stamp = self.dims[usize::from(tile.dim)].overviews.get(&key).filter(|o| o.overview.is_some()).map_or(0, |o| o.stamp);
            ready |= stamp != 0;
            sig = mix(sig, stamp);
        }
        match (any, ready) {
            (false, _) => Want::Nothing,
            (true, false) => Want::Wait,
            (true, true) => Want::Ready(sig),
        }
    }

    fn refresh_overview(&mut self, dim: u16, key: Key, now: u64) {
        let d = &mut self.dims[usize::from(dim)];
        let rev = d.regions.get(&key).map(|s| s.rev);
        let o = d.overviews.entry(key).or_default();
        o.used = now;
        let stale = match rev {
            Some(r) => o.from != r,
            None => o.stamp == 0,
        };
        if o.pending || !stale || now < o.retry || (o.stamp != 0 && now < o.at + OVERVIEW_EVERY) || self.overview_jobs >= MAX_OVERVIEW_JOBS {
            return;
        }
        if rev.is_none() && !d.on_disk.contains(&key) {
            return;
        }
        o.pending = true;
        self.overview_jobs += 1;
        let hood = d.hood(key);
        self.worker.send(match rev {
            Some(rev) => Job::Overview { dim, key, rev, hood },
            None => {
                let others = hood.1 | hood.0.iter().enumerate().fold(0, |m, (i, r)| m | u16::from(r.is_some()) << i);
                Job::OverviewOf { dim, key, path: d.dir.join(region::file_name(key)), others }
            }
        });
    }

    pub fn paint(&mut self, tile: TileKey, sig: u64) {
        let d = &self.dims[usize::from(tile.dim)];
        let source = if tile.level < OVERVIEW_LEVEL {
            let (key, x, z) = Self::detail_region(&tile);
            Source::Detail(d.hood(key), x, z)
        } else {
            Source::Overviews(Self::overview_keys(&tile).map(|k| d.overviews.get(&k).and_then(|o| o.overview.clone())).collect())
        };
        self.worker.send(Job::Paint { tile, sig, source });
    }

    /// Recoge lo que terminó el hilo; devuelve hasta `max` teselas pintadas.
    #[allow(clippy::type_complexity)]
    pub fn collect(&mut self, now: u64, max: usize) -> Vec<(TileKey, u64, Option<Vec<u8>>)> {
        let mut out = Vec::new();
        while out.len() < max {
            let Some(done) = self.worker.poll() else { break };
            match done {
                Done::Painted { tile, sig, rgba } => out.push((tile, sig, rgba)),
                Done::Loaded { dim, key, what } => {
                    let d = &mut self.dims[usize::from(dim)];
                    d.loading.remove(&key);
                    match what {
                        Loaded::Region(r) => self.install(dim, key, *r, now),
                        Loaded::Missing | Loaded::Damaged => {
                            d.on_disk.remove(&key);
                            self.install(dim, key, Region::default(), now);
                        }
                        Loaded::Failed => {
                            d.retry_at.insert(key, now + RETRY);
                        }
                    }
                }
                Done::Overview { dim, key, rev, overview } => {
                    self.overview_jobs = self.overview_jobs.saturating_sub(1);
                    let stamp = self.next_stamp();
                    let overviews = &mut self.dims[usize::from(dim)].overviews;
                    let o = overviews.entry(key).or_default();
                    if o.outdated {
                        overviews.remove(&key);
                        continue;
                    }
                    o.pending = false;
                    o.at = now;
                    if overview.is_none() {
                        o.retry = now + RETRY;
                        continue;
                    }
                    o.stamp = stamp;
                    if rev != 0 || o.from == 0 {
                        o.from = rev;
                        o.overview = overview.or(o.overview.take());
                    }
                }
                Done::NoRegion { dim, key } => {
                    self.overview_jobs = self.overview_jobs.saturating_sub(1);
                    let d = &mut self.dims[usize::from(dim)];
                    d.overviews.remove(&key);
                    if !d.regions.contains_key(&key) {
                        d.on_disk.remove(&key);
                    }
                }
                // Si no se pudo escribir, se repite al guardar la próxima vez.
                Done::Wrote { what: What::Book, ok } => self.book_dirty |= !ok,
                Done::Wrote { what: What::Structures(dim), ok } => self.dims[usize::from(dim)].structures_dirty |= !ok,
                Done::Saved { dim, key, rev, ok } => {
                    if let Some(s) = self.dims[usize::from(dim)].regions.get_mut(&key) {
                        if s.saving == Some(rev) {
                            s.saving = None;
                        }
                        if ok {
                            s.saved = s.saved.max(rev);
                        }
                    }
                }
            }
        }
        out
    }

    // --- Guardar y soltar ---------------------------------------------------------------------

    /// Manda a escribir todo lo que cambió.
    pub fn save(&mut self) {
        for (ix, d) in self.dims.iter_mut().enumerate() {
            for (key, s) in &mut d.regions {
                if s.rev != s.saved && s.saving != Some(s.rev) {
                    s.saving = Some(s.rev);
                    d.on_disk.insert(*key);
                    self.worker.send(Job::Save {
                        dim: ix as u16,
                        key: *key,
                        rev: s.rev,
                        path: d.dir.join(region::file_name(*key)),
                        region: s.region.clone(),
                    });
                }
            }
            if d.unlock_structures() && std::mem::take(&mut d.structures_dirty) {
                let (what, path) = (What::Structures(ix as u16), d.structures_path());
                self.worker.send(Job::Text { what, path, text: structures::encode(&d.structures) });
            }
        }
        if self.book_dirty {
            self.save_book();
        }
    }

    /// Libera las regiones que hace más que no se usan y ya están guardadas.
    pub fn trim(&mut self, now: u64) {
        self.unlock_book();
        let mut idle: Vec<(u64, usize, Key)> = Vec::new();
        let mut total = 0;
        for (ix, d) in self.dims.iter().enumerate() {
            total += d.regions.len();
            idle.extend(
                d.regions
                    .iter()
                    .filter(|(_, s)| s.rev == s.saved && s.saving.is_none() && s.used + 40 < now)
                    .map(|(k, s)| (s.used, ix, *k)),
            );
        }
        if total > MAX_REGIONS {
            idle.sort_unstable();
            for (_, ix, key) in idle.into_iter().take(total - MAX_REGIONS) {
                let d = &mut self.dims[ix];
                let rev = d.regions.remove(&key).map(|s| s.rev);
                // Un resumen de antes del último cambio no se podría distinguir de uno bueno.
                if let Some(o) = d.overviews.get_mut(&key).filter(|o| Some(o.from) != rev || o.pending) {
                    if o.pending {
                        o.outdated = true;
                    } else {
                        d.overviews.remove(&key);
                    }
                }
            }
        }
        for d in &mut self.dims {
            if d.overviews.len() > MAX_OVERVIEWS {
                d.overviews.retain(|_, o| o.pending || o.used + 200 > now);
            }
        }
    }

    /// Guarda todo y espera a que esté en el disco.
    pub fn close(mut self) {
        // Lo que aún esperaba a leer su región se suma si da tiempo a leerla.
        for _ in 0..200 {
            if self.dims.iter().all(|d| d.waiting.is_empty() || d.loading.is_empty()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.collect(0, usize::MAX);
        }
        self.save();
        // Último intento con lo que no se pudo escribir: después ya no hay otro.
        let Atlas { worker, book, mut book_dirty, book_locked, mut dims, dir, .. } = self;
        for done in worker.finish() {
            match done {
                Done::Wrote { what: What::Book, ok } => book_dirty = !ok,
                Done::Wrote { what: What::Structures(d), ok } => dims[usize::from(d)].structures_dirty = !ok,
                Done::Saved { dim, key, rev, ok: true } => {
                    if let Some(s) = dims[usize::from(dim)].regions.get_mut(&key) {
                        s.saved = s.saved.max(rev);
                    }
                }
                _ => {}
            }
        }
        let write = |path: PathBuf, bytes: &[u8]| worker::report(&path, worker::write_patiently(&path, bytes));
        if book_dirty && !book_locked {
            write(dir.join("waypoints.txt"), waypoints::encode(&book).as_bytes());
        }
        for d in &dims {
            if d.structures_dirty && !d.structures_locked {
                write(d.structures_path(), structures::encode(&d.structures).as_bytes());
            }
            for (key, s) in d.regions.iter().filter(|(_, s)| s.rev != s.saved) {
                write(d.dir.join(region::file_name(*key)), &s.region.encode());
            }
        }
    }
}

/// Primer id de los marcadores creados sin haber podido leer los guardados: lejos de los que ya existan,
/// para que editar uno nunca pise otro.
fn provisional_id() -> u32 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    1_000_000_000 + (secs % 2_000_000_000) as u32
}

/// Los marcadores guardados y si su archivo estaba entero. De uno dañado se saca lo que se entienda y se
/// conserva una copia; si no se puede leer (o copiar) ahora, `Err`: no hay que escribir encima.
fn load_book(path: &Path) -> std::io::Result<(Book, bool)> {
    let Some((text, garbled)) = worker::read_text(path)? else { return Ok((Book::default(), true)) };
    let (book, whole) = waypoints::decode_checked(&text);
    let clean = whole && !garbled;
    if !clean {
        worker::keep_copy(path)?;
    }
    Ok((book, clean))
}

/// Nombre de carpeta para un servidor: legible y distinto para cada dirección.
pub fn server_folder(address: &str) -> String {
    let mut out = String::from("mp_");
    for b in address.trim().to_ascii_lowercase().bytes() {
        match b {
            b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' => out.push(char::from(b)),
            b':' => out.push('+'),
            _ => out.push_str(&format!("%{b:02x}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::Mode;
    use crate::region::tests::flat;
    use crate::worker::tests::temp;
    use std::time::Duration;

    fn tile(level: u8, x: i32, z: i32) -> TileKey {
        TileKey { dim: 0, mode: Mode::Terrain, level, x, z }
    }

    /// Avanza hasta que `f` diga que ya está.
    fn until(a: &mut Atlas, now: &mut u64, mut f: impl FnMut(&mut Atlas, u64) -> bool) {
        for _ in 0..2000 {
            *now += 1;
            if f(a, *now) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("no llega");
    }

    #[test]
    fn what_is_explored_comes_back_after_closing() {
        let dir = temp("atlas");
        let mut a = Atlas::open(dir.clone());
        let d = a.dim("minecraft:the_nether");
        a.put_chunk(d, (-1, 20), flat(0x112233, 40, 0, "minecraft:crimson_forest"), 1);
        a.add_structure("minecraft:the_nether", Structure::at("minecraft:fortress", [1, 2, 3]));
        let id = a.book.fresh_id();
        a.book.upsert(waypoints::Waypoint::new(id, "Casa", [1, 2, 3], "minecraft:overworld"));
        a.save_book();
        a.close();

        // Otra sesión: se añade un chunk vecino sin haber mirado el anterior.
        let mut a = Atlas::open(dir.clone());
        assert_eq!(a.book.list[0].name, "Casa");
        let d = a.find("minecraft:the_nether").unwrap();
        assert_eq!(a.dims()[0].structures.len(), 1);
        a.put_chunk(d, (-2, 20), flat(0x445566, 50, 0, "minecraft:nether_wastes"), 1);
        a.close();

        let mut a = Atlas::open(dir.clone());
        let mut now = 0;
        a.ask_block(0, -1, 320, 0);
        until(&mut a, &mut now, |a, now| {
            a.collect(now, 9);
            a.column(0, -1, 320).is_some()
        });
        assert_eq!(a.column(0, -1, 320).unwrap().0.height, 40, "lo de la primera sesión sigue ahí");
        let (c, biome) = a.column(0, -17, 320).unwrap();
        assert_eq!((c.height, biome), (50, "minecraft:nether_wastes"));
        assert!(a.column(0, 0, 320).is_none());
        drop(a);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_region_is_set_aside_and_the_map_goes_on() {
        let dir = temp("roto");
        let f = dir.join("minecraft+overworld").join("r.0.0.wmw");
        worker::write_atomic(&f, b"nada").unwrap();
        let mut a = Atlas::open(dir.clone());
        a.put_chunk(0, (0, 0), flat(0x112233, 70, 0, "p"), 1);
        a.close();
        assert!(Region::decode(&std::fs::read(&f).unwrap()).unwrap().is_explored(0, 0));
        assert_eq!(std::fs::read(f.with_file_name("r.0.0.wmw.damaged1")).unwrap(), b"nada");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn tiles_near_and_far_get_painted_from_disk() {
        let dir = temp("teselas");
        let mut a = Atlas::open(dir.clone());
        let d = a.dim("minecraft:overworld");
        for i in 0..256 {
            a.put_chunk(d, (i % 16, i / 16), flat(0x336699, 64, 0, "p"), 1);
        }
        a.close();
        let mut a = Atlas::open(dir.clone());
        let mut now = 0;
        for t in [tile(0, 1, 1), tile(1, 0, 0), tile(2, 0, 0), tile(4, 0, 0)] {
            let mut sig = 0;
            until(&mut a, &mut now, |a, now| {
                a.collect(now, 9);
                match a.want(&t, now) {
                    Want::Ready(s) => {
                        sig = s;
                        true
                    }
                    Want::Wait => false,
                    Want::Nothing => panic!("hay datos"),
                }
            });
            a.paint(t, sig);
            let mut got = None;
            until(&mut a, &mut now, |a, now| {
                got = a.collect(now, 9).pop();
                got.is_some()
            });
            let (k, s, rgba) = got.unwrap();
            assert_eq!((k, s), (t, sig));
            assert_eq!(&rgba.unwrap()[(2 + 2 * 128) * 4..][..4], &[0x33, 0x66, 0x99, 0xFF], "nivel {}", t.level);
        }
        assert!(matches!(a.want(&tile(0, 9, 9), 1), Want::Nothing));
        assert!(matches!(a.want(&tile(3, 5, 5), 1), Want::Nothing));
        drop(a);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn old_regions_are_released_only_once_saved() {
        let dir = temp("memoria");
        let mut a = Atlas::open(dir.clone());
        a.dim("minecraft:overworld");
        for i in 0..MAX_REGIONS as i32 + 20 {
            a.put_chunk(0, (i * 16, 0), flat(1, 64, 0, "p"), i as u64);
        }
        a.trim(10_000);
        assert_eq!(a.dims()[0].regions.len(), MAX_REGIONS + 20, "sin guardar no se suelta nada");
        a.save();
        let mut now = 10_000;
        until(&mut a, &mut now, |a, now| {
            a.collect(now, 9);
            a.trim(now);
            a.dims()[0].regions.len() == MAX_REGIONS
        });
        a.close();
        let mut files = 0;
        for e in std::fs::read_dir(dir.join("minecraft+overworld")).unwrap() {
            assert!(Region::decode(&std::fs::read(e.unwrap().path()).unwrap()).is_some());
            files += 1;
        }
        assert_eq!(files, MAX_REGIONS + 20, "todas en el disco");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn folders_do_not_collide() {
        assert_eq!(folder_dimension(&dimension_folder("mod:a/b_c")).as_deref(), Some("mod:a/b_c"));
        assert_eq!(folder_dimension("waypoints.txt"), None);
        assert_eq!(server_folder("Play.Example.com:25565"), "mp_play.example.com+25565");
        assert_ne!(server_folder("a_b"), server_folder("a/b"));
    }

    /// Un archivo que otro programa tiene cogido (antivirus, sincronización).
    #[cfg(windows)]
    fn lock(path: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(path).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn an_unreadable_book_is_never_overwritten() {
        let dir = temp("red1");
        let mut a = Atlas::open(dir.clone());
        let id = a.book.fresh_id();
        a.book.upsert(waypoints::Waypoint::new(id, "Casa", [1, 2, 3], "minecraft:overworld"));
        a.save_book();
        a.close();
        let held = lock(&dir.join("waypoints.txt"));
        let mut a = Atlas::open(dir.clone());
        drop(held);
        let id = a.book.fresh_id();
        a.book.upsert(waypoints::Waypoint::new(id, "Mina", [1, 2, 3], "minecraft:overworld"));
        a.save_book();
        a.close();
        let names: Vec<String> = Atlas::open(dir.clone()).book.list.iter().map(|w| w.name.clone()).collect();
        assert_eq!(names.len(), 2, "queda {names:?}");
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_write_is_repeated() {
        let dir = temp("red2");
        let mut a = Atlas::open(dir.clone());
        a.save_book();
        until(&mut a, &mut 0, |_, _| dir.join("waypoints.txt").exists());
        let held = lock(&dir.join("waypoints.txt"));
        let id = a.book.fresh_id();
        a.book.upsert(waypoints::Waypoint::new(id, "Casa", [1, 2, 3], "minecraft:overworld"));
        a.save_book();
        std::thread::sleep(Duration::from_millis(400));
        drop(held);
        a.close();
        assert_eq!(Atlas::open(dir.clone()).book.list.len(), 1, "el marcador no llegó al disco");
    }

    #[test]
    fn an_old_overview_does_not_outlive_its_region() {
        let dir = temp("red3");
        let mut a = Atlas::open(dir.clone());
        a.dim("minecraft:overworld");
        let mut now = 1;
        let far = tile(2, 0, 0);
        let pixel = |a: &mut Atlas, now: &mut u64| {
            let mut sig = 0;
            until(a, now, |a, now| { a.collect(now, 9); match a.want(&far, now) { Want::Ready(s) => { sig = s; true } _ => false } });
            a.paint(far, sig);
            let mut got = None;
            until(a, now, |a, now| { got = a.collect(now, 9).pop(); got.is_some() });
            got.unwrap().2.unwrap()[(2 + 2 * 128) * 4]
        };
        a.put_chunk(0, (0, 0), flat(0x202020, 64, 0, "p"), now);
        assert_eq!(pixel(&mut a, &mut now), 0x20);
        // Se edita de cerca y la región sale de memoria antes de volver a mirar de lejos.
        a.put_chunk(0, (0, 0), flat(0xE0E0E0, 64, 0, "p"), now);
        a.save();
        for i in 1..MAX_REGIONS as i32 + 5 { a.put_chunk(0, (i * 16, 0), flat(1, 64, 0, "p"), now + 500); }
        until(&mut a, &mut now, |a, now| { a.collect(now, 9); a.trim(now + 100); !a.dims()[0].regions.contains_key(&(0, 0)) });
        now += 500;
        for _ in 0..50 { now += 10; a.collect(now, 9); a.want(&far, now); std::thread::sleep(Duration::from_millis(5)); }
        assert_eq!(pixel(&mut a, &mut now), 0xE0, "de lejos se sigue viendo lo viejo");
    }
}
