//! Datos del ataúd y su formato en NBT. Todo es lógica pura (sin el juego), para poder probarla.
//!
//! Los objetos se guardan como una lista de compuestos NBT opacos (la forma que da
//! `ItemStack::to_nbt`): así se conservan íntegros cantidad, encantamientos, componentes y
//! nombres, y no hay límite de huecos ni de stacks.
use mod_api::{Compound, Tag};

/// Clave del compuesto del ataúd dentro de los datos de la entidad de bloque.
const META: &str = "coffin";
const ITEMS: &str = "items";

/// Quién murió, dónde y cuándo: lo que identifica una muerte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub owner: u128,
    pub owner_name: String,
    pub dimension: String,
    pub death_pos: [i32; 3],
    pub placed_pos: [i32; 3],
    /// Marca temporal de creación, en milisegundos desde el epoch.
    pub created_ms: i64,
    /// Identificador único de la muerte.
    pub death_id: String,
}

fn string(tag: Option<&Tag>) -> Option<String> {
    match tag? {
        Tag::String(s) => s.to_string().ok(),
        _ => None,
    }
}

fn pos(tag: Option<&Tag>) -> Option<[i32; 3]> {
    match tag? {
        Tag::IntArray(v) if v.len() == 3 => Some([v[0], v[1], v[2]]),
        _ => None,
    }
}

fn long(tag: Option<&Tag>) -> Option<i64> {
    match tag? {
        Tag::Long(v) => Some(*v),
        _ => None,
    }
}

/// UUID como texto hexadecimal de 32 dígitos (sin guiones).
pub fn uuid_text(uuid: u128) -> String {
    format!("{uuid:032x}")
}

pub fn uuid_from_text(text: &str) -> Option<u128> {
    (text.len() == 32).then(|| u128::from_str_radix(text, 16).ok()).flatten()
}

/// Escribe los metadatos en los datos del bloque, sin tocar los objetos.
pub fn write_meta(meta: &Meta, data: &mut Compound) {
    let m = Compound::from_iter([
        ("owner".into(), Tag::String(uuid_text(meta.owner).as_str().into())),
        ("owner_name".into(), Tag::String(meta.owner_name.as_str().into())),
        ("dimension".into(), Tag::String(meta.dimension.as_str().into())),
        ("death_pos".into(), Tag::IntArray(meta.death_pos.to_vec())),
        ("placed_pos".into(), Tag::IntArray(meta.placed_pos.to_vec())),
        ("created".into(), Tag::Long(meta.created_ms)),
        ("death_id".into(), Tag::String(meta.death_id.as_str().into())),
    ]);
    data.insert(META.into(), Tag::Compound(m));
}

/// Lee los metadatos; `None` si el bloque no es un ataúd de una muerte (por ejemplo, uno recién
/// colocado a mano, sin dueño).
pub fn read_meta(data: &Compound) -> Option<Meta> {
    let Tag::Compound(m) = data.get(&META.into())? else { return None };
    Some(Meta {
        owner: uuid_from_text(&string(m.get(&"owner".into()))?)?,
        owner_name: string(m.get(&"owner_name".into()))?,
        dimension: string(m.get(&"dimension".into()))?,
        death_pos: pos(m.get(&"death_pos".into()))?,
        placed_pos: pos(m.get(&"placed_pos".into()))?,
        created_ms: long(m.get(&"created".into()))?,
        death_id: string(m.get(&"death_id".into()))?,
    })
}

/// Los objetos guardados, tal cual se escribieron.
pub fn read_items(data: &Compound) -> Vec<Compound> {
    match data.get(&ITEMS.into()) {
        Some(Tag::List(list)) => list
            .iter()
            .filter_map(|t| match t {
                Tag::Compound(c) => Some(c.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub fn write_items(items: &[Compound], data: &mut Compound) {
    data.insert(ITEMS.into(), Tag::List(items.iter().cloned().map(Tag::Compound).collect()));
}

/// Número de objetos guardados sin copiarlos.
pub fn item_count(data: &Compound) -> usize {
    match data.get(&ITEMS.into()) {
        Some(Tag::List(list)) => list.len(),
        _ => 0,
    }
}

/// Orientación horizontal a partir del giro (`yaw`) del jugador: hacia dónde mira.
/// 0° = sur, 90° = oeste, 180° = norte, 270° (o -90°) = este.
pub fn facing_from_yaw(yaw: f32) -> &'static str {
    let a = yaw.rem_euclid(360.0);
    match ((a + 45.0) / 90.0).floor() as i32 % 4 {
        0 => "south",
        1 => "west",
        2 => "north",
        _ => "east",
    }
}

/// Nombre de una dimensión para el mensaje: las vanilla en español, el resto por su ruta.
pub fn dimension_label(id: &str) -> String {
    match id {
        "minecraft:overworld" => "Overworld".into(),
        "minecraft:the_nether" => "Nether".into(),
        "minecraft:the_end" => "End".into(),
        other => other.to_owned(),
    }
}

/// Título de la interfaz: `Ataúd de [Nombre]`.
pub fn title(owner_name: &str) -> String {
    format!("Ataúd de {owner_name}")
}

/// Líneas del mensaje al jugador cuando se genera el ataúd (sin códigos de formato).
pub fn death_message(pos: [i32; 3], dimension: &str) -> [String; 3] {
    [
        "Tus pertenencias están a salvo.".into(),
        format!("Ataúd generado en: X: {} | Y: {} | Z: {}", pos[0], pos[1], pos[2]),
        format!("Dimensión: {}.", dimension_label(dimension)),
    ]
}

/// Identificador único de una muerte: dueño, instante y posición, de modo que dos muertes del
/// mismo jugador nunca coinciden.
pub fn death_id(owner: u128, created_ms: i64, death_pos: [i32; 3]) -> String {
    format!("{}-{created_ms:x}-{:x}_{:x}_{:x}", uuid_text(owner), death_pos[0], death_pos[1], death_pos[2])
}

/// ¿Puede esta persona abrir y romper el ataúd? El dueño siempre; los operadores, también.
/// Un ataúd sin dueño registrado (colocado a mano) lo puede usar cualquiera.
pub fn may_access(meta: Option<&Meta>, player: u128, is_operator: bool) -> bool {
    match meta {
        None => true,
        Some(m) => m.owner == player || is_operator,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> Meta {
        Meta {
            owner: 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef,
            owner_name: "Alex".into(),
            dimension: "minecraft:the_nether".into(),
            death_pos: [120, 64, -250],
            placed_pos: [121, 64, -250],
            created_ms: 1_765_000_000_000,
            death_id: "x".into(),
        }
    }

    #[test]
    fn meta_roundtrips_through_nbt() {
        let mut data = Compound::new();
        write_meta(&meta(), &mut data);
        assert_eq!(read_meta(&data), Some(meta()));
    }

    #[test]
    fn missing_or_broken_meta_reads_as_none() {
        assert_eq!(read_meta(&Compound::new()), None);
        let mut data = Compound::new();
        write_meta(&meta(), &mut data);
        let Some(Tag::Compound(m)) = data.get_mut(&META.into()) else { panic!() };
        m.remove(&"owner".into());
        assert_eq!(read_meta(&data), None);
    }

    #[test]
    fn items_are_kept_exactly_and_in_order() {
        let a = Compound::from_iter([("id".into(), Tag::String("minecraft:stone".into())), ("count".into(), Tag::Int(64))]);
        let b = Compound::from_iter([
            ("id".into(), Tag::String("minecraft:diamond_sword".into())),
            ("count".into(), Tag::Int(1)),
            ("components".into(), Tag::compound([("minecraft:custom_name", Tag::String("Excalibur".into()))])),
        ]);
        let mut data = Compound::new();
        write_items(&[a.clone(), b.clone(), a.clone()], &mut data);
        assert_eq!(read_items(&data), vec![a.clone(), b, a]);
        assert_eq!(item_count(&data), 3);
    }

    #[test]
    fn writing_items_keeps_the_meta() {
        let mut data = Compound::new();
        write_meta(&meta(), &mut data);
        write_items(&[], &mut data);
        assert_eq!(read_meta(&data), Some(meta()));
        assert_eq!(item_count(&data), 0);
        assert!(read_items(&data).is_empty());
    }

    #[test]
    fn more_than_a_chest_fits_without_limit() {
        let one = Compound::from_iter([("id".into(), Tag::String("minecraft:dirt".into()))]);
        let many = vec![one; 5000];
        let mut data = Compound::new();
        write_items(&many, &mut data);
        assert_eq!(read_items(&data).len(), 5000);
    }

    #[test]
    fn uuid_text_roundtrips() {
        for uuid in [0u128, 1, u128::MAX, 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef] {
            assert_eq!(uuid_from_text(&uuid_text(uuid)), Some(uuid));
        }
        assert_eq!(uuid_from_text("zz"), None);
        assert_eq!(uuid_from_text(&"g".repeat(32)), None);
    }

    #[test]
    fn facing_follows_where_the_player_looks() {
        assert_eq!(facing_from_yaw(0.0), "south");
        assert_eq!(facing_from_yaw(90.0), "west");
        assert_eq!(facing_from_yaw(180.0), "north");
        assert_eq!(facing_from_yaw(-90.0), "east");
        assert_eq!(facing_from_yaw(270.0), "east");
        assert_eq!(facing_from_yaw(-180.0), "north");
        assert_eq!(facing_from_yaw(359.0), "south");
        assert_eq!(facing_from_yaw(44.0), "south");
        assert_eq!(facing_from_yaw(46.0), "west");
        assert_eq!(facing_from_yaw(-720.0 + 10.0), "south");
    }

    #[test]
    fn message_names_position_and_dimension() {
        let lines = death_message([120, 64, -250], "minecraft:overworld");
        assert_eq!(lines[0], "Tus pertenencias están a salvo.");
        assert_eq!(lines[1], "Ataúd generado en: X: 120 | Y: 64 | Z: -250");
        assert_eq!(lines[2], "Dimensión: Overworld.");
        assert_eq!(dimension_label("minecraft:the_nether"), "Nether");
        assert_eq!(dimension_label("minecraft:the_end"), "End");
        assert_eq!(dimension_label("mymod:void"), "mymod:void");
    }

    #[test]
    fn title_names_the_owner() {
        assert_eq!(title("Alex"), "Ataúd de Alex");
    }

    #[test]
    fn two_deaths_never_share_an_id() {
        let a = death_id(7, 1000, [1, 2, 3]);
        assert_ne!(a, death_id(7, 1001, [1, 2, 3]));
        assert_ne!(a, death_id(7, 1000, [1, 2, 4]));
        assert_ne!(a, death_id(8, 1000, [1, 2, 3]));
        assert_eq!(a, death_id(7, 1000, [1, 2, 3]));
    }

    #[test]
    fn only_the_owner_and_operators_get_in() {
        let m = meta();
        assert!(may_access(Some(&m), m.owner, false));
        assert!(!may_access(Some(&m), m.owner + 1, false));
        assert!(may_access(Some(&m), m.owner + 1, true));
        assert!(may_access(None, 5, false));
    }
}
