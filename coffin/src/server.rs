//! Lado servidor: crear el ataúd al morir, abrirlo, sacar objetos y protegerlo.
//!
//! Regla de oro: los objetos nunca desaparecen. Si algo falla al crear el ataúd se dejan los
//! drops de vanilla; si algo falla al sacar objetos, se restaura el contenido antes de entregar.
use crate::model::{self, Meta};
use crate::placement::{self, Probe};
use crate::room::Room;
use crate::take::{self, StackKey, Which};
use crate::{Keys, Request, View, ACTION_SYNC, ACTION_TAKE, ACTION_TAKE_ALL, KEYS, PAGE_BYTES};
use mod_api::{
    BlockFace, BlockUpdateFlags, Compound, EntityRef, Flow, Hand, Host, HostSide, InteractionResult, ItemDrop, ItemStack,
    LevelRef, PlayerRef, ServerHost, SupportType, Tag, Text,
};

/// Distancia máxima (en bloques) a la que se puede manejar un ataúd desde la pantalla.
const REACH: f64 = 8.0;
/// Nivel de operador a partir del cual se puede abrir y romper un ataúd ajeno.
const OP_LEVEL: u8 = 2;

fn keys() -> Option<Keys> {
    KEYS.get().copied()
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(i64::MAX as u128) as i64)
}

fn is_operator(host: &dyn ServerHost, uuid: u128) -> bool {
    host.operator_level(uuid).unwrap_or(0) >= OP_LEVEL
}

fn say(host: &mut dyn ServerHost, player: PlayerRef, line: &str) {
    let _ = player.tell(host, Text::literal(line.to_owned()));
}

fn bar(host: &mut dyn ServerHost, player: PlayerRef, line: &str, ok: bool) {
    let color = if ok { "§a" } else { "§c" };
    let _ = player.action_bar(host, Text::literal(format!("{color}{line}")));
}

// ---------------------------------------------------------------------------------------------
// El mundo visto por el colocador.

struct WorldProbe<'a> {
    host: &'a dyn Host,
    level: LevelRef,
    keys: Keys,
}

impl Probe for WorldProbe<'_> {
    fn y_range(&self) -> (i32, i32) {
        match self.level.height(self.host) {
            Some((min, height)) if height > 0 => (min, min + height - 1),
            _ => (1, 0),
        }
    }

    fn is_free(&self, pos: [i32; 3]) -> bool {
        if !self.level.is_loaded(self.host, pos) {
            return false;
        }
        let Some(block) = self.level.block(self.host, pos) else { return false };
        self.keys.air.contains(&block) || self.host.block_in_tag(block, "minecraft:replaceable").unwrap_or(false)
    }

    fn has_fluid(&self, pos: [i32; 3]) -> bool {
        self.level.fluid_state(self.host, pos).is_some_and(|f| !f.is_empty())
    }

    fn has_support(&self, pos: [i32; 3]) -> bool {
        let below = [pos[0], pos[1] - 1, pos[2]];
        self.level.block_face_sturdy(self.host, below, BlockFace::Up, SupportType::Full).unwrap_or(false)
    }
}

// ---------------------------------------------------------------------------------------------
// Muerte: crear el ataúd.

/// `living_drops`: un jugador muere y sus objetos van a un ataúd.
pub fn on_drops(host: &mut dyn ServerHost, event: &mut mod_api::LivingDropsEvent<'_>) {
    if event.kind != "minecraft:player" || event.drops.is_empty() {
        // Sin objetos que guardar (por ejemplo, keepInventory): vanilla, sin tocar nada.
        return;
    }
    let (Some(owner), Some(keys)) = (event.player, keys()) else { return };
    match create(host, event.entity, owner, event.drops, keys) {
        Ok(()) => event.drops.clear(),
        Err(why) => {
            // Nunca se eliminan objetos por un error de colocación: quedan los drops de vanilla.
            eprintln!("[coffin] no se pudo crear el ataúd ({why}); se conservan los drops de vanilla");
        }
    }
}

/// Pasa los drops a objetos guardables. `None` si alguno no se puede representar.
fn encode_items(host: &dyn Host, drops: &[ItemDrop]) -> Option<Vec<Compound>> {
    drops.iter().map(|d| d.stack.to_saved_nbt(host)).collect()
}

fn create(host: &mut dyn ServerHost, entity_id: u32, owner: u128, drops: &[ItemDrop], keys: Keys) -> Result<(), String> {
    let entity = host.entity(entity_id).ok_or("el jugador ya no existe")?;
    let level = entity.level(&*host).ok_or("sin nivel")?;
    let at = entity.position(&*host).ok_or("sin posición")?;
    let yaw = entity.rotation(&*host).map_or(0.0, |r| r[0]);
    let death = [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32];

    let items = encode_items(&*host, drops).ok_or("un objeto no se puede guardar")?;
    let spot = {
        let probe = WorldProbe { host: &*host, level, keys };
        placement::find_spot(&probe, death).ok_or("no hay un lugar válido")?
    };

    let player = host.player(owner);
    let name = player
        .and_then(|p| p.name(&*host))
        .or_else(|| entity.name(&*host))
        .unwrap_or_else(|| "jugador".to_owned());
    let dimension = player
        .and_then(|p| p.dimension(&*host))
        .map(|d| d.to_string())
        .unwrap_or_else(|| host.dimension().to_owned());
    let created = now_ms();
    let meta = Meta {
        owner,
        owner_name: name,
        dimension: dimension.clone(),
        death_pos: death,
        placed_pos: spot,
        created_ms: created,
        death_id: model::death_id(owner, created, death),
    };

    let by_name = format!("{}[facing={}]", crate::COFFIN_ID, model::facing_from_yaw(yaw));
    let state = host
        .block_state_id(&by_name)
        .or_else(|| host.block_state_default(keys.coffin))
        .ok_or("el ataúd no tiene estado")?;
    level
        .set_block(host, spot, state, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS)
        .map_err(|e| format!("no se pudo colocar el bloque: {e:?}"))?;

    // Si el relleno falla, el bloque se quita antes de devolver el error: o está todo o no hay nada.
    if let Err(why) = fill(host, level, spot, &meta, &items) {
        level.remove_block(host, spot, false);
        return Err(why);
    }

    if let Some(p) = player {
        let [a, b, c] = model::death_message(spot, &dimension);
        say(host, p, &format!("§a§l{a}"));
        say(host, p, &format!("§e{b}"));
        say(host, p, &format!("§7{c}"));
    }
    Ok(())
}

/// Escribe dueño y objetos en el ataúd recién colocado y comprueba que quedaron guardados.
fn fill(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], meta: &Meta, items: &[Compound]) -> Result<(), String> {
    let be = host.block_entity(level, pos).ok_or("el ataúd no tiene entidad de bloque")?;
    let mut data = be.data(&*host).unwrap_or_default();
    model::write_meta(meta, &mut data);
    model::write_items(items, &mut data);
    be.replace_data(host, data).map_err(|e| format!("no se pudieron guardar los datos: {e:?}"))?;
    let back = be.data(&*host).ok_or("los datos no se pueden leer")?;
    if model::item_count(&back) != items.len() || model::read_meta(&back).as_ref() != Some(meta) {
        return Err("los datos guardados no coinciden".into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Abrir.

fn is_coffin(host: &dyn Host, level: Option<LevelRef>, pos: [i32; 3]) -> bool {
    let (Some(keys), Some(level)) = (keys(), level) else { return false };
    level.block(host, pos) == Some(keys.coffin)
}

/// `right_click_block`: clic derecho sobre un ataúd.
pub fn on_right_click(host: HostSide, event: &mut mod_api::RightClickBlockEvent<'_>) -> Flow {
    let click = event.click;
    if click.hand != Hand::Main {
        return Flow::Continue;
    }
    // Agachado y con algo en la mano se coloca un bloque contra el ataúd, como con un cofre.
    let holds = click.stack.is_some_and(|s| s.count() > 0);
    match host {
        HostSide::Client(h) => {
            let level = h.level(h.dimension());
            if !is_coffin(&*h, level, click.pos) {
                return Flow::Continue;
            }
            let crouching = h.entity(click.player_entity_id as u32).and_then(|e| e.is_crouching(&*h)).unwrap_or(false);
            if holds && crouching {
                return Flow::Continue;
            }
            crate::client::remember(click.pos);
            *event.cancellation_result = InteractionResult::Success;
            Flow::Cancel
        }
        HostSide::Server(h) => {
            let Some(player) = h.player(click.player) else { return Flow::Continue };
            let level = player.level(&*h);
            if !is_coffin(&*h, level, click.pos) {
                return Flow::Continue;
            }
            let crouching = h.entity(click.player_entity_id as u32).and_then(|e| e.is_crouching(&*h)).unwrap_or(false);
            if holds && crouching {
                return Flow::Continue;
            }
            *event.cancellation_result = InteractionResult::Success;
            open(h, player, click.player, click.pos);
            Flow::Cancel
        }
    }
}

/// Decide en el servidor si `uuid` puede abrir y, si sí, le manda la pantalla.
fn open(host: &mut dyn ServerHost, player: PlayerRef, uuid: u128, pos: [i32; 3]) {
    let Some(level) = player.level(&*host) else { return };
    let Some(be) = host.block_entity(level, pos) else { return };
    let data = be.data(&*host).unwrap_or_default();
    let meta = model::read_meta(&data);
    if !model::may_access(meta.as_ref(), uuid, is_operator(&*host, uuid)) {
        let owner = meta.map_or_else(String::new, |m| m.owner_name);
        bar(host, player, &format!("Este ataúd pertenece a {owner}"), false);
        return;
    }
    let mut view = page(&data, meta.as_ref(), 0);
    view.open = true;
    crate::send_view(host, player, &view);
}

/// Una página de objetos para la pantalla, a partir del índice `start`.
fn page(data: &Compound, meta: Option<&Meta>, start: usize) -> View {
    let items = model::read_items(data);
    let total = items.len();
    let start = start.min(total);
    let mut stacks = Vec::new();
    let mut bytes = 0;
    for item in items.iter().skip(start).take(crate::layout::WINDOW) {
        let Ok(encoded) = Tag::Compound(display_form(item)).to_network_bytes() else { break };
        if !stacks.is_empty() && bytes + encoded.len() > PAGE_BYTES {
            break;
        }
        bytes += encoded.len();
        stacks.push(encoded);
    }
    View {
        open: false,
        valid: true,
        title: model::title(&meta.map_or("", |m| m.owner_name.as_str())),
        total: mod_api::VarInt(total.min(i32::MAX as usize) as i32),
        start: mod_api::VarInt(start as i32),
        stacks,
        message: String::new(),
        ok: false,
    }
}

/// La forma del objeto que se manda al cliente: la guardada, sin los campos internos del mod.
fn display_form(item: &Compound) -> Compound {
    let mut c = item.clone();
    c.remove(&"horizon:provenance".into());
    c.remove(&"horizon:provenance_binding".into());
    c
}

// ---------------------------------------------------------------------------------------------
// Atender la pantalla.

/// Distancia al cuadrado entre el jugador y el centro del bloque.
fn too_far(host: &dyn Host, player: PlayerRef, pos: [i32; 3]) -> bool {
    let Some(me) = EntityRef::from(player).position(host) else { return true };
    let d2: f64 = (0..3).map(|i| (me[i] - (f64::from(pos[i]) + 0.5)).powi(2)).sum();
    d2 > REACH * REACH
}

/// Atiende una petición de la pantalla. `None` cierra la pantalla del cliente.
pub fn serve(host: &mut dyn ServerHost, player: PlayerRef, pos: [i32; 3], req: &Request) -> Option<View> {
    let level = player.level(&*host)?;
    if !is_coffin(&*host, Some(level), pos) || too_far(&*host, player, pos) {
        return None;
    }
    let uuid = EntityRef::from(player).uuid(host)?;
    let be = host.block_entity(level, pos)?;
    let data = be.data(&*host).unwrap_or_default();
    let meta = model::read_meta(&data);
    if !model::may_access(meta.as_ref(), uuid, is_operator(&*host, uuid)) {
        return None;
    }
    let start = req.start.0.max(0) as usize;
    let mut message = None;
    match req.action.0 {
        ACTION_SYNC => {}
        ACTION_TAKE => {
            let which = Which::One { index: req.slot.0.max(0) as usize, half: req.half };
            message = Some(take_items(host, player, level, pos, which));
        }
        ACTION_TAKE_ALL => message = Some(take_items(host, player, level, pos, Which::All)),
        _ => {}
    }
    // La página se lee después de la acción, para mostrar lo que quedó.
    let data = host.block_entity(level, pos)?.data(&*host).unwrap_or_default();
    let mut view = page(&data, meta.as_ref(), start);
    // Si se vació lo último de la página, la pantalla retrocede a la última página con objetos.
    if view.stacks.is_empty() && view.total.0 > 0 {
        let last = crate::layout::first_index(crate::layout::max_scroll(view.total.0 as usize));
        view = page(&data, meta.as_ref(), last);
    }
    if let Some((text, ok)) = message {
        view.message = text;
        view.ok = ok;
    }
    Some(view)
}

/// Inventario principal del jugador como espacio libre (36 huecos, sin armadura ni mano).
fn room_of(host: &dyn Host, player: PlayerRef) -> Option<Room<StackKey>> {
    let slots = player.inventory_slots(host)?;
    let main: Vec<_> = slots.iter().filter(|(slot, _)| *slot < 36).collect();
    let mut room = Room::new(36 - main.len() as u32);
    for (_, stack) in main {
        let key = take::key_of(&stack.to_nbt(host)?)?;
        room.occupy(key, stack.count(), host.max_stack_size(stack.item()).unwrap_or(64));
    }
    Some(room)
}

/// Saca objetos del ataúd al inventario. Devuelve el mensaje y si salió bien.
fn take_items(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, pos: [i32; 3], which: Which) -> (String, bool) {
    let Some(be) = host.block_entity(level, pos) else { return ("El ataúd ya no existe".into(), false) };
    let data = be.data(&*host).unwrap_or_default();
    let items = model::read_items(&data);
    if items.is_empty() {
        return ("El ataúd está vacío".into(), false);
    }
    let Some(mut room) = room_of(&*host, player) else { return ("No se pudo leer tu inventario".into(), false) };
    let max = |id: &str| max_stack(&*host, id);
    let outcome = take::plan(&items, which, &mut room, &max);
    if outcome.given.is_empty() {
        return ("No te cabe en el inventario".into(), false);
    }
    let stacks: Option<Vec<ItemStack>> = outcome.given.iter().map(|c| ItemStack::from_saved_nbt(&*host, c)).collect();
    let Some(stacks) = stacks else { return ("No se pudo leer el objeto guardado".into(), false) };

    // 1) Se actualiza el ataúd; 2) se entrega; si la entrega falla, se restaura: sin pérdidas ni copias.
    let original = data.clone();
    let mut next = data;
    model::write_items(&outcome.remaining, &mut next);
    if be.replace_data(host, next).is_err() {
        return ("No se pudo actualizar el ataúd".into(), false);
    }
    let mut given = 0;
    for stack in stacks {
        if player.give_stack(host, stack).is_err() {
            break;
        }
        given += 1;
    }
    if given < outcome.given.len() {
        // Lo no entregado vuelve al ataúd.
        let mut back = outcome.remaining.clone();
        back.extend(outcome.given[given..].iter().cloned());
        let mut data = original;
        model::write_items(&back, &mut data);
        let _ = be.replace_data(host, data);
        return ("No se pudo entregar todo; el resto sigue en el ataúd".into(), false);
    }
    let moved = outcome.moved();
    let text = if outcome.remaining.is_empty() { format!("Has recogido {moved} objetos. El ataúd queda vacío") } else { format!("Has recogido {moved} objetos") };
    (text, true)
}

fn max_stack(host: &dyn Host, id: &str) -> u32 {
    mod_api::Identifier::parse(id)
        .ok()
        .and_then(|id| host.item_key(&id))
        .and_then(|key| host.max_stack_size(key))
        .unwrap_or(64)
}

// ---------------------------------------------------------------------------------------------
// Protección.

/// `break_block`: solo el dueño (o un operador) puede romper un ataúd con objetos de otra persona.
pub fn on_break(host: &mut dyn ServerHost, event: &mut mod_api::BreakBlockEvent<'_>) -> Flow {
    let Some(keys) = keys() else { return Flow::Continue };
    if event.state.block() != keys.coffin {
        return Flow::Continue;
    }
    let Some(player) = host.players().acting_player() else { return Flow::Continue };
    let Some(uuid) = EntityRef::from(player).uuid(host) else { return Flow::Cancel };
    let Some(level) = player.level(&*host) else { return Flow::Cancel };
    let data = host.block_entity(level, event.pos).and_then(|b| b.data(&*host)).unwrap_or_default();
    let meta = model::read_meta(&data);
    if !model::may_access(meta.as_ref(), uuid, is_operator(&*host, uuid)) {
        let owner = meta.map_or_else(String::new, |m| m.owner_name);
        bar(host, player, &format!("Este ataúd pertenece a {owner}"), false);
        return Flow::Cancel;
    }
    Flow::Continue
}

// Los objetos de un ataúd que se retira (por cualquier vía) no se pierden: `pre_remove_side_effects`
// los apunta aquí y el siguiente tick del servidor los suelta en su sitio.
struct Orphan {
    dimension: String,
    pos: [i32; 3],
    items: Vec<Compound>,
}

static ORPHANS: std::sync::Mutex<Vec<Orphan>> = std::sync::Mutex::new(Vec::new());
static ORPHANS_WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `pre_remove_side_effects`: el ataúd se retira del mundo; sus objetos se apuntan para soltarlos.
pub fn on_remove(pos: [i32; 3], data: &Compound) {
    let items = model::read_items(data);
    if items.is_empty() {
        return;
    }
    let dimension = model::read_meta(data).map_or_else(|| "minecraft:overworld".to_owned(), |m| m.dimension);
    let mut queue = ORPHANS.lock().unwrap_or_else(|e| e.into_inner());
    queue.push(Orphan { dimension, pos, items });
    ORPHANS_WAITING.store(true, std::sync::atomic::Ordering::Release);
}

/// `server_tick`: suelta los objetos de los ataúdes retirados. Una comprobación atómica por tick.
pub fn flush_orphans(host: &mut dyn ServerHost) {
    if !ORPHANS_WAITING.swap(false, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let pending = std::mem::take(&mut *ORPHANS.lock().unwrap_or_else(|e| e.into_inner()));
    let mut retry = Vec::new();
    for orphan in pending {
        let Some(level) = host.level(&orphan.dimension) else {
            retry.push(orphan);
            continue;
        };
        let at = [f64::from(orphan.pos[0]) + 0.5, f64::from(orphan.pos[1]) + 0.5, f64::from(orphan.pos[2]) + 0.5];
        let mut unspilled = Vec::new();
        for item in orphan.items {
            let spilled = ItemStack::from_saved_nbt(&*host, &item)
                .is_some_and(|stack| level.spawn_item(host, at[0], at[1], at[2], stack, 10).is_ok());
            if !spilled {
                unspilled.push(item);
            }
        }
        if !unspilled.is_empty() {
            retry.push(Orphan { dimension: orphan.dimension, pos: orphan.pos, items: unspilled });
        }
    }
    if !retry.is_empty() {
        // Nada se descarta: lo que no se pudo soltar se reintenta en el siguiente tick.
        ORPHANS.lock().unwrap_or_else(|e| e.into_inner()).extend(retry);
        ORPHANS_WAITING.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// `block_burn`: el fuego no quema ataúdes.
pub fn on_burn(host: &dyn mod_api::LevelHost, event: &mod_api::BlockBurnEvent) -> Flow {
    let pos = [event.pos.x, event.pos.y, event.pos.z];
    let ours = host.block_state(pos).and_then(|state| host.state_block(state).map(|b| b == crate::COFFIN_ID)).unwrap_or(false);
    if ours { Flow::Cancel } else { Flow::Continue }
}

/// `explosion_detonate`: los ataúdes salen de la lista de bloques que vuela una explosión.
pub fn on_explosion(host: &mut dyn ServerHost, event: &mut mod_api::ExplosionDetonateEvent<'_>) {
    let Some(level) = host.level(event.dimension) else { return };
    let host: &dyn Host = &*host;
    event.blocks.retain(|pos| !is_coffin(host, Some(level), *pos));
}
