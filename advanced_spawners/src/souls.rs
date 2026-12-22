//! Extracción de almas: contadores globales de huevos y su persistencia.
use mod_api::{AttachmentCodec, AttachmentError, AttachmentType, Compound, Holder, ServerHost, Tag};
use std::collections::BTreeMap as HashMap;
use std::sync::Mutex;

struct State {
    counts: HashMap<String, u32>,
    loaded: bool,
    dirty: bool,
    rng: u64,
}

static STATE: Mutex<State> = Mutex::new(State { counts: HashMap::new(), loaded: false, dirty: false, rng: 0 });

static SAVED: AttachmentType<Vec<(String, i32)>> = AttachmentType {
    namespace: "advanced_spawners",
    name: "egg_counters",
    default: Vec::new,
    codec: Some(AttachmentCodec {
        encode: |v| Ok(v.iter().map(|(k, n)| (k.as_str().into(), Tag::Int(*n))).collect::<Compound>()),
        decode: |c: &Compound| {
            Ok(c.iter()
                .filter_map(|(k, v)| match v {
                    Tag::Int(n) => Some((k.to_string_lossy(), *n)),
                    _ => None,
                })
                .collect())
        },
    }),
    copy_on_death: false,
    sync: false,
};

fn next_f64(s: &mut State) -> f64 {
    if s.rng == 0 {
        s.rng = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
    }
    s.rng ^= s.rng << 13;
    s.rng ^= s.rng >> 7;
    s.rng ^= s.rng << 17;
    (s.rng >> 11) as f64 / (1u64 << 53) as f64
}

/// Tira el dado para `key`; si sale, sube su contador y devuelve `true`.
pub fn roll(key: &str) -> bool {
    let mut s = STATE.lock().unwrap();
    let previous = s.counts.get(key).copied().unwrap_or(0);
    if next_f64(&mut s) < crate::rules::egg_chance(previous) {
        s.counts.insert(key.to_owned(), previous + 1);
        s.dirty = true;
        true
    } else {
        false
    }
}

/// Carga y guarda los contadores en el nivel principal. Se llama cada tick del servidor.
pub fn sync(host: &mut dyn ServerHost) {
    if host.dimension() != "minecraft:overworld" {
        return;
    }
    let (loaded, dirty) = {
        let s = STATE.lock().unwrap();
        (s.loaded, s.dirty)
    };
    if !loaded {
        if let Ok(v) = SAVED.get(host, Holder::Level) {
            let mut s = STATE.lock().unwrap();
            for (k, n) in v {
                let n = n.max(0) as u32;
                let e = s.counts.entry(k).or_insert(0);
                *e = (*e).max(n);
            }
            s.loaded = true;
        }
    } else if dirty {
        let v: Vec<_> = STATE.lock().unwrap().counts.iter().map(|(k, n)| (k.clone(), *n as i32)).collect();
        if SAVED.set(host, Holder::Level, v).is_ok() {
            STATE.lock().unwrap().dirty = false;
        }
    }
}

/// Olvida los contadores en memoria (al cerrar un mundo); el siguiente los carga del suyo.
pub fn reset() {
    if let Ok(mut s) = STATE.lock() {
        s.counts.clear();
        s.loaded = false;
        s.dirty = false;
    }
}

#[allow(dead_code)]
fn _assert(_: AttachmentError) {}
