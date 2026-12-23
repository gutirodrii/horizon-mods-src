//! Lo que se ve al pasar por encima de un objeto: qué hace cada encantamiento, y el daño y la
//! protección de verdad.
use crate::levels::{self, AttributeLine};
use mod_api::{ClientHost, EquipmentSlot, Identifier, ItemStack, ItemTooltipEvent, Text, text::TextContent};

/// El verde con el que el juego escribe el daño total.
const TOTAL: &str = "dark_green";
const DETAIL: &str = "dark_gray";

fn colored(key: &str, value: String, color: &str) -> Text {
    let mut text = Text::translate(key, vec![Text::literal(value)]);
    text.style.color = Some(color.to_owned());
    text
}

fn level(levels: &[(String, u32)], name: &str) -> u32 {
    levels
        .iter()
        .find(|(id, _)| id.strip_prefix("minecraft:") == Some(name))
        .map_or(0, |(_, level)| *level)
}

/// Los puntos de Protección de un objeto contra cualquier daño.
fn protection(stack: &ItemStack) -> u32 {
    level(&stack.enchantments(), "protection")
}

fn is_armor(host: &dyn ClientHost, stack: &ItemStack) -> bool {
    Identifier::parse("minecraft:enchantable/armor")
        .ok()
        .and_then(|id| host.tags().key(&id))
        .and_then(|tag| host.tags().is_in_tag(stack.item(), tag))
        .unwrap_or(false)
}

/// Si `stack` es del objeto `item`.
pub fn is(host: &dyn ClientHost, stack: &ItemStack, item: &str) -> bool {
    Identifier::parse(item)
        .ok()
        .and_then(|id| host.item_key(&id))
        == Some(stack.item())
}

/// Escribe el daño de verdad en la línea verde de ataque, y debajo el que hace a los mobs a los
/// que afecta Golpeo, Perdición de los artrópodos o Empalamiento.
fn attack(host: &dyn ClientHost, own: &[(String, u32)], lines: &mut Vec<(Text, u32)>) {
    let Some(name) = host.translate("attribute.name.attack_damage") else { return };
    let mut found = None;
    for (at, (text, _)) in lines.iter().enumerate() {
        let Ok(line) = host.text_string(text) else { continue };
        // Solo la línea del total empieza por un espacio; «+2 Daño de ataque» es un añadido.
        if line.starts_with(' ')
            && let Some(parsed) = AttributeLine::parse(&line, &name)
        {
            let total = parsed.value + levels::damage("sharpness", level(own, "sharpness")).unwrap_or(0.0);
            found = Some((at, total, parsed.with(total)));
            break;
        }
    }
    let Some((at, total, line)) = found else { return };
    let mut text = Text::literal(line);
    text.style = lines[at].0.style.clone();
    lines[at].0 = text;
    for (enchantment, key) in [
        ("impaling", "better_enchants.total.aquatic"),
        ("bane_of_arthropods", "better_enchants.total.arthropods"),
        ("smite", "better_enchants.total.undead"),
    ] {
        if let Some(extra) = levels::damage(enchantment, level(own, enchantment)) {
            let text = colored(key, levels::number(total + extra), TOTAL);
            lines.insert(at + 1, (Text::literal(" ").append(text), u32::MAX));
        }
    }
}

pub fn edit(host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
    let own = event.stack.enchantments();
    let stored = event.stack.stored_enchantments();
    if (own.is_empty() && stored.is_empty()) || !crate::client::active() {
        return;
    }
    let mut last = None;
    for (at, (text, _)) in event.lines.iter_mut().enumerate() {
        let TextContent::Translatable { key, .. } = &text.content else { continue };
        let Some(name) = key.strip_prefix("enchantment.minecraft.") else { continue };
        last = Some(at);
        let level = level(&own, name).max(level(&stored, name));
        let effect = if name == "unbreaking" && level > 0 {
            let times = levels::durability(level, is_armor(host, event.stack));
            Some(("better_enchants.effect.durability", levels::number(times)))
        } else {
            levels::effect(name, level)
        };
        if let Some((key, value)) = effect {
            let detail = Text::literal(" (").append(Text::translate(key, vec![Text::literal(value)]));
            let mut detail = detail.append(Text::literal(")"));
            detail.style.color = Some(DETAIL.to_owned());
            text.children.push(detail);
        }
    }
    let Some(last) = last else { return };
    let mut totals = Vec::new();
    let power = level(&own, "power");
    if power > 0 && is(host, event.stack, "minecraft:bow") {
        let least = levels::full_draw_arrow(power);
        // A plena carga siempre es crítica: suma al azar de 0 a la mitad más 1.
        let most = least + (least / 2.0).floor() + 1.0;
        totals.push(("better_enchants.total.arrow", format!("{}–{}", levels::number(least), levels::number(most))));
    }
    if protection(event.stack) > 0 {
        let worn = worn_protection(host);
        if worn > 0 {
            let less = 100.0 * (1.0 - levels::damage_left(worn));
            totals.push(("better_enchants.total.worn", levels::number(less)));
        }
    }
    // Primero las líneas de ataque: están más abajo y no mueven `last`.
    attack(host, &own, event.lines);
    for (key, value) in totals {
        event.lines.insert(last + 1, (colored(key, value, TOTAL), u32::MAX));
    }
}

fn worn_protection(host: &dyn ClientHost) -> u32 {
    let Some(living) = host.local_player().and_then(|p| host.living(p.entity())) else { return 0 };
    [EquipmentSlot::Head, EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet]
        .into_iter()
        .filter_map(|slot| living.equipment(host, slot))
        .map(|stack| protection(&stack))
        .sum()
}
