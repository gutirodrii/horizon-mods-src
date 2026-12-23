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
    Text { path: PathBuf, text: String },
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
    Painted { tile: TileKey, sig: u64, rgba: Option<Vec<u8>> },
    Saved { dim: u16, key: Key, rev: u64, ok: bool },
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

    /// Termina lo que haya que guardar y espera al hilo.
    pub fn finish(mut self) {
        self.close();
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
            let overview = catch_unwind(AssertUnwindSafe(|| {
                let region = Region::decode(&std::fs::read(&path).ok()?)?;
                let mut hood = Hood(Default::default(), others);
                hood.0[4] = Some(Arc::new(region));
                Some(Arc::new(Overview::of(&hood)))
            }));
            Some(Done::Overview { dim, key, rev: 0, overview: overview.ok().flatten() })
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
            let ok = catch_unwind(AssertUnwindSafe(|| write_atomic(&path, &region.encode()))).is_ok_and(|r| report(&path, r));
            Some(Done::Saved { dim, key, rev, ok })
        }
        Job::Text { path, text } => {
            report(&path, write_atomic(&path, text.as_bytes()));
            None
        }
    }
}

fn report(path: &Path, r: io::Result<()>) -> bool {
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
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for n in 1..1000 {
        let to = path.with_file_name(format!("{name}.damaged{n}"));
        if !to.exists() {
            eprintln!("[world_map_waypoints] {} está dañado: se aparta como {}", path.display(), to.display());
            return std::fs::rename(path, to);
        }
    }
    Err(io::Error::from(ErrorKind::AlreadyExists))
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
        w.send(Job::Text { path: dir.join("waypoints.txt"), text: "hola".into() });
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
