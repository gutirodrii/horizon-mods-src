//! Lado servidor: la basura de cada jugador (guardada con él) y las acciones que le llegan.
use crate::logic;
use crate::wire;
use mod_api::{
    Compound, HostTransaction, IPayloadContext, ItemPlace, ItemResource, ItemStack, MenuSlotBacking, PlayerRef,
    ServerHost, Tag, ToClient,
};
use std::sync::{Mutex, OnceLock};

/// Dónde guarda el juego lo que los mods dejan en un jugador. `PlayerPersisted` es la única
/// parte que pasa al jugador nuevo tras morir, así que la basura sobrevive a la muerte.
const ROOT: &str = "PlayerPersisted";
const KEY: &str = "inventory_trash";

/// Petición del cliente.
#[derive(mod_api::PayloadCodec)]
pub struct Action {
    /// `logic::ACTION_TRASH_SLOT`, `logic::ACTION_RECOVER` o `logic::ACTION_SYNC`.
    pub kind: mod_api::VarInt,
    /// Casilla del menú (orden del menú) para `ACTION_TRASH_SLOT`; 0 en los demás.
    pub slot: mod_api::VarInt,
}

/// Lo que hay en la basura, para que el cliente lo dibuje: el objeto en `wire` o vacío.
#[derive(mod_api::PayloadCodec)]
pub struct View {
    pub item: Vec<u8>,
    /// Casilla del menú donde el servidor dejó lo recuperado, para que el cliente la coja; -1 si no.
    pub pickup: mod_api::VarInt,
}

/// Para enviar `View` al cliente; lo da el registro.
pub static VIEW: OnceLock<ToClient<View>> = OnceLock::new();

/// El objeto guardado en los datos persistentes `data` del jugador.
pub fn read_item(data: &Compound) -> Option<Compound> {
    let Tag::Compound(root) = data.get(&ROOT.into())? else { return None };
    let Tag::Compound(ours) = root.get(&KEY.into())? else { return None };
    let Tag::Compound(item) = ours.get(&"item".into())? else { return None };
    Some(item.clone())
}

/// `data` con el objeto puesto (o quitado), sin tocar nada más de lo que guardan otros mods.
pub fn with_item(mut data: Compound, item: Option<&Compound>) -> Compound {
    let mut root = match data.remove(&ROOT.into()) {
        Some(Tag::Compound(root)) => root,
        _ => Compound::new(),
    };
    match item {
        Some(item) => {
            let ours = Compound::from_iter([("item".into(), Tag::Compound(item.clone()))]);
            root.insert(KEY.into(), Tag::Compound(ours));
        }
        None => {
            root.remove(&KEY.into());
        }
    }
    if !root.is_empty() {
        data.insert(ROOT.into(), Tag::Compound(root));
    }
    data
}

/// Lo que hay ahora en la basura de `player`.
pub fn read_trash(host: &mut dyn ServerHost, player: PlayerRef) -> Option<ItemStack> {
    let data = player.persistent_data(&*host)?;
    ItemStack::from_saved_nbt(&*host, &read_item(&data)?)
}

/// Manda al cliente lo que hay en la basura (nada si está vacía) y, tras recuperar, dónde quedó.
fn send_view_with(host: &mut dyn ServerHost, player: PlayerRef, pickup: i32) {
    let item = player
        .persistent_data(&*host)
        .and_then(|data| read_item(&data))
        .and_then(|item| wire::encode(&item))
        .unwrap_or_default();
    if let Some(token) = VIEW.get() {
        let _ = token.send(host, player, &View { item, pickup: mod_api::VarInt(pickup) });
    }
}

/// Deja `stack` (o nada) en la basura de `player`. Es la única escritura: solo al poner o quitar.
fn write_trash(host: &mut dyn ServerHost, player: PlayerRef, stack: Option<&ItemStack>) -> Result<(), ()> {
    let item = match stack {
        Some(stack) => Some(stack.to_saved_nbt(&*host).ok_or(())?),
        None => None,
    };
    let data = player.persistent_data(&*host).ok_or(())?;
    player.set_persistent_data(host, with_item(data, item.as_ref())).map_err(drop)
}

/// SUPR sobre la casilla `slot` del menú abierto: su pila entera pasa a la basura y lo que
/// hubiera allí se pierde. Devuelve si se movió algo.
pub fn trash_slot(host: &mut dyn ServerHost, player: PlayerRef, slot: usize) -> bool {
    let Some(menu) = player.container_menu(&*host) else {
        eprintln!("inventory_trash: el servidor no da acceso al menú de este jugador");
        return false;
    };
    let place = ItemPlace::MenuSlot { menu, slot };
    let Some(stack) = place.stack(host) else { return false };
    let count = stack.count();
    host.transaction(|host, tx| {
        // Primero sale de la casilla (respeta sus reglas: resultado de crafteo, armadura
        // ligada...), y solo si sale entera se guarda; si no, se deshace todo.
        if place.extract(host, tx, &ItemResource::of(&stack), count) != count {
            return Err(());
        }
        write_trash(host, player, Some(&stack))
    })
    .is_ok()
}

/// Saca lo de la basura a la primera casilla libre del inventario del jugador; devuelve cuál, para
/// que el cliente la coja con un clic normal. Sin hueco, no hace nada.
pub fn recover(host: &mut dyn ServerHost, player: PlayerRef) -> Option<usize> {
    let Some(menu) = player.container_menu(&*host) else {
        eprintln!("inventory_trash: el servidor no da acceso al menú de este jugador");
        return None;
    };
    let trashed = read_trash(host, player)?;
    let count = trashed.count();
    let total = menu.slot_count(&*host)?;
    for slot in 0..total {
        let own = matches!(menu.slot_backing(&*host, slot), Some(MenuSlotBacking::Player(0..=35)));
        if !own || menu.slot(&*host, slot) != Some(None) {
            continue;
        }
        let place = ItemPlace::MenuSlot { menu, slot };
        let placed = host.transaction(|host, tx| {
            if place.insert(host, tx, &ItemResource::of(&trashed), count) != count {
                return Err(());
            }
            write_trash(host, player, None)
        });
        if placed.is_ok() {
            return Some(slot);
        }
    }
    None
}

/// Lo que un jugador pidió, a la espera del siguiente tick del servidor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    TrashSlot(usize),
    Recover,
    Sync,
}

/// Tope de peticiones en espera: un cliente que inunde no crece sin límite.
const MAX_QUEUE: usize = 64;

static QUEUE: Mutex<Vec<(u128, Job)>> = Mutex::new(Vec::new());

fn queue<R>(f: impl FnOnce(&mut Vec<(u128, Job)>) -> R) -> R {
    f(&mut QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Traduce la petición del cliente; `None` si no es una conocida.
pub fn job_of(request: &Action) -> Option<Job> {
    match request.kind.0 {
        logic::ACTION_TRASH_SLOT => usize::try_from(request.slot.0).ok().map(Job::TrashSlot),
        logic::ACTION_RECOVER => Some(Job::Recover),
        logic::ACTION_SYNC => Some(Job::Sync),
        _ => None,
    }
}

/// Atiende la petición del cliente. Solo la apunta: el juego no deja tocar el menú de un jugador
/// mientras se procesa su paquete, así que se hace en el siguiente tick (`run_queued`).
pub fn handle(request: Action, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?.uuid();
    if let Some(job) = job_of(&request) {
        queue(|q| {
            if q.len() < MAX_QUEUE {
                q.push((player, job));
            }
        });
    }
    Ok(())
}

/// Hace lo apuntado, ya fuera del turno de los jugadores. Cada petición recibe exactamente una
/// respuesta con el estado real, así el cliente sabe cuándo su predicción quedó confirmada.
pub fn run_queued(host: &mut dyn ServerHost) {
    let jobs = queue(std::mem::take);
    for (uuid, job) in jobs {
        let Some(player) = host.player(uuid) else { continue };
        let pickup = match job {
            Job::TrashSlot(slot) => {
                trash_slot(host, player, slot);
                None
            }
            Job::Recover => recover(host, player),
            Job::Sync => None,
        };
        send_view_with(host, player, pickup.map_or(-1, |slot| slot as i32));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Compound {
        Compound::from_iter([
            ("id".into(), Tag::String("minecraft:diamond_pickaxe".into())),
            ("count".into(), Tag::Int(1)),
        ])
    }

    #[test]
    fn item_is_stored_under_player_persisted() {
        let data = with_item(Compound::new(), Some(&sample()));
        assert!(data.contains_key(&ROOT.into()), "solo PlayerPersisted pasa al jugador nuevo tras morir");
        assert_eq!(read_item(&data), Some(sample()));
    }

    #[test]
    fn other_mods_data_is_left_alone() {
        let mut data = Compound::from_iter([("otro_mod".into(), Tag::Int(5))]);
        let mut persisted = Compound::new();
        persisted.insert("tambien".into(), Tag::Byte(1));
        data.insert(ROOT.into(), Tag::Compound(persisted));
        let stored = with_item(data, Some(&sample()));
        assert_eq!(stored.get(&"otro_mod".into()), Some(&Tag::Int(5)));
        let cleared = with_item(stored, None);
        assert_eq!(read_item(&cleared), None);
        assert_eq!(cleared.get(&"otro_mod".into()), Some(&Tag::Int(5)));
        let Some(Tag::Compound(root)) = cleared.get(&ROOT.into()) else { panic!("PlayerPersisted desapareció") };
        assert_eq!(root.get(&"tambien".into()), Some(&Tag::Byte(1)));
    }

    #[test]
    fn clearing_leaves_no_residue() {
        let cleared = with_item(with_item(Compound::new(), Some(&sample())), None);
        assert!(cleared.is_empty());
    }

    #[test]
    fn replacing_loses_the_previous_item() {
        let other = Compound::from_iter([("id".into(), Tag::String("minecraft:dirt".into()))]);
        let data = with_item(with_item(Compound::new(), Some(&sample())), Some(&other));
        assert_eq!(read_item(&data), Some(other));
    }

    #[test]
    fn junk_is_not_an_item() {
        let data = Compound::from_iter([(ROOT.into(), Tag::Int(3))]);
        assert_eq!(read_item(&data), None);
    }

    #[test]
    fn action_roundtrips_on_the_wire() {
        let sent = Action { kind: mod_api::VarInt(logic::ACTION_TRASH_SLOT), slot: mod_api::VarInt(36) };
        let bytes = mod_api::encode_payload(&sent, 16).unwrap();
        assert!(bytes.len() <= 4, "una petición son un par de bytes");
        let back: Action = mod_api::decode_payload(&bytes).unwrap();
        assert_eq!((back.kind.0, back.slot.0), (0, 36));
    }

    #[test]
    fn view_roundtrips_on_the_wire() {
        let item = wire::encode(&sample()).unwrap();
        let bytes = mod_api::encode_payload(&View { item: item.clone(), pickup: mod_api::VarInt(7) }, 4096).unwrap();
        let back: View = mod_api::decode_payload(&bytes).unwrap();
        assert_eq!(wire::decode(&back.item), Some(sample()));
        assert_eq!(back.pickup.0, 7);
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    fn action(kind: i32, slot: i32) -> Action {
        Action { kind: mod_api::VarInt(kind), slot: mod_api::VarInt(slot) }
    }

    #[test]
    fn requests_map_to_jobs() {
        assert_eq!(job_of(&action(logic::ACTION_TRASH_SLOT, 12)), Some(Job::TrashSlot(12)));
        assert_eq!(job_of(&action(logic::ACTION_RECOVER, 0)), Some(Job::Recover));
        assert_eq!(job_of(&action(logic::ACTION_SYNC, 0)), Some(Job::Sync));
    }

    #[test]
    fn bad_requests_are_ignored() {
        assert_eq!(job_of(&action(logic::ACTION_TRASH_SLOT, -1)), None, "casilla negativa");
        assert_eq!(job_of(&action(99, 0)), None, "acción desconocida");
    }
}
