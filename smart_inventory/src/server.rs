//! Lado servidor: aquí se decide y se hace todo.
//!
//! - El cliente pide con un payload; la petición se apunta y se atiende en el siguiente tick del
//!   servidor, porque el juego no deja tocar el menú de un jugador mientras procesa su paquete.
//! - Cada operación se planifica sobre el modelo puro (`model`) y se aplica en UNA transacción:
//!   se sacan las pilas que cambian y se meten las nuevas; si algo no encaja, se aborta y no
//!   cambia nada. Así no se duplica ni se pierde ningún objeto.
//! - Deshacer guarda lo que había antes y lo que quedó después. Solo se restaura si las casillas
//!   siguen EXACTAMENTE como las dejó la operación: en cuanto el jugador toca algo, o cierra el
//!   menú, la operación queda confirmada y no hay reversión posible (no puede duplicar).
use crate::adapter::{self, Built, Flags, Prefs, SlotDesc};
use crate::model::{Criterion, Layout, PlanError, Region};
use crate::wire::{self, Action, View, ViewData};
use mod_api::{
    Compound, HostTransaction, IPayloadContext, ItemPlace, ItemResource, ItemStack, MenuRef, MenuSlotBacking,
    PlayerRef, ServerHost, Tag, ToClient,
};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Dónde guarda el juego lo que los mods dejan en un jugador. `PlayerPersisted` es la única
/// parte que pasa al jugador nuevo tras morir: los bloqueos y favoritos sobreviven a la muerte.
const ROOT: &str = "PlayerPersisted";
const KEY: &str = "smart_inventory";
const MAX_FAVORITES: usize = 64;
/// Casillas del inventario del jugador que se pueden bloquear.
const PLAYER_SLOTS: usize = 36;

/// Para enviar `View` al cliente; lo da el registro.
pub static VIEW: OnceLock<ToClient<View>> = OnceLock::new();

// --- Preferencias guardadas con el jugador ------------------------------------------------------

pub fn read_prefs(data: &Compound) -> Prefs {
    let Some(Tag::Compound(root)) = data.get(&ROOT.into()) else { return Prefs::default() };
    let Some(Tag::Compound(ours)) = root.get(&KEY.into()) else { return Prefs::default() };
    let locks = match ours.get(&"locks".into()) {
        Some(Tag::Long(bits)) => (*bits as u64) & ((1u64 << PLAYER_SLOTS) - 1),
        _ => 0,
    };
    let favorites = match ours.get(&"favorites".into()) {
        Some(Tag::List(items)) => items
            .iter()
            .filter_map(|tag| match tag {
                Tag::String(s) => Some(String::from_utf16_lossy(&s.0)),
                _ => None,
            })
            .take(MAX_FAVORITES)
            .collect(),
        _ => Vec::new(),
    };
    Prefs { locks, favorites }
}

/// `data` con las preferencias puestas, sin tocar nada más de lo que guardan otros mods.
pub fn with_prefs(mut data: Compound, prefs: &Prefs) -> Compound {
    let mut root = match data.remove(&ROOT.into()) {
        Some(Tag::Compound(root)) => root,
        _ => Compound::new(),
    };
    if prefs.locks == 0 && prefs.favorites.is_empty() {
        root.remove(&KEY.into());
    } else {
        let mut ours = Compound::new();
        ours.insert("locks".into(), Tag::Long(prefs.locks as i64));
        ours.insert(
            "favorites".into(),
            Tag::List(prefs.favorites.iter().map(|f| Tag::String(f.as_str().into())).collect()),
        );
        root.insert(KEY.into(), Tag::Compound(ours));
    }
    if !root.is_empty() {
        data.insert(ROOT.into(), Tag::Compound(root));
    }
    data
}

fn load_prefs(host: &dyn mod_api::Host, player: PlayerRef) -> Prefs {
    player.persistent_data(host).map(|data| read_prefs(&data)).unwrap_or_default()
}

fn store_prefs(host: &mut dyn ServerHost, player: PlayerRef, prefs: &Prefs) -> bool {
    let Some(data) = player.persistent_data(&*host) else { return false };
    player.set_persistent_data(host, with_prefs(data, prefs)).is_ok()
}

// --- Deshacer ------------------------------------------------------------------------------------

struct Change {
    slot: usize,
    before: Option<ItemStack>,
    after: Option<ItemStack>,
}

struct Undo {
    menu: MenuRef,
    changes: Vec<Change>,
}

static UNDO: Mutex<Option<HashMap<u128, Undo>>> = Mutex::new(None);

fn undo_map<R>(f: impl FnOnce(&mut HashMap<u128, Undo>) -> R) -> R {
    let mut guard = UNDO.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(HashMap::new))
}

/// La operación queda confirmada (el jugador cerró el menú o tocó algo): ya no se deshace.
pub fn forget_undo(player: u128) {
    undo_map(|map| map.remove(&player));
}

fn has_undo(player: u128) -> bool {
    undo_map(|map| map.contains_key(&player))
}

// --- Construir el modelo desde el menú abierto ---------------------------------------------------

fn descs(host: &dyn mod_api::Host, menu: MenuRef, container_ok: bool) -> Option<Vec<SlotDesc>> {
    let count = menu.slot_count(host)?;
    (0..count)
        .map(|slot| {
            let (region, player_index) = match menu.slot_backing(host, slot) {
                Some(MenuSlotBacking::Player(n)) if n < PLAYER_SLOTS => (Region::Player, Some(n)),
                Some(
                    MenuSlotBacking::BlockEntity { .. }
                    | MenuSlotBacking::Entity { .. }
                    | MenuSlotBacking::Ender(_)
                    | MenuSlotBacking::Native(_),
                ) if container_ok => (Region::Container, None),
                _ => (Region::Fixed, None),
            };
            Some(SlotDesc {
                region,
                player_index,
                stack: menu.slot(host, slot)?,
                gives: menu.slot_gives(host, slot).unwrap_or(false),
            })
        })
        .collect()
}

fn menu_kind(host: &dyn mod_api::Host, menu: MenuRef) -> Option<Option<String>> {
    menu.kind(host)
}

// --- Aplicar un plan ----------------------------------------------------------------------------

/// Pasa el menú de lo que hay a `layout` en una transacción. Devuelve los cambios hechos.
fn apply(host: &mut dyn ServerHost, menu: MenuRef, built: &Built, layout: &Layout) -> Result<Vec<Change>, ()> {
    let changed: Vec<usize> =
        (0..layout.len()).filter(|&i| layout[i] != built.inv.slots[i].cell).collect();
    let places: Vec<(usize, ItemPlace)> = changed.iter().map(|&i| (i, ItemPlace::MenuSlot { menu, slot: i })).collect();
    let wanted: Vec<Option<ItemStack>> = changed.iter().map(|&i| built.stack_of(layout[i])).collect();
    host.transaction(|host, tx| {
        // 1. Sale todo lo que cambia (respeta las reglas de cada casilla).
        for (i, place) in &places {
            if let Some(old) = &built.stacks[*i] {
                let res = ItemResource::of(old);
                if place.extract(host, tx, &res, old.count()) != old.count() {
                    return Err(());
                }
            }
        }
        // 2. Entra lo nuevo.
        for ((_, place), new) in places.iter().zip(&wanted) {
            if let Some(new) = new {
                let res = ItemResource::of(new);
                if place.insert(host, tx, &res, new.count()) != new.count() {
                    return Err(());
                }
            }
        }
        // 3. Comprobación final antes de confirmar: cada casilla es exactamente lo previsto.
        for ((_, place), new) in places.iter().zip(&wanted) {
            if place.stack(host) != *new {
                return Err(());
            }
        }
        Ok(())
    })?;
    Ok(changed
        .into_iter()
        .zip(wanted)
        .map(|(slot, after)| Change { slot, before: built.stacks[slot].clone(), after })
        .collect())
}

fn restore(host: &mut dyn ServerHost, undo: &Undo) -> Result<(), ()> {
    let menu = undo.menu;
    host.transaction(|host, tx| {
        // Solo si las casillas siguen exactamente como las dejó la operación.
        for c in &undo.changes {
            if (ItemPlace::MenuSlot { menu, slot: c.slot }).stack(host) != c.after {
                return Err(());
            }
        }
        for c in &undo.changes {
            if let Some(after) = &c.after {
                let place = ItemPlace::MenuSlot { menu, slot: c.slot };
                if place.extract(host, tx, &ItemResource::of(after), after.count()) != after.count() {
                    return Err(());
                }
            }
        }
        for c in &undo.changes {
            if let Some(before) = &c.before {
                let place = ItemPlace::MenuSlot { menu, slot: c.slot };
                if place.insert(host, tx, &ItemResource::of(before), before.count()) != before.count() {
                    return Err(());
                }
            }
        }
        for c in &undo.changes {
            if (ItemPlace::MenuSlot { menu, slot: c.slot }).stack(host) != c.before {
                return Err(());
            }
        }
        Ok(())
    })
}

// --- Peticiones ---------------------------------------------------------------------------------

/// Resultado de atender una petición.
struct Outcome {
    result: u8,
    changed: u32,
}

fn outcome(result: u8) -> Outcome {
    Outcome { result, changed: 0 }
}

fn operate(host: &mut dyn ServerHost, player: PlayerRef, uuid: u128, req: &Action) -> Outcome {
    let Some(menu) = player.container_menu(&*host) else { return outcome(wire::R_REFUSED) };
    let Some(kind) = menu_kind(&*host, menu) else { return outcome(wire::R_REFUSED) };
    let container_ok = adapter::container_menu_ok(kind.as_deref());
    let needs_container = req.kind.0 != wire::SORT_PLAYER;
    if needs_container && !container_ok {
        return outcome(wire::R_REFUSED);
    }
    let Some(slot_descs) = descs(&*host, menu, container_ok) else { return outcome(wire::R_REFUSED) };
    let prefs = load_prefs(&*host, player);
    let built = adapter::build(&*host, menu, slot_descs, &prefs, Flags::from_bits(req.flags.0));
    let crit = Criterion::from_index(req.arg.0);
    let plan = match req.kind.0 {
        wire::SORT_PLAYER => built.inv.sort(Region::Player, crit),
        wire::SORT_CONTAINER => built.inv.sort(Region::Container, crit),
        wire::QUICK_STACK => built.inv.quick_stack(),
        wire::RESTOCK => built.inv.restock(),
        _ => built.inv.deposit_all(),
    };
    let layout = match plan {
        Ok(layout) => layout,
        Err(PlanError::Nothing) => return outcome(wire::R_NOTHING),
        Err(PlanError::NoRoom) => return outcome(wire::R_NO_ROOM),
    };
    // El planificador ya garantiza esto; se comprueba otra vez antes de tocar nada.
    if let Err(why) = built.inv.check(&layout) {
        eprintln!("smart_inventory: plan descartado ({why})");
        return outcome(wire::R_REFUSED);
    }
    match apply(host, menu, &built, &layout) {
        Ok(changes) => {
            let changed = changes.len() as u32;
            undo_map(|map| map.insert(uuid, Undo { menu, changes }));
            Outcome { result: wire::R_DONE, changed }
        }
        Err(()) => {
            undo_map(|map| map.remove(&uuid));
            outcome(wire::R_REFUSED)
        }
    }
}

fn undo(host: &mut dyn ServerHost, player: PlayerRef, uuid: u128) -> Outcome {
    let Some(undo) = undo_map(|map| map.remove(&uuid)) else { return outcome(wire::R_NO_UNDO) };
    if player.container_menu(&*host) != Some(undo.menu) {
        return outcome(wire::R_NO_UNDO);
    }
    match restore(host, &undo) {
        Ok(()) => Outcome { result: wire::R_UNDONE, changed: undo.changes.len() as u32 },
        Err(()) => outcome(wire::R_NO_UNDO),
    }
}

fn toggle_lock(host: &mut dyn ServerHost, player: PlayerRef, index: i32) -> Outcome {
    let Some(bit) = usize::try_from(index).ok().filter(|n| *n < PLAYER_SLOTS) else { return outcome(wire::R_REFUSED) };
    let mut prefs = load_prefs(&*host, player);
    prefs.locks ^= 1 << bit;
    if store_prefs(host, player, &prefs) { outcome(wire::R_OK) } else { outcome(wire::R_REFUSED) }
}

fn toggle_favorite(host: &mut dyn ServerHost, player: PlayerRef, slot: i32) -> Outcome {
    let Some(menu) = player.container_menu(&*host) else { return outcome(wire::R_REFUSED) };
    let Some(slot) = usize::try_from(slot).ok() else { return outcome(wire::R_REFUSED) };
    let Some(Some(stack)) = menu.slot(&*host, slot) else { return outcome(wire::R_REFUSED) };
    let id = stack.item().id(&*host).to_string();
    let mut prefs = load_prefs(&*host, player);
    if let Some(at) = prefs.favorites.iter().position(|f| *f == id) {
        prefs.favorites.remove(at);
    } else if prefs.favorites.len() < MAX_FAVORITES {
        prefs.favorites.push(id);
        prefs.favorites.sort();
    } else {
        return outcome(wire::R_REFUSED);
    }
    if store_prefs(host, player, &prefs) { outcome(wire::R_OK) } else { outcome(wire::R_REFUSED) }
}

fn execute(host: &mut dyn ServerHost, player: PlayerRef, uuid: u128, req: &Action) -> Outcome {
    match req.kind.0 {
        wire::SORT_PLAYER | wire::SORT_CONTAINER | wire::QUICK_STACK | wire::RESTOCK | wire::DEPOSIT_ALL => {
            operate(host, player, uuid, req)
        }
        wire::UNDO => undo(host, player, uuid),
        wire::CONFIRM => {
            forget_undo(uuid);
            outcome(wire::R_OK)
        }
        wire::TOGGLE_LOCK => toggle_lock(host, player, req.arg.0),
        wire::TOGGLE_FAVORITE => toggle_favorite(host, player, req.arg.0),
        _ => outcome(wire::R_OK),
    }
}

fn send_view(host: &mut dyn ServerHost, player: PlayerRef, uuid: u128, out: &Outcome) {
    let prefs = load_prefs(&*host, player);
    let data = ViewData {
        locks: prefs.locks,
        favorites: prefs.favorites,
        undo: has_undo(uuid),
        result: out.result,
        changed: out.changed,
    };
    if let Some(token) = VIEW.get() {
        let _ = token.send(host, player, &View { data: data.encode() });
    }
}

// --- Cola ---------------------------------------------------------------------------------------

/// Tope de peticiones en espera: un cliente que inunde no crece sin límite.
const MAX_QUEUE: usize = 64;

static QUEUE: Mutex<Vec<(u128, Action)>> = Mutex::new(Vec::new());

fn queue<R>(f: impl FnOnce(&mut Vec<(u128, Action)>) -> R) -> R {
    f(&mut QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Si la petición es de un tipo conocido.
pub fn is_known(kind: i32) -> bool {
    (wire::SORT_PLAYER..=wire::SYNC).contains(&kind)
}

/// Atiende la petición del cliente: solo la apunta (ver `run_queued`).
pub fn handle(request: Action, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?.uuid();
    if is_known(request.kind.0) {
        queue(|q| {
            if q.len() < MAX_QUEUE {
                q.push((player, request));
            }
        });
    }
    Ok(())
}

/// Hace lo apuntado, fuera del turno de los jugadores. Cada petición recibe exactamente una
/// respuesta con el estado real.
pub fn run_queued(host: &mut dyn ServerHost) {
    let jobs = queue(std::mem::take);
    for (uuid, req) in jobs {
        let Some(player) = host.player(uuid) else {
            forget_undo(uuid);
            continue;
        };
        let out = execute(host, player, uuid, &req);
        send_view(host, player, uuid, &out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_are_stored_under_player_persisted() {
        let prefs = Prefs { locks: 0b101, favorites: vec!["minecraft:diamond".into()] };
        let data = with_prefs(Compound::new(), &prefs);
        assert!(data.contains_key(&ROOT.into()), "solo PlayerPersisted pasa al jugador nuevo tras morir");
        assert_eq!(read_prefs(&data), prefs);
    }

    #[test]
    fn other_mods_data_is_left_alone() {
        let mut data = Compound::from_iter([("otro_mod".into(), Tag::Int(5))]);
        let mut persisted = Compound::new();
        persisted.insert("tambien".into(), Tag::Byte(1));
        data.insert(ROOT.into(), Tag::Compound(persisted));
        let stored = with_prefs(data, &Prefs { locks: 1, favorites: vec![] });
        assert_eq!(stored.get(&"otro_mod".into()), Some(&Tag::Int(5)));
        let cleared = with_prefs(stored, &Prefs::default());
        assert_eq!(read_prefs(&cleared), Prefs::default());
        assert_eq!(cleared.get(&"otro_mod".into()), Some(&Tag::Int(5)));
        let Some(Tag::Compound(root)) = cleared.get(&ROOT.into()) else { panic!("PlayerPersisted desapareció") };
        assert_eq!(root.get(&"tambien".into()), Some(&Tag::Byte(1)));
    }

    #[test]
    fn clearing_leaves_no_residue() {
        let cleared = with_prefs(with_prefs(Compound::new(), &Prefs { locks: 9, favorites: vec![] }), &Prefs::default());
        assert!(cleared.is_empty());
    }

    #[test]
    fn junk_is_not_a_preference() {
        let data = Compound::from_iter([(ROOT.into(), Tag::Int(3))]);
        assert_eq!(read_prefs(&data), Prefs::default());
        let mut ours = Compound::new();
        ours.insert("locks".into(), Tag::String("x".into()));
        ours.insert("favorites".into(), Tag::List(vec![Tag::Int(1), Tag::String("a:b".into())]));
        let mut root = Compound::new();
        root.insert(KEY.into(), Tag::Compound(ours));
        let data = Compound::from_iter([(ROOT.into(), Tag::Compound(root))]);
        assert_eq!(read_prefs(&data), Prefs { locks: 0, favorites: vec!["a:b".into()] });
    }

    #[test]
    fn stored_locks_outside_the_inventory_are_ignored() {
        let mut ours = Compound::new();
        ours.insert("locks".into(), Tag::Long(-1));
        let mut root = Compound::new();
        root.insert(KEY.into(), Tag::Compound(ours));
        let data = Compound::from_iter([(ROOT.into(), Tag::Compound(root))]);
        assert_eq!(read_prefs(&data).locks, (1u64 << PLAYER_SLOTS) - 1);
    }

    #[test]
    fn only_known_requests_are_queued() {
        for kind in wire::SORT_PLAYER..=wire::SYNC {
            assert!(is_known(kind));
        }
        assert!(!is_known(-1));
        assert!(!is_known(wire::SYNC + 1));
    }
}
