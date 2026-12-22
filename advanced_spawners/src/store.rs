//! Conversión entre `SpawnerConfig` y el NBT guardado en el bloque (y en el objeto de Toque de Seda).
use crate::rules::SpawnerConfig;
use mod_api::{Compound, Tag};

fn get_i(c: &Compound, k: &str) -> Option<i32> {
    match c.get(&k.into())? {
        Tag::Int(v) => Some(*v),
        Tag::Byte(v) => Some(i32::from(*v)),
        _ => None,
    }
}
fn get_s(c: &Compound, k: &str) -> Option<String> {
    match c.get(&k.into())? {
        Tag::String(s) => Some(s.to_string_lossy()),
        _ => None,
    }
}

pub fn read(c: &Compound) -> SpawnerConfig {
    let d = SpawnerConfig::default();
    let flag = |k: &str, def: bool| get_i(c, k).map_or(def, |v| v != 0);
    SpawnerConfig {
        mob: get_s(c, "Mob").filter(|s| !s.is_empty()),
        variant: get_s(c, "Variant").unwrap_or_default(),
        radius: get_i(c, "Radius").unwrap_or(d.radius).clamp(crate::rules::RADIUS_MIN, crate::rules::RADIUS_MAX),
        speed_level: get_i(c, "Speed").unwrap_or(0).clamp(0, 7) as u8,
        cap_level: get_i(c, "Capacity").unwrap_or(0).clamp(0, 3) as u8,
        freeze: flag("Freeze", false),
        peaceful: flag("Peaceful", false),
        chunk_load: flag("ChunkLoad", false),
        active: flag("Active", true),
    }
}

pub fn write(cfg: &SpawnerConfig, c: &mut Compound) {
    let s = |v: &str| Tag::String(v.into());
    c.insert("Mob".into(), s(cfg.mob.as_deref().unwrap_or("")));
    c.insert("Variant".into(), s(&cfg.variant));
    c.insert("Radius".into(), Tag::Int(cfg.radius));
    c.insert("Speed".into(), Tag::Int(i32::from(cfg.speed_level)));
    c.insert("Capacity".into(), Tag::Int(i32::from(cfg.cap_level)));
    c.insert("Freeze".into(), Tag::Byte(cfg.freeze as i8));
    c.insert("Peaceful".into(), Tag::Byte(cfg.peaceful as i8));
    c.insert("ChunkLoad".into(), Tag::Byte(cfg.chunk_load as i8));
    c.insert("Active".into(), Tag::Byte(cfg.active as i8));
}

pub fn read_variant(c: &Compound) -> Option<Compound> {
    match c.get(&"VariantData".into())? {
        Tag::Compound(v) => Some(v.clone()),
        _ => None,
    }
}
pub fn write_variant(c: &mut Compound, v: Option<Compound>) {
    match v {
        Some(v) => c.insert("VariantData".into(), Tag::Compound(v)),
        None => c.remove(&"VariantData".into()),
    };
}

pub fn seed(c: &Compound) -> u64 {
    match c.get(&"Seed".into()) {
        Some(Tag::Long(v)) => *v as u64 | 1,
        _ => 0x1234_5678_9ABC_DEF1,
    }
}

pub fn elapsed(c: &Compound) -> u32 {
    get_i(c, "Elapsed").unwrap_or(0).max(0) as u32
}
pub fn set_elapsed(c: &mut Compound, v: u32) {
    c.insert("Elapsed".into(), Tag::Int(v as i32));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_keeps_everything() {
        let mut cfg = SpawnerConfig::default();
        cfg.set_mob("minecraft:cat", "{variant:\"minecraft:tabby\"}").unwrap();
        cfg.radius = 11;
        cfg.speed_level = 5;
        cfg.cap_level = 2;
        cfg.freeze = true;
        cfg.peaceful = true;
        cfg.chunk_load = true;
        cfg.active = false;
        let mut c = Compound::new();
        write(&cfg, &mut c);
        assert_eq!(read(&c), cfg);
    }

    #[test]
    fn empty_compound_is_default_empty_spawner() {
        assert_eq!(read(&Compound::new()), SpawnerConfig::default());
    }
}
