//! El hilo trabajador: lee, escribe, comprime y pinta sin parar el juego. Vive mientras se está en un
//! mundo; al salir se vacía la cola y se espera a que termine, así que nada queda a medio guardar.
use crate::paint::{self, Hood, Mode, Overview};
use crate::region::{Key, Region};
use crate::tiles::TileKey;
use std::collections::VecDeque;
use std::io::{self, ErrorKind, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

pub enum Source {
    /// Regiones con sus vecinas y la esquina de la tesela en la central.
    Detail(Hood, i32, i32),
    Overviews(Vec<Option<Arc<Overview>>>),
}

pub enum Job {
    Load { dim: u16, key: Key, path: PathBuf },
    /// Resumen de una región que está en memoria.
    Overview { dim: u16, key: Key, rev: u64, hood: Hood },
    /// Resumen de una región que solo está en el disco; `others` marca las vecinas que existen.
    OverviewOf { dim: u16, key: Key, path: PathBuf, others: u16 },
    Paint { tile: TileKey, sig: u64, source: Source },
    Save { dim: u16, key: Key, rev: u64, path: PathBuf, region: Arc<Region> },
    Text { what: What, path: PathBuf, text: String },
}

/// Qué archivo de texto se escribe, para saber cuál repetir si falla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Book,
    /// Las estructuras de una dimensión.
    Structures(u16),
}

impl Job {
    /// Los resúmenes pueden ser cientos: van detrás de todo lo demás.
    fn can_wait(&self) -> bool {
        matches!(self, Job::Overview { .. } | Job::OverviewOf { .. })
    }
}

#[derive(Debug)]
pub enum Loaded {
    Region(Box<Region>),
    Missing,
    /// Estaba dañada: se apartó con otro nombre y se empieza de cero.
    Damaged,
    /// No se pudo leer ahora (disco ocupado, permisos): no hay que tocar nada y reintentar.
    Failed,
}

pub enum Done {
    Loaded { dim: u16, key: Key, what: Loaded },
    Overview { dim: u16, key: Key, rev: u64, overview: Option<Arc<Overview>> },
    /// La región que había que resumir no está en el disco o se apartó por dañada.
    NoRegion { dim: u16, key: Key },
    Painted { tile: TileKey, sig: u64, rgba: Option<Vec<u8>> },
    Saved { dim: u16, key: Key, rev: u64, ok: bool },
    Wrote { what: What, ok: bool },
}

#[derive(Default)]
struct Queue {
    first: VecDeque<Job>,
    later: VecDeque<Job>,
    closing: bool,
}

pub struct Worker {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    done: Receiver<Done>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start() -> Worker {
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let (tx, done) = channel();
        let shared = queue.clone();
        let thread = std::thread::Builder::new().name("world_map_waypoints".into()).spawn(move || run(&shared, &tx)).ok();
        Worker { queue, done, thread }
    }

    pub fn send(&self, job: Job) {
        let mut q = self.queue.0.lock().unwrap_or_else(|e| e.into_inner());
        if job.can_wait() { q.later.push_back(job) } else { q.first.push_back(job) }
        drop(q);
        self.queue.1.notify_one();
    }

    pub fn poll(&self) -> Option<Done> {
        self.done.try_recv().ok()
    }

    /// Termina lo que haya que guardar, espera al hilo y devuelve lo que quedaba por recoger.
    pub fn finish(mut self) -> Vec<Done> {
        self.close();
        std::iter::from_fn(|| self.poll()).collect()
    }

    fn close(&mut self) {
        let Some(thread) = self.thread.take() else { return };
        {
            let mut q = self.queue.0.lock().unwrap_or_else(|e| e.into_inner());
            q.closing = true;
            q.later.clear();
            q.first.retain(|j| matches!(j, Job::Save { .. } | Job::Text { .. }));
        }
        self.queue.1.notify_all();
        let _ = thread.join();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.close();
    }
}

fn run(shared: &(Mutex<Queue>, Condvar), tx: &Sender<Done>) {
    loop {
        let job = {
            let mut q = shared.0.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(j) = q.first.pop_front() {
                    break j;
                }
                if q.closing {
                    return;
                }
                if let Some(j) = q.later.pop_front() {
                    break j;
                }
                q = shared.1.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        if let Some(d) = work(job) {
            let _ = tx.send(d);
        }
    }
}

fn work(job: Job) -> Option<Done> {
    match job {
        Job::Load { dim, key, path } => {
            let what = catch_unwind(AssertUnwindSafe(|| load(&path))).unwrap_or(Loaded::Failed);
            Some(Done::Loaded { dim, key, what })
        }
        Job::Overview { dim, key, rev, hood } => {
            let overview = catch_unwind(AssertUnwindSafe(|| Arc::new(Overview::of(&hood)))).ok();
            Some(Done::Overview { dim, key, rev, overview })
        }
        Job::OverviewOf { dim, key, path, others } => {
            let overview = catch_unwind(AssertUnwindSafe(|| match load(&path) {
                Loaded::Region(region) => {
                    let mut hood = Hood(Default::default(), others);
                    hood.0[4] = Some(Arc::new(*region));
                    Ok(Some(Arc::new(Overview::of(&hood))))
                }
                Loaded::Missing | Loaded::Damaged => Err(()),
                Loaded::Failed => Ok(None),
            }));
            Some(match overview {
                Ok(Err(())) => Done::NoRegion { dim, key },
                Ok(Ok(overview)) => Done::Overview { dim, key, rev: 0, overview },
                Err(_) => Done::Overview { dim, key, rev: 0, overview: None },
            })
        }
        Job::Paint { tile, sig, source } => {
            let mode: Mode = tile.mode;
            let rgba = catch_unwind(AssertUnwindSafe(|| match &source {
                Source::Detail(hood, x, z) => paint::detail_tile(hood, mode, tile.level, *x, *z),
                Source::Overviews(parts) => paint::overview_tile(parts, mode, tile.level),
            }));
            Some(Done::Painted { tile, sig, rgba: rgba.ok().flatten() })
        }
        Job::Save { dim, key, rev, path, region } => {
            let ok = catch_unwind(AssertUnwindSafe(|| write_patiently(&path, &region.encode()))).is_ok_and(|r| report(&path, r));
            Some(Done::Saved { dim, key, rev, ok })
        }
        Job::Text { what, path, text } => Some(Done::Wrote { what, ok: report(&path, write_patiently(&path, text.as_bytes())) }),
    }
}

pub fn report(path: &Path, r: io::Result<()>) -> bool {
    if let Err(e) = &r {
        eprintln!("[world_map_waypoints] no se pudo guardar {}: {e}", path.display());
    }
    r.is_ok()
}

fn load(path: &Path) -> Loaded {
    match std::fs::read(path) {
        Ok(bytes) => match Region::decode(&bytes) {
            Some(r) => Loaded::Region(Box::new(r)),
            None => match set_aside(path) {
                Ok(()) => Loaded::Damaged,
                Err(_) => Loaded::Failed,
            },
        },
        Err(e) if e.kind() == ErrorKind::NotFound => Loaded::Missing,
        Err(_) => Loaded::Failed,
    }
}

/// Aparta un archivo que no se entiende: nunca se borra ni se pisa.
pub fn set_aside(path: &Path) -> io::Result<()> {
    std::fs::rename(path, damaged_name(path)?)
}

/// Guarda una copia de un archivo que solo se entiende en parte.
pub fn keep_copy(path: &Path) -> io::Result<()> {
    std::fs::copy(path, damaged_name(path)?).map(drop)
}

fn damaged_name(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let to = (1..1000).map(|n| path.with_file_name(format!("{name}.damaged{n}"))).find(|p| !p.exists());
    let to = to.ok_or(io::Error::from(ErrorKind::AlreadyExists))?;
    eprintln!("[world_map_waypoints] {} está dañado: se conserva como {}", path.display(), to.display());
    Ok(to)
}

/// Lee un texto entero. `Ok(None)` si no existe; `Err` si existe pero ahora no se puede leer: entonces no
/// hay que escribir encima. El segundo valor dice si había bytes que no son texto.
pub fn read_text(path: &Path) -> io::Result<Option<(String, bool)>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(match String::from_utf8(bytes) {
            Ok(t) => (t, false),
            Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
        })),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Como `write_atomic`, insistiendo un poco: un antivirus o una copia de seguridad pueden tener el
/// archivo cogido un momento.
pub fn write_patiently(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut last = write_atomic(path, bytes);
    for _ in 0..4 {
        if last.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
        last = write_atomic(path, bytes);
    }
    last
}

/// Escribe en un archivo aparte y lo cambia de golpe: un corte de luz deja el viejo o el nuevo, no medio.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_file_name(format!("{}.tmp", path.file_name().unwrap_or_default().to_string_lossy()));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_data()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::region::tests::flat;

    pub fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wmw-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn closing_writes_everything_pending() {
        let dir = temp("cierre");
        let mut r = Region::default();
        r.put(0, 0, &flat(0x112233, 64, 0, "p"));
        let r = Arc::new(r);
        let w = Worker::start();
        for i in 0..12 {
            w.send(Job::Save { dim: 0, key: (i, 0), rev: 1, path: dir.join(crate::region::file_name((i, 0))), region: r.clone() });
        }
        w.send(Job::Text { what: What::Book, path: dir.join("waypoints.txt"), text: "hola".into() });
        w.finish();
        for i in 0..12 {
            let p = dir.join(crate::region::file_name((i, 0)));
            assert!(matches!(load(&p), Loaded::Region(x) if *x == *r));
        }
        assert_eq!(std::fs::read_to_string(dir.join("waypoints.txt")).unwrap(), "hola");
        assert!(std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let dir = temp("danado");
        let p = dir.join("r.0.0.wmw");
        assert!(matches!(load(&p), Loaded::Missing));
        write_atomic(&p, b"WMW2basura").unwrap();
        assert!(matches!(load(&p), Loaded::Damaged));
        assert!(!p.exists());
        assert_eq!(std::fs::read(dir.join("r.0.0.wmw.damaged1")).unwrap(), b"WMW2basura");
        let _ = std::fs::remove_dir_all(dir);
    }
}
