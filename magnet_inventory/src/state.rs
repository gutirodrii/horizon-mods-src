//! El estado encendido/apagado del imán, guardado en el propio objeto.
//!
//! Vive en `minecraft:custom_data` (`{magnet_active: 1b}`), así que viaja con el objeto: si lo
//! guardas en un cofre, lo sueltas o lo cambias de hueco, sigue como lo dejaste. Mientras está
//! encendido también lleva el brillo de encantamiento, el «efecto discreto en el propio objeto».
use mod_api::{Component, ItemStack, StackError, Tag};

/// La clave dentro de `custom_data`.
pub const FLAG: &str = "magnet_active";

const CUSTOM_DATA: &str = "minecraft:custom_data";
const GLINT: &str = "minecraft:enchantment_glint_override";

/// Un componente tal cual: su valor es el NBT crudo.
struct Raw(&'static str);

impl Component for Raw {
    type Value = Tag;
    fn id(&self) -> &str {
        self.0
    }
    fn decode(&self, value: &Tag) -> Option<Tag> {
        Some(value.clone())
    }
    fn encode(&self, value: Tag) -> Tag {
        value
    }
}

/// ¿Dice este `custom_data` que el imán está encendido?
pub fn flag_in(custom: Option<&Tag>) -> bool {
    match custom {
        Some(Tag::Compound(map)) => map.iter().any(|(k, v)| k.to_string().is_ok_and(|k| k == FLAG) && matches!(v, Tag::Byte(b) if *b != 0)),
        _ => false,
    }
}

/// El `custom_data` con el interruptor puesto (respetando el resto de lo que hubiera).
pub fn with_flag(custom: Option<Tag>, on: bool) -> Option<Tag> {
    let mut map = match custom {
        Some(Tag::Compound(map)) => map,
        _ => Default::default(),
    };
    if on {
        map.insert(FLAG.into(), Tag::Byte(1));
    } else {
        map.retain(|k, _| !k.to_string().is_ok_and(|k| k == FLAG));
    }
    // Un `custom_data` vacío no se guarda: el objeto vuelve a ser idéntico a uno nuevo y apila.
    (!map.is_empty()).then_some(Tag::Compound(map))
}

/// ¿Está encendido este imán?
pub fn is_on(stack: &ItemStack) -> bool {
    flag_in(stack.get(&Raw(CUSTOM_DATA)).as_ref())
}

/// Enciende o apaga el imán: el interruptor y el brillo.
pub fn set_on(stack: &mut ItemStack, on: bool) -> Result<(), StackError> {
    let custom = Raw(CUSTOM_DATA);
    match with_flag(stack.get(&custom), on) {
        Some(tag) => stack.set(&custom, tag)?,
        None => stack.remove(&custom),
    }
    let glint = Raw(GLINT);
    if on {
        stack.set(&glint, Tag::Byte(1))?;
    } else {
        stack.remove(&glint);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(entries: &[(&str, Tag)]) -> Tag {
        Tag::Compound(entries.iter().map(|(k, v)| ((*k).into(), v.clone())).collect())
    }

    #[test]
    fn no_data_means_off() {
        assert!(!flag_in(None));
        assert!(!flag_in(Some(&compound(&[]))));
        assert!(!flag_in(Some(&Tag::Int(1))));
    }

    #[test]
    fn the_flag_reads_back() {
        let on = with_flag(None, true);
        assert!(flag_in(on.as_ref()));
        let off = with_flag(on, false);
        assert!(!flag_in(off.as_ref()));
        assert_eq!(off, None, "apagado y sin más datos no deja custom_data");
    }

    #[test]
    fn a_zero_byte_is_off() {
        assert!(!flag_in(Some(&compound(&[(FLAG, Tag::Byte(0))]))));
    }

    #[test]
    fn other_custom_data_is_kept() {
        let other = compound(&[("otro_mod", Tag::Int(5))]);
        let on = with_flag(Some(other.clone()), true).unwrap();
        assert!(flag_in(Some(&on)));
        let Tag::Compound(map) = &on else { panic!("no es un compuesto") };
        assert!(map.iter().any(|(k, v)| k.to_string().is_ok_and(|k| k == "otro_mod") && *v == Tag::Int(5)));
        assert_eq!(with_flag(Some(on), false), Some(other));
    }
}
