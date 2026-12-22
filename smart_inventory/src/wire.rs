//! Lo que viaja entre cliente y servidor.
//!
//! El cliente solo PIDE (`Action`); el servidor decide y hace los movimientos en una transacción,
//! y contesta una vez por petición con el estado (`View`): casillas bloqueadas, favoritos, si hay
//! algo que deshacer y cómo acabó la última operación.

/// Ordenar el inventario del jugador. `arg` = criterio.
pub const SORT_PLAYER: i32 = 0;
/// Ordenar el contenedor abierto. `arg` = criterio.
pub const SORT_CONTAINER: i32 = 1;
pub const QUICK_STACK: i32 = 2;
pub const RESTOCK: i32 = 3;
pub const DEPOSIT_ALL: i32 = 4;
pub const UNDO: i32 = 5;
/// Confirma lo último hecho: ya no se puede deshacer.
pub const CONFIRM: i32 = 6;
/// Bloquea o desbloquea una casilla del inventario. `arg` = índice del jugador (0..36).
pub const TOGGLE_LOCK: i32 = 7;
/// Marca o desmarca como favorito el objeto de una casilla. `arg` = casilla del menú.
pub const TOGGLE_FAVORITE: i32 = 8;
/// "Cuéntame el estado" (al entrar en un mundo).
pub const SYNC: i32 = 9;

/// La barra de acceso no se reorganiza.
pub const FLAG_HOTBAR_FIXED: i32 = 1;
/// Los favoritos se quedan donde están.
pub const FLAG_FAVORITES_FIXED: i32 = 2;

/// Resultados de una petición.
pub const R_OK: u8 = 0;
pub const R_DONE: u8 = 1;
pub const R_NOTHING: u8 = 2;
pub const R_NO_ROOM: u8 = 3;
pub const R_REFUSED: u8 = 4;
pub const R_UNDONE: u8 = 5;
pub const R_NO_UNDO: u8 = 6;

/// Petición del cliente.
#[derive(mod_api::PayloadCodec)]
pub struct Action {
    pub kind: mod_api::VarInt,
    pub arg: mod_api::VarInt,
    pub flags: mod_api::VarInt,
}

/// Respuesta del servidor: `data` es un `ViewData` en bytes.
#[derive(mod_api::PayloadCodec)]
pub struct View {
    pub data: Vec<u8>,
}

/// Estado que el servidor cuenta al cliente.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewData {
    /// Bit `n` = casilla `n` del inventario del jugador bloqueada.
    pub locks: u64,
    pub favorites: Vec<String>,
    pub undo: bool,
    pub result: u8,
    /// Casillas cambiadas por la última operación.
    pub changed: u32,
}

const MAX_FAVORITES: usize = 64;

impl ViewData {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(14);
        out.extend(self.locks.to_be_bytes());
        out.push(u8::from(self.undo));
        out.push(self.result);
        out.extend(self.changed.to_be_bytes());
        out.extend(self.favorites.join("\n").as_bytes());
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<ViewData> {
        let (head, tail) = bytes.split_at_checked(14)?;
        let locks = u64::from_be_bytes(head[0..8].try_into().ok()?);
        let undo = match head[8] {
            0 => false,
            1 => true,
            _ => return None,
        };
        let changed = u32::from_be_bytes(head[10..14].try_into().ok()?);
        let text = std::str::from_utf8(tail).ok()?;
        let favorites: Vec<String> =
            text.split('\n').filter(|s| !s.is_empty()).take(MAX_FAVORITES).map(str::to_owned).collect();
        Some(ViewData { locks, favorites, undo, result: head[9], changed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_roundtrips() {
        let view = ViewData {
            locks: 0b1010_0000_0000_0000_0000_0000_0000_0000_0001,
            favorites: vec!["minecraft:diamond".into(), "minecraft:torch".into()],
            undo: true,
            result: R_DONE,
            changed: 17,
        };
        assert_eq!(ViewData::decode(&view.encode()), Some(view));
        let empty = ViewData::default();
        assert_eq!(ViewData::decode(&empty.encode()), Some(empty));
    }

    #[test]
    fn broken_views_are_refused_not_panicked() {
        let bytes = ViewData { favorites: vec!["a:b".into()], ..ViewData::default() }.encode();
        for cut in 0..14 {
            assert_eq!(ViewData::decode(&bytes[..cut]), None, "cortado en {cut}");
        }
        let mut bad_flag = bytes.clone();
        bad_flag[8] = 7;
        assert_eq!(ViewData::decode(&bad_flag), None);
        let mut bad_text = bytes;
        bad_text.push(0xFF);
        assert_eq!(ViewData::decode(&bad_text), None);
    }

    #[test]
    fn action_roundtrips_in_a_few_bytes() {
        let sent = Action {
            kind: mod_api::VarInt(TOGGLE_LOCK),
            arg: mod_api::VarInt(35),
            flags: mod_api::VarInt(FLAG_HOTBAR_FIXED | FLAG_FAVORITES_FIXED),
        };
        let bytes = mod_api::encode_payload(&sent, 16).unwrap();
        assert!(bytes.len() <= 6);
        let back: Action = mod_api::decode_payload(&bytes).unwrap();
        assert_eq!((back.kind.0, back.arg.0, back.flags.0), (TOGGLE_LOCK, 35, 3));
    }

    #[test]
    fn a_flood_of_favorites_is_capped() {
        let favorites: Vec<String> = (0..500).map(|i| format!("m:i{i}")).collect();
        let view = ViewData { favorites, ..ViewData::default() };
        assert_eq!(ViewData::decode(&view.encode()).unwrap().favorites.len(), MAX_FAVORITES);
    }
}
