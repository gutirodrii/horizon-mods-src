//! Lado servidor: recibe la petición, la valida con sus límites y construye.
//!
//! El cliente solo pide (modo, puntos, material); el servidor recalcula el plan con el mundo real,
//! comprueba que el jugador lleva la varita y gasta el material del inventario (salvo en creativo).
use crate::config;
use crate::net::{BuildRequest, MAX_ID_LEN};
use crate::plan::{self, Params};
use crate::shape::MAX_SHAPE;
use crate::world::{GameWorld, plain_stack, usable_material};
use mod_api::{
    BlockState, BlockUpdateFlags, EntityRef, Hand, HostBlockStates, IPayloadContext, LivingRef,
    PlayerRef, ServerHost, Text,
};

/// Id del objeto de la varita.
pub const WAND_ID: &str = "building_wand:building_wand";

/// Atiende una petición de construir.
pub fn handle(req: BuildRequest, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let player = cx.player().map_err(|e| format!("{e:?}"))?;
    let host = cx.server_host().map_err(|e| format!("{e:?}"))?;
    run(host, player, &req);
    Ok(())
}

fn say(host: &mut dyn ServerHost, player: PlayerRef, key: &str, args: &[u32]) {
    let args = args.iter().map(|n| Text::literal(n.to_string())).collect();
    let _ = player.action_bar(host, Text::translate(key, args));
}

/// ¿Lleva el jugador la varita en alguna mano?
fn holds_wand(host: &dyn mod_api::Host, player: PlayerRef) -> bool {
    let living = LivingRef::new(EntityRef::from(player));
    [Hand::Main, Hand::Off].into_iter().any(|hand| {
        living
            .hand_item(host, hand)
            .is_some_and(|s| s.count() > 0 && s.item().id(host) == WAND_ID)
    })
}

/// Unidades de `id` que lleva el jugador.
pub fn count_item(host: &dyn mod_api::Host, player: PlayerRef, id: &str) -> u32 {
    player
        .inventory_slots(host)
        .unwrap_or_default()
        .iter()
        .filter(|(_, st)| st.item().id(host) == id && plain_stack(st))
        .map(|(_, st)| st.count())
        .sum()
}

/// Quita `n` unidades de `id` del inventario (mano incluida).
fn take_item(host: &mut dyn ServerHost, player: PlayerRef, id: &str, mut n: u32) {
    for (slot, st) in player.inventory_slots(&*host).unwrap_or_default() {
        if n == 0 {
            break;
        }
        if st.item().id(&*host) != id || !plain_stack(&st) {
            continue;
        }
        let take = n.min(st.count());
        n -= take;
        let _ = player.set_inventory_slot(host, slot, st.shrink(take));
    }
}

fn run(host: &mut dyn ServerHost, player: PlayerRef, req: &BuildRequest) {
    if req.item.len() > MAX_ID_LEN {
        return;
    }
    let Some(shape) = req.shape() else { return };
    if shape.len() > MAX_SHAPE {
        say(host, player, "building_wand.msg.too_big", &[]);
        return;
    }
    if !holds_wand(&*host, player) {
        return;
    }
    let Some(level) = player.level(&*host) else {
        return;
    };
    let Some(eye) = EntityRef::from(player).eye_position(&*host) else {
        return;
    };
    let creative = player.is_creative(&*host).unwrap_or(false);
    let limits = config::limits();

    // El material: un bloque que el jugador tiene (o, en creativo, cualquiera).
    let from_inventory = player
        .inventory_slots(&*host)
        .unwrap_or_default()
        .into_iter()
        .find(|(_, st)| st.item().id(&*host) == req.item && plain_stack(st))
        .and_then(|(_, st)| host.item_block(st.item()));
    let block = from_inventory.or_else(|| {
        if creative {
            host.block_key(&req.item)
        } else {
            None
        }
    });
    let Some(block) = block else {
        say(host, player, "building_wand.msg.no_material", &[]);
        return;
    };
    if !usable_material(&block.id(&*host)) {
        say(host, player, "building_wand.msg.bad_material", &[]);
        return;
    }
    let Ok(state) = BlockState::of(&host.block_states(), block, &[]) else {
        return;
    };
    let available = if creative {
        None
    } else {
        Some(count_item(&*host, player, &req.item))
    };

    let params = Params {
        shape,
        replace: req.replace,
        limits,
        eye,
        available,
    };
    let planned = {
        let world = GameWorld {
            host: &*host,
            level,
            target: block,
            check_block_entities: true,
        };
        plan::compute(&world, &params)
    };

    let mut placed = 0u32;
    let todo: Vec<_> = planned.placeable().copied().collect();
    for entry in todo {
        if entry.replaces && !creative {
            // Lo que había no se pierde: cae como si se hubiera roto.
            if let Ok(Some(drops)) = level.block_drops(host, entry.pos, None, Some(EntityRef::from(player))) {
                let [x, y, z] = entry.pos;
                for stack in drops {
                    let _ = level.spawn_item(
                        host,
                        f64::from(x) + 0.5,
                        f64::from(y) + 0.5,
                        f64::from(z) + 0.5,
                        stack,
                        10,
                    );
                }
            }
        }
        let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
        if matches!(level.set_block(host, entry.pos, state, flags), Ok(true)) {
            placed += 1;
        }
    }
    if !creative && placed > 0 {
        take_item(host, player, &req.item, placed);
    }

    let skipped = u32::try_from(planned.total).unwrap_or(u32::MAX).saturating_sub(placed);
    if placed == 0 {
        say(host, player, "building_wand.msg.nothing", &[]);
    } else if skipped > 0 {
        say(host, player, "building_wand.msg.built_partial", &[placed, skipped]);
    } else {
        say(host, player, "building_wand.msg.built", &[placed]);
    }
}
