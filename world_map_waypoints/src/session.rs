//! En qué mundo se está. El mapa de un mundo propio vive dentro de él; el de uno ajeno, en la carpeta del
//! mod con el identificador que dé su servidor. La dirección no basta: en red local cambia de puerto cada
//! vez, y dos mundos de amigos pueden llamarse igual. Sin el mod en el servidor no hay otra cosa.
use std::path::{Path, PathBuf};

/// Lo que se espera la respuesta del servidor antes de usar la dirección.
pub const PATIENCE: u64 = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Mundo de este ordenador: su clave y la carpeta del mapa.
    Own { key: String, dir: PathBuf },
    /// Mundo de otro, por su dirección o su nombre.
    Guest { address: String },
}

/// Lo que toca hacer en un mundo ajeno.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Wait,
    Ask,
    /// Abrir el mapa: con el identificador del mundo o, sin él, con la dirección.
    Open(Option<String>),
}

/// La espera del identificador.
#[derive(Clone, Debug, Default)]
pub struct Wait {
    since: Option<u64>,
    asked: bool,
}

impl Wait {
    /// `channel`: si el servidor entiende la pregunta (`None` mientras se negocia la conexión).
    /// `answer`: lo que ha contestado; vacío si no tiene identificador.
    pub fn step(&mut self, now: u64, channel: Option<bool>, answer: Option<&str>) -> Next {
        let since = *self.since.get_or_insert(now);
        if let Some(id) = answer {
            return Next::Open(valid(id).then(|| id.to_owned()));
        }
        if channel == Some(false) || now >= since + PATIENCE {
            return Next::Open(None);
        }
        if channel == Some(true) && !std::mem::replace(&mut self.asked, true) { Next::Ask } else { Next::Wait }
    }
}

/// Viene de otro ordenador y acaba en el nombre de una carpeta.
fn valid(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn encode_id(uid: Option<u128>) -> String {
    uid.map(|u| format!("{u:032x}")).unwrap_or_default()
}

/// Carpeta de un mundo ajeno dentro de `worlds`. La primera vez que se conoce su identificador se queda con
/// lo que hubiera guardado por dirección; si no se puede mover ahora, se sigue ahí y se intentará otro día.
pub fn guest_dir(worlds: &Path, address_folder: &str, id: Option<&str>) -> PathBuf {
    let old = worlds.join(address_folder);
    let Some(id) = id else { return old };
    let new = worlds.join(format!("id_{id}"));
    if !new.exists()
        && old.is_dir()
        && let Err(e) = std::fs::rename(&old, &new)
    {
        eprintln!("[world_map_waypoints] {} no se pudo renombrar: {e}", old.display());
        return old;
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::tests::temp;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn a_server_with_the_mod_is_asked_once() {
        let mut w = Wait::default();
        assert_eq!(w.step(5, None, None), Next::Wait);
        assert_eq!(w.step(6, Some(true), None), Next::Ask);
        assert_eq!(w.step(7, Some(true), None), Next::Wait);
        assert_eq!(w.step(8, Some(true), Some(ID)), Next::Open(Some(ID.into())));
    }

    #[test]
    fn without_an_answer_the_address_is_used() {
        assert_eq!(Wait::default().step(0, Some(false), None), Next::Open(None));
        assert_eq!(Wait::default().step(0, Some(true), Some("")), Next::Open(None));
        assert_eq!(Wait::default().step(0, Some(true), Some("../../../../otra/carpeta/cualquier")), Next::Open(None));
        let mut w = Wait::default();
        assert_eq!(w.step(10, Some(true), None), Next::Ask);
        assert_eq!(w.step(9 + PATIENCE, Some(true), None), Next::Wait);
        assert_eq!(w.step(10 + PATIENCE, Some(true), None), Next::Open(None));
    }

    #[test]
    fn ids_are_folder_names() {
        assert!(valid(&encode_id(Some(7))));
        assert!(valid(&encode_id(Some(u128::MAX))));
        assert_eq!(encode_id(None), "");
    }

    #[test]
    fn the_first_world_known_by_id_inherits_the_address_folder() {
        let worlds = temp("herencia");
        std::fs::create_dir_all(worlds.join("mp_amigo")).unwrap();
        std::fs::write(worlds.join("mp_amigo/waypoints.txt"), "x").unwrap();
        assert_eq!(guest_dir(&worlds, "mp_amigo", None), worlds.join("mp_amigo"));
        let a = guest_dir(&worlds, "mp_amigo", Some(ID));
        assert_eq!(std::fs::read_to_string(a.join("waypoints.txt")).unwrap(), "x");
        assert!(!worlds.join("mp_amigo").exists());
        // Otro mundo con el mismo nombre no ve ese mapa, y el primero no lo pierde.
        let b = guest_dir(&worlds, "mp_amigo", Some(&"f".repeat(32)));
        assert!(b != a && !b.exists());
        std::fs::create_dir_all(worlds.join("mp_amigo")).unwrap();
        assert_eq!(guest_dir(&worlds, "mp_amigo", Some(ID)), a);
        assert!(a.join("waypoints.txt").exists());
    }
}
