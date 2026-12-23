//! Lo que el cliente tiene que saber aparte. El juego no aplica en él los cambios de un datapack a
//! los encantamientos de vanilla: su yunque enseñaría Filo V donde el servidor da Filo VI.
use crate::levels;
use mod_api::{AnvilUpdateEvent, ClientHost, Compound, ItemStack, Tag};
use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Relaxed);
}

/// Si el servidor (o el mundo propio) usa los niveles de este mod.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Con este coste o más, el yunque no da nada fuera del creativo.
const TOO_EXPENSIVE: i32 = 40;
const BOOK: &str = "minecraft:enchanted_book";

type Levels = Vec<(String, u32)>;

/// Lo que cambia al unir `right` en `left` con los niveles del mod: los encantamientos que quedan y
/// cuánto más (o menos) cuesta que con los de vanilla. `cost` es el coste de vanilla por nivel.
fn combine(
    left: &Levels,
    right: &Levels,
    book: bool,
    cost: impl Fn(&str) -> i32,
    allowed: impl Fn(&str, &Levels) -> bool,
) -> (Levels, i32) {
    let fee = |cost: i32| if book { (cost / 2).max(1) } else { cost };
    let mut levels = left.clone();
    let mut delta = 0;
    for (id, added) in right {
        let Some(raised) = levels::raised_by(id) else { continue };
        if !allowed(id, &levels) {
            continue;
        }
        let at = levels.iter().position(|(other, _)| other == id);
        let current = at.map_or(0, |at| levels[at].1);
        let level = if current == *added { added + 1 } else { current.max(*added) };
        let (before, now) = (level.min(raised.vanilla), level.min(raised.max));
        let vanilla = cost(id);
        delta += fee((vanilla / 2).max(1)) * now as i32 - fee(vanilla) * before as i32;
        match at {
            Some(at) => levels[at].1 = now,
            None => levels.push((id.clone(), now)),
        }
    }
    (levels, delta)
}

fn of(stack: &ItemStack) -> (Levels, bool) {
    let stored = stack.stored_enchantments();
    if stored.is_empty() { (stack.enchantments(), false) } else { (stored, true) }
}

/// Rehace el resultado del yunque del cliente con los niveles del mod. El servidor calcula el suyo
/// aparte y es el que vale.
pub fn anvil(host: &dyn ClientHost, event: &mut AnvilUpdateEvent<'_>) {
    let update = &mut *event.update;
    let Some(right) = &update.right else { return };
    let known = host.enchantments();
    let info = |id: &str| known.iter().find(|e| e.id == id);
    let (added, book) = of(right);
    // Si el cliente ya tiene los niveles nuevos, el resultado del juego está bien.
    let up_to_date = |id: &str| {
        levels::raised_by(id).is_some_and(|r| info(id).is_some_and(|e| e.max_level != r.vanilla))
    };
    if !active() || added.is_empty() || added.iter().any(|(id, _)| up_to_date(id)) {
        return;
    }
    let (own, _) = of(&update.left);
    let item = update.left.item();
    let on_book = crate::tooltip::is(host, &update.left, BOOK);
    let creative = host.local_player().and_then(|p| p.is_creative(host)).unwrap_or(false);
    let (levels, delta) = combine(
        &own,
        &added,
        book,
        |id| info(id).map_or(1, |e| e.anvil_cost as i32),
        |id, present| {
            (on_book || creative || host.enchantment_supports(id, item))
                && present.iter().all(|(other, _)| other == id || host.enchantments_compatible(id, other))
        },
    );
    if levels == own && delta == 0 {
        return;
    }
    let cost = update.xp_cost + delta;
    // Sin resultado por ser «demasiado caro» para vanilla: se rehace desde el objeto. Cualquier otro
    // «sin resultado» es que no se pueden unir.
    let output = match update.output.take() {
        Some(output) => Some(output),
        None if update.xp_cost >= TOO_EXPENSIVE => Some(rebuilt(host, &update.left, right, update.name.as_deref(), book)),
        None => return,
    };
    update.xp_cost = cost;
    if cost >= TOO_EXPENSIVE && !creative {
        return;
    }
    update.output = output.map(|mut output| {
        let list: Compound = levels.iter().map(|(id, level)| (id.as_str().into(), Tag::Int(*level as i32))).collect();
        let key = if on_book { "minecraft:stored_enchantments" } else { "minecraft:enchantments" };
        patch(&mut output, key, Tag::Compound(list));
        output
    });
}

/// El objeto de la izquierda con lo demás que hace el yunque: reparar con otro igual, el nombre y el
/// recargo por trabajos anteriores.
fn rebuilt(host: &dyn ClientHost, left: &ItemStack, right: &ItemStack, name: Option<&str>, book: bool) -> ItemStack {
    let mut output = left.clone();
    let worked = levels::repair_cost(left).max(levels::repair_cost(right));
    if !book && let Some(max) = host.max_damage(left.item()) {
        let repaired = max.saturating_sub(right.damage()) + max * 12 / 100;
        output.set_damage(left.damage().saturating_sub(repaired));
    }
    if let Some(name) = name.filter(|name| !name.trim().is_empty()) {
        patch(&mut output, "minecraft:custom_name", Tag::String(name.into()));
    }
    patch(&mut output, "minecraft:repair_cost", Tag::Int(worked.saturating_mul(2).saturating_add(1)));
    output
}

fn patch(stack: &mut ItemStack, key: &str, value: Tag) {
    let patch: Compound = [(key.into(), value)].into_iter().collect();
    if let Err(error) = stack.apply_components(&patch) {
        eprintln!("better_enchants: no se pudo cambiar {key} en el yunque: {error:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(levels: &[(&str, u32)]) -> Levels {
        levels.iter().map(|(name, level)| (format!("minecraft:{name}"), *level)).collect()
    }

    fn vanilla_cost(id: &str) -> i32 {
        match id {
            "minecraft:looting" => 4,
            "minecraft:thorns" => 8,
            _ => 1,
        }
    }

    #[test]
    fn two_equal_levels_go_past_vanilla() {
        let nine = list(&[("sharpness", 9)]);
        // Vanilla cobraba 5 niveles; ahora son 10.
        assert_eq!(combine(&nine, &nine, true, vanilla_cost, |_, _| true), (list(&[("sharpness", 10)]), 5));
        let ten = list(&[("sharpness", 10)]);
        assert_eq!(combine(&ten, &ten, true, vanilla_cost, |_, _| true).0, ten);
    }

    #[test]
    fn half_cost_is_counted() {
        let (levels, delta) = combine(&list(&[("looting", 3)]), &list(&[("looting", 3)]), true, vanilla_cost, |_, _| true);
        assert_eq!(levels, list(&[("looting", 4)]));
        // Vanilla: 2 por nivel, a III = 6; el mod: 1 por nivel, a IV = 4.
        assert_eq!(delta, -2);
    }

    #[test]
    fn others_are_left_alone() {
        let own = list(&[("sharpness", 5)]);
        assert_eq!(combine(&own, &list(&[("smite", 5)]), true, vanilla_cost, |_, _| false), (own.clone(), 0));
        assert_eq!(combine(&own, &list(&[("mending", 1)]), true, vanilla_cost, |_, _| true), (own, 0));
    }
}
