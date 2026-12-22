//! Dynamic Light: an item that emits light lights the way when a player holds it.
//!
//! Every server tick, a player holding (either hand) an item whose block emits light gets an
//! invisible `dynamic_light:light` block at head height, with the level of the brightest held
//! item. The previous block is removed when the player moves, stops holding the item,
//! disconnects or changes world. Players in the same cell share one block, with the level of the
//! brightest of them: it stays until the last one leaves.
use std::collections::HashMap;
use std::sync::Mutex;

use mod_api::{
    self, BlockKey, BlockState, BlockUpdateFlags, Hand, Hooks, HostSide, ItemStack, LevelRef,
    PlayerLoggedOutEvent, PlayerTickPostEvent, ServerHost, StateConstraint,
};
use mod_api::HostBlockStates;

const LIGHT_BLOCK: &str = "dynamic_light:light";

type Pos = [i32; 3];

/// What to do with a player's light block this tick.
#[derive(Debug, PartialEq, Eq)]
enum Plan {
    /// Nothing to do.
    Keep,
    /// Remove the old block (if any) and place `level` at `to`.
    Move { remove: Option<Pos>, to: Pos, level: u8 },
    /// Remove the old block.
    Clear(Pos),
}

/// Pure decision: where the player's light block was, where it should be, and at what level.
fn plan(old: Option<(Pos, u8)>, target: Option<(Pos, u8)>) -> Plan {
    match (old, target) {
        (None, None) => Plan::Keep,
        (Some((pos, _)), None) => Plan::Clear(pos),
        (Some(old), Some(new)) if old == new => Plan::Keep,
        (old, Some((to, level))) => Plan::Move {
            remove: old.map(|(pos, _)| pos).filter(|pos| *pos != to),
            to,
            level,
        },
    }
}

/// The block position at head height of a player standing at `position`.
fn head_cell(position: [f64; 3]) -> Pos {
    [
        position[0].floor() as i32,
        (position[1] + 1.0).floor() as i32,
        position[2].floor() as i32,
    ]
}

/// The brightest level the other players (all but `player`) need at `pos` of `level`, if any does.
fn others_level<L: PartialEq>(
    placed: &HashMap<u128, (L, Pos, u8)>,
    player: u128,
    level: &L,
    pos: Pos,
) -> Option<u8> {
    placed
        .iter()
        .filter(|(uuid, (l, p, _))| **uuid != player && l == level && *p == pos)
        .map(|(_, (_, _, light))| *light)
        .max()
}

#[derive(Default)]
struct Mod {
    /// Player uuid -> (light block position, level) currently placed for them.
    placed: Mutex<HashMap<u128, (LevelRef, Pos, u8)>>,
}

/// The light a held item gives: the emission of its block's default state.
fn item_light(host: &mut dyn ServerHost, stack: &ItemStack) -> u8 {
    let Some(block) = host.item_block(stack.item()) else {
        return 0;
    };
    let states = host.block_states();
    let Ok(state) = BlockState::of(&states, block, &[]) else {
        return 0;
    };
    states.light_emission(state).unwrap_or(0).min(15)
}

/// The light state of `level` for the mod's block.
fn light_state(host: &mut dyn ServerHost, block: BlockKey, level: u8) -> Option<BlockState> {
    let states = host.block_states();
    BlockState::of(&states, block, &[StateConstraint::new("level", level.to_string())]).ok()
}

/// Remove our block at `pos` if it is still ours (never touch what replaced it).
fn remove_light(host: &mut dyn ServerHost, level: LevelRef, block: BlockKey, pos: Pos) {
    if level.block(host, pos) != Some(block) {
        return;
    }
    let air = host.block_key("minecraft:air");
    let Some(air) = air else { return };
    let states = host.block_states();
    if let Ok(state) = BlockState::of(&states, air, &[]) {
        let _ = level.set_block(host, pos, state, BlockUpdateFlags::CLIENTS);
    }
}

impl Mod {
    /// `player` no longer needs the light at `pos`: leave it at the level the other players there
    /// need, or remove it when there are none.
    fn release_light(
        &self,
        host: &mut dyn ServerHost,
        player: u128,
        level: LevelRef,
        block: BlockKey,
        pos: Pos,
    ) {
        let others = others_level(&self.placed.lock().unwrap(), player, &level, pos);
        let Some(light) = others else {
            remove_light(host, level, block, pos);
            return;
        };
        if level.block(host, pos) != Some(block) {
            return;
        }
        if let Some(state) = light_state(host, block, light) {
            let _ = level.set_block(host, pos, state, BlockUpdateFlags::CLIENTS);
        }
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn player_tick_post(&self, host: HostSide, event: &mut PlayerTickPostEvent) {
        // The world and the inventory belong to the server.
        let HostSide::Server(host) = host else { return };
        let player = event.player;
        let uuid = player.uuid();
        let Some(light_block) = host.block_key(LIGHT_BLOCK) else { return };
        let (Some(level), Some(position)) =
            (player.level(host), player.entity().position(host))
        else {
            return;
        };

        // Brightest light among both hands.
        let living = mod_api::LivingRef::new(player.entity());
        let mut best = 0u8;
        for hand in Hand::BOTH {
            if let Some(stack) = living.hand_item(host, hand) {
                best = best.max(item_light(host, &stack));
            }
        }

        let cell = head_cell(position);
        let target = if best > 0 {
            // Only into empty air, or over our own block.
            let here = level.block(host, cell);
            let air = host.block_key("minecraft:air");
            (here == air || here == Some(light_block)).then_some((cell, best))
        } else {
            None
        };

        let old = self
            .placed
            .lock()
            .unwrap()
            .get(&uuid)
            .filter(|(l, _, _)| *l == level)
            .map(|&(_, pos, l)| (pos, l));
        // Changed world: the old block stays in its own world; clear it there first.
        let stale = self
            .placed
            .lock()
            .unwrap()
            .get(&uuid)
            .filter(|(l, _, _)| *l != level)
            .copied();
        if let Some((old_level, pos, _)) = stale {
            self.release_light(host, uuid, old_level, light_block, pos);
            self.placed.lock().unwrap().remove(&uuid);
        }
        match plan(old, target) {
            Plan::Keep => {}
            Plan::Clear(pos) => {
                self.release_light(host, uuid, level, light_block, pos);
                self.placed.lock().unwrap().remove(&uuid);
            }
            Plan::Move { remove, to, level: l } => {
                if let Some(pos) = remove {
                    self.release_light(host, uuid, level, light_block, pos);
                }
                // Never dim the light of a brighter player in the same cell.
                let others = others_level(&self.placed.lock().unwrap(), uuid, &level, to);
                let shown = others.map_or(l, |other| other.max(l));
                if let Some(state) = light_state(host, light_block, shown) {
                    let _ = level.set_block(host, to, state, BlockUpdateFlags::CLIENTS);
                    self.placed.lock().unwrap().insert(uuid, (level, to, l));
                }
            }
        }
    }

    fn player_logged_out(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        let old = self.placed.lock().unwrap().remove(&event.player);
        if let (Some((level, pos, _)), Some(block)) = (old, host.block_key(LIGHT_BLOCK)) {
            self.release_light(host, event.player, level, block, pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_light_nothing_to_do() {
        assert_eq!(plan(None, None), Plan::Keep);
    }

    #[test]
    fn first_light_is_placed() {
        assert_eq!(
            plan(None, Some(([1, 2, 3], 14))),
            Plan::Move { remove: None, to: [1, 2, 3], level: 14 }
        );
    }

    #[test]
    fn same_cell_and_level_is_kept() {
        assert_eq!(plan(Some(([1, 2, 3], 14)), Some(([1, 2, 3], 14))), Plan::Keep);
    }

    #[test]
    fn moving_removes_the_old_block() {
        assert_eq!(
            plan(Some(([1, 2, 3], 14)), Some(([2, 2, 3], 14))),
            Plan::Move { remove: Some([1, 2, 3]), to: [2, 2, 3], level: 14 }
        );
    }

    #[test]
    fn level_change_in_place_does_not_remove() {
        assert_eq!(
            plan(Some(([1, 2, 3], 10)), Some(([1, 2, 3], 14))),
            Plan::Move { remove: None, to: [1, 2, 3], level: 14 }
        );
    }

    #[test]
    fn dropping_the_item_clears() {
        assert_eq!(plan(Some(([1, 2, 3], 14)), None), Plan::Clear([1, 2, 3]));
    }

    #[test]
    fn head_cell_is_one_block_above_the_feet() {
        assert_eq!(head_cell([0.5, 64.0, -0.5]), [0, 65, -1]);
    }

    #[test]
    fn a_shared_cell_keeps_the_brightest_other_level() {
        let cell = [1, 2, 3];
        let placed = HashMap::from([(1, (0, cell, 15)), (2, (0, cell, 10)), (3, (0, cell, 14))]);
        // Player 1 leaves: 3 is the brightest left. Player 2 leaves: 1 still is.
        assert_eq!(others_level(&placed, 1, &0, cell), Some(14));
        assert_eq!(others_level(&placed, 2, &0, cell), Some(15));
    }

    #[test]
    fn the_last_player_in_a_cell_leaves_nobody() {
        let placed = HashMap::from([(1, (0, [1, 2, 3], 14))]);
        assert_eq!(others_level(&placed, 1, &0, [1, 2, 3]), None);
    }

    #[test]
    fn other_cells_and_other_worlds_do_not_count() {
        let cell = [1, 2, 3];
        let placed = HashMap::from([(1, (0, cell, 14)), (2, (0, [1, 2, 4], 14)), (3, (1, cell, 14))]);
        assert_eq!(others_level(&placed, 1, &0, cell), None);
    }
}
