//! Lado servidor: recorre los contenedores de los chunks ya cargados cerca del jugador y los resume.
//! Solo lee: no abre contenedores, no carga chunks y no modifica ningún objeto.
//!
//! La lectura del NBT (`parse_items`), el emparejado de cofres dobles y el resumen son puros y se
//! prueban aquí; `collect` es la parte que habla con el juego.
use crate::model::{clamp_radius, Container, ContainerKind, Line, Snapshot, MAX_CONTAINERS, MAX_LINES};
use mod_api::{Compound, Tag};
use std::collections::HashMap;

// ---------------------------------------------------------------------------------------------
// NBT de un contenedor.

/// Un hueco ocupado: objeto, cantidad y, si es una shulker guardada, lo que lleva dentro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stack {
    pub id: String,
    pub count: u32,
    pub inside: Vec<(String, u32)>,
}

fn number(t: &Tag) -> Option<i64> {
    Some(match t {
        Tag::Byte(v) => i64::from(*v),
        Tag::Short(v) => i64::from(*v),
        Tag::Int(v) => i64::from(*v),
        Tag::Long(v) => *v,
        _ => return None,
    })
}

fn string(t: &Tag) -> Option<String> {
    match t {
        Tag::String(s) => Some(s.to_string_lossy()),
        _ => None,
    }
}

fn field<'a>(c: &'a Compound, names: &[&str]) -> Option<&'a Tag> {
    names.iter().find_map(|n| c.get(&(*n).into()))
}

/// Cantidad de un hueco: `count` (o `Count` en datos viejos); sin ella, uno.
fn count_of(c: &Compound) -> u32 {
    field(c, &["count", "Count"]).and_then(number).map_or(1, |n| n.clamp(0, i64::from(u32::MAX)) as u32)
}

pub fn is_shulker(id: &str) -> bool {
    id.rsplit(':').next().is_some_and(|p| p == "shulker_box" || p.ends_with("_shulker_box"))
}

/// Lo que lleva una shulker en `components` → `minecraft:container`: lista de `{slot, item:{id, count}}`.
fn inside_of(item: &Compound) -> Vec<(String, u32)> {
    let Some(Tag::Compound(components)) = field(item, &["components"]) else { return Vec::new() };
    let Some(Tag::List(slots)) = components.get(&"minecraft:container".into()) else { return Vec::new() };
    let mut out = Vec::new();
    for slot in slots {
        let Tag::Compound(slot) = slot else { continue };
        let Some(Tag::Compound(inner)) = field(slot, &["item"]) else { continue };
        let Some(id) = field(inner, &["id"]).and_then(string) else { continue };
        let n = count_of(inner);
        if n > 0 {
            out.push((id, n));
        }
    }
    out
}

/// Los objetos guardados en los datos de un contenedor (`Items`).
pub fn parse_items(data: &Compound) -> Vec<Stack> {
    let Some(Tag::List(list)) = data.get(&"Items".into()) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in list {
        let Tag::Compound(entry) = entry else { continue };
        let Some(id) = field(entry, &["id"]).and_then(string) else { continue };
        let count = count_of(entry);
        if count == 0 || id == "minecraft:air" {
            continue;
        }
        let inside = if is_shulker(&id) { inside_of(entry) } else { Vec::new() };
        out.push(Stack { id, count, inside });
    }
    out
}

/// Un contenedor con candado (`lock`) no se lee: el jugador no puede abrirlo sin la llave.
pub fn is_locked(data: &Compound) -> bool {
    match data.get(&"lock".into()) {
        Some(Tag::Compound(c)) => !c.is_empty(),
        Some(Tag::String(s)) => !s.to_string_lossy().is_empty(),
        _ => false,
    }
}

/// Tabla de ids de objeto: cada id tiene un único índice.
#[derive(Default)]
pub struct ItemTable {
    pub ids: Vec<String>,
    index: HashMap<String, u32>,
}

impl ItemTable {
    pub fn index_of(&mut self, id: &str) -> u32 {
        if let Some(i) = self.index.get(id) {
            return *i;
        }
        let i = self.ids.len() as u32;
        self.ids.push(id.to_owned());
        self.index.insert(id.to_owned(), i);
        i
    }
}

/// Suma los huecos (de una o dos mitades) por tipo de objeto: sueltos y dentro de shulkers.
/// Los más abundantes primero, con un tope de `MAX_LINES`.
pub fn summarize(stacks: &[Stack], table: &mut ItemTable) -> Vec<Line> {
    let mut sums: Vec<(String, u64, u64)> = Vec::new();
    let mut add = |id: &str, direct: u64, nested: u64| match sums.iter_mut().find(|s| s.0 == id) {
        Some(s) => {
            s.1 += direct;
            s.2 += nested;
        }
        None => sums.push((id.to_owned(), direct, nested)),
    };
    for s in stacks {
        add(&s.id, u64::from(s.count), 0);
        for (id, n) in &s.inside {
            add(id, 0, u64::from(*n));
        }
    }
    sums.sort_by(|a, b| (b.1 + b.2).cmp(&(a.1 + a.2)).then_with(|| a.0.cmp(&b.0)));
    sums.truncate(MAX_LINES);
    let cap = |n: u64| n.min(u64::from(u32::MAX)) as u32;
    sums.into_iter().map(|(id, d, n)| Line { item: table.index_of(&id), direct: cap(d), nested: cap(n) }).collect()
}

// ---------------------------------------------------------------------------------------------
// Cofres dobles.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChestType {
    Single,
    Left,
    Right,
}

impl ChestType {
    pub fn parse(s: &str) -> ChestType {
        match s {
            "left" => ChestType::Left,
            "right" => ChestType::Right,
            _ => ChestType::Single,
        }
    }
}

fn horizontal(facing: &str) -> Option<[i32; 2]> {
    Some(match facing {
        "north" => [0, -1],
        "east" => [1, 0],
        "south" => [0, 1],
        "west" => [-1, 0],
        _ => return None,
    })
}

/// Giro de 90° en el plano horizontal. `clockwise` visto desde arriba: norte → este → sur → oeste.
fn rotate(d: [i32; 2], clockwise: bool) -> [i32; 2] {
    if clockwise { [-d[1], d[0]] } else { [d[1], -d[0]] }
}

/// La posición de la otra mitad de un cofre doble (`ChestBlock.getConnectedDirection`): la mitad
/// izquierda mira a su pareja en el sentido horario de su orientación; la derecha, al contrario.
pub fn chest_partner(pos: [i32; 3], facing: &str, ty: ChestType) -> Option<[i32; 3]> {
    let d = horizontal(facing)?;
    let d = match ty {
        ChestType::Single => return None,
        ChestType::Left => rotate(d, true),
        ChestType::Right => rotate(d, false),
    };
    Some([pos[0] + d[0], pos[1], pos[2] + d[1]])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChestEntry {
    pub pos: [i32; 3],
    pub kind: ContainerKind,
    pub ty: ChestType,
    pub facing: String,
}

/// Agrupa los cofres: cada grupo es un cofre solo o las dos mitades de uno doble (la izquierda primero).
/// Una mitad cuya pareja no está entre `entries` (descargada, otro tipo) queda como cofre solo.
pub fn pair_chests(entries: &[ChestEntry]) -> Vec<(usize, Option<usize>)> {
    let at: HashMap<[i32; 3], usize> = entries.iter().enumerate().map(|(i, e)| (e.pos, i)).collect();
    let mut used = vec![false; entries.len()];
    let mut out = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let partner = chest_partner(e.pos, &e.facing, e.ty)
            .and_then(|p| at.get(&p).copied())
            .filter(|&j| !used[j] && entries[j].kind == e.kind && entries[j].ty != e.ty && entries[j].ty != ChestType::Single);
        match partner {
            Some(j) => {
                used[j] = true;
                let (l, r) = if e.ty == ChestType::Left { (i, j) } else { (j, i) };
                out.push((l, Some(r)));
            }
            None => out.push((i, None)),
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Recorrido del mundo.

/// Trozos de la caja `[min, max)` de como mucho 8×8 chunks cada uno (`block_entities` rechaza más de 64).
pub fn split_boxes(min: [i32; 3], max: [i32; 3]) -> Vec<([i32; 3], [i32; 3])> {
    fn strips(lo: i32, hi: i32) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        let mut chunk = lo.div_euclid(16);
        while chunk * 16 < hi {
            let end_chunk = chunk + 8;
            out.push((lo.max(chunk * 16), hi.min(end_chunk * 16)));
            chunk = end_chunk;
        }
        out
    }
    let mut out = Vec::new();
    for (x0, x1) in strips(min[0], max[0]) {
        for (z0, z1) in strips(min[2], max[2]) {
            out.push(([x0, min[1], z0], [x1, max[1], z1]));
        }
    }
    out
}

/// Todos los contenedores ya cargados dentro del radio de `me`, del más cercano al más lejano.
/// `None` si el jugador no está en un mundo en el que se pueda leer.
pub fn collect(host: &mut dyn mod_api::ServerHost, player: mod_api::PlayerRef, radius: i32) -> Option<Snapshot> {
    let radius = clamp_radius(radius);
    let level = player.level(&*host)?;
    let me = mod_api::EntityRef::from(player).position(&*host)?;
    let dimension = player.dimension(&*host)?.to_string();

    let r = radius + 2;
    let at = me.map(|v| v.floor() as i32);
    let min = [at[0] - r, (at[1] - r).max(-2048), at[2] - r];
    let max = [at[0] + r + 1, (at[1] + r + 1).min(2048), at[2] + r + 1];

    // 1. Qué contenedores hay (solo en chunks cargados, el juego no carga ninguno para esto).
    let mut singles: Vec<([i32; 3], ContainerKind)> = Vec::new();
    for (lo, hi) in split_boxes(min, max) {
        let Some(found) = level.block_entities(&*host, lo, hi) else { continue };
        for be in found {
            if let Some(kind) = ContainerKind::from_block_entity(&be.id) {
                singles.push((be.pos, kind));
            }
        }
    }
    singles.sort();
    singles.dedup();

    // 2. Cofres: tipo y orientación, para unir las dos mitades de los dobles.
    let mut chests: Vec<ChestEntry> = Vec::new();
    let mut groups: Vec<(([i32; 3], ContainerKind), Option<([i32; 3], ContainerKind)>)> = Vec::new();
    for &(pos, kind) in &singles {
        if matches!(kind, ContainerKind::Chest | ContainerKind::TrappedChest) {
            let ty = level.block_property(&*host, pos, "type").map_or(ChestType::Single, |t| ChestType::parse(&t));
            let facing = level.block_property(&*host, pos, "facing").unwrap_or_default();
            chests.push(ChestEntry { pos, kind, ty, facing });
        } else {
            groups.push(((pos, kind), None));
        }
    }
    for (a, b) in pair_chests(&chests) {
        let (ea, eb) = (&chests[a], b.map(|b| &chests[b]));
        groups.push(((ea.pos, ea.kind), eb.map(|e| (e.pos, e.kind))));
    }

    // 3. Contenido de cada grupo y filtro por distancia al jugador.
    // Se mira la distancia antes de leer el contenido: solo se leen los que están dentro del radio.
    let mut found: Vec<(f64, Container, Vec<Stack>)> = Vec::new();
    for ((pos, kind), second) in groups {
        let container = Container {
            kind: if second.is_some() { kind.doubled() } else { kind },
            pos,
            pos2: second.map(|s| s.0),
            lines: Vec::new(),
        };
        let d = container.distance_to(me);
        if d > f64::from(radius) {
            continue;
        }
        let mut stacks = Vec::new();
        let mut locked = false;
        for p in std::iter::once(pos).chain(second.map(|s| s.0)) {
            let data = host.block_entity(level, p).and_then(|be| be.data(&*host)).unwrap_or_default();
            locked |= is_locked(&data);
            stacks.extend(parse_items(&data));
        }
        if !locked {
            found.push((d, container, stacks));
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.pos.cmp(&b.1.pos)));
    let truncated = found.len() > MAX_CONTAINERS;
    found.truncate(MAX_CONTAINERS);

    // La tabla de objetos solo lleva lo que se envía.
    let mut table = ItemTable::default();
    let containers = found
        .into_iter()
        .map(|(_, mut c, stacks)| {
            c.lines = summarize(&stacks, &mut table);
            c
        })
        .collect();
    Some(Snapshot { dimension, radius, truncated, items: table.ids, containers })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(slot: i8, id: &str, count: i32) -> Tag {
        Tag::Compound(Compound::from_iter([
            ("Slot".into(), Tag::Byte(slot)),
            ("id".into(), Tag::String(id.into())),
            ("count".into(), Tag::Int(count)),
        ]))
    }

    fn data(items: Vec<Tag>) -> Compound {
        Compound::from_iter([("Items".into(), Tag::List(items))])
    }

    fn shulker_with(inner: &[(&str, i32)]) -> Tag {
        let slots = inner
            .iter()
            .enumerate()
            .map(|(i, (id, n))| {
                Tag::Compound(Compound::from_iter([
                    ("slot".into(), Tag::Int(i as i32)),
                    (
                        "item".into(),
                        Tag::Compound(Compound::from_iter([
                            ("id".into(), Tag::String((*id).into())),
                            ("count".into(), Tag::Int(*n)),
                        ])),
                    ),
                ]))
            })
            .collect();
        let components = Compound::from_iter([("minecraft:container".into(), Tag::List(slots))]);
        Tag::Compound(Compound::from_iter([
            ("Slot".into(), Tag::Byte(0)),
            ("id".into(), Tag::String("minecraft:purple_shulker_box".into())),
            ("count".into(), Tag::Int(1)),
            ("components".into(), Tag::Compound(components)),
        ]))
    }

    #[test]
    fn items_are_read_with_their_counts() {
        let d = data(vec![stack(0, "minecraft:diamond", 12), stack(3, "minecraft:stick", 64)]);
        let s = parse_items(&d);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].id.as_str(), s[0].count), ("minecraft:diamond", 12));
        assert_eq!((s[1].id.as_str(), s[1].count), ("minecraft:stick", 64));
    }

    #[test]
    fn missing_count_is_one_and_zero_or_air_are_skipped() {
        let no_count = Tag::Compound(Compound::from_iter([("id".into(), Tag::String("minecraft:apple".into()))]));
        let d = data(vec![no_count, stack(1, "minecraft:air", 1), stack(2, "minecraft:dirt", 0)]);
        let s = parse_items(&d);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].id.as_str(), s[0].count), ("minecraft:apple", 1));
    }

    #[test]
    fn legacy_byte_count_is_understood() {
        let legacy = Tag::Compound(Compound::from_iter([
            ("id".into(), Tag::String("minecraft:coal".into())),
            ("Count".into(), Tag::Byte(7)),
        ]));
        assert_eq!(parse_items(&data(vec![legacy]))[0].count, 7);
    }

    #[test]
    fn garbage_entries_are_ignored() {
        let d = data(vec![Tag::Int(3), Tag::Compound(Compound::new()), stack(0, "minecraft:gold_ingot", 2)]);
        assert_eq!(parse_items(&d).len(), 1);
        assert!(parse_items(&Compound::new()).is_empty());
    }

    #[test]
    fn shulker_contents_are_one_level_deep() {
        let d = data(vec![shulker_with(&[("minecraft:diamond", 32), ("minecraft:dirt", 1)])]);
        let s = parse_items(&d);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].inside, vec![("minecraft:diamond".to_owned(), 32), ("minecraft:dirt".to_owned(), 1)]);
        // Un objeto que no es shulker nunca se abre aunque lleve el componente.
        assert!(is_shulker("minecraft:shulker_box") && is_shulker("minecraft:red_shulker_box"));
        assert!(!is_shulker("minecraft:chest") && !is_shulker("minecraft:shulker_shell"));
    }

    #[test]
    fn summary_adds_halves_and_nested_and_sorts_by_total() {
        let mut table = ItemTable::default();
        let stacks = vec![
            Stack { id: "minecraft:diamond".into(), count: 12, inside: vec![] },
            Stack { id: "minecraft:diamond".into(), count: 3, inside: vec![] },
            Stack { id: "minecraft:purple_shulker_box".into(), count: 1, inside: vec![("minecraft:diamond".into(), 32), ("minecraft:stick".into(), 100)] },
        ];
        let lines = summarize(&stacks, &mut table);
        let by_id = |id: &str| lines.iter().find(|l| table.ids[l.item as usize] == id).copied().expect(id);
        assert_eq!((by_id("minecraft:diamond").direct, by_id("minecraft:diamond").nested), (15, 32));
        assert_eq!((by_id("minecraft:stick").direct, by_id("minecraft:stick").nested), (0, 100));
        assert_eq!(table.ids[lines[0].item as usize], "minecraft:stick", "el más abundante primero");
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn summary_is_capped() {
        let mut table = ItemTable::default();
        let stacks: Vec<Stack> =
            (0..200).map(|i| Stack { id: format!("test:item_{i}"), count: 1 + i as u32, inside: vec![] }).collect();
        assert_eq!(summarize(&stacks, &mut table).len(), MAX_LINES);
    }

    #[test]
    fn locked_containers_are_detected() {
        let mut d = Compound::new();
        assert!(!is_locked(&d));
        d.insert("lock".into(), Tag::Compound(Compound::new()));
        assert!(!is_locked(&d), "un candado vacío no cierra nada");
        d.insert("lock".into(), Tag::Compound(Compound::from_iter([("items".into(), Tag::String("minecraft:stick".into()))])));
        assert!(is_locked(&d));
    }

    #[test]
    fn item_table_reuses_indices() {
        let mut t = ItemTable::default();
        assert_eq!(t.index_of("a:b"), 0);
        assert_eq!(t.index_of("c:d"), 1);
        assert_eq!(t.index_of("a:b"), 0);
        assert_eq!(t.ids, vec!["a:b", "c:d"]);
    }

    #[test]
    fn partner_follows_vanilla_connected_direction() {
        // Mirando al norte, la mitad izquierda tiene a su pareja al este (+x) y la derecha al oeste.
        assert_eq!(chest_partner([5, 64, 5], "north", ChestType::Left), Some([6, 64, 5]));
        assert_eq!(chest_partner([6, 64, 5], "north", ChestType::Right), Some([5, 64, 5]));
        assert_eq!(chest_partner([0, 0, 0], "east", ChestType::Left), Some([0, 0, 1]));
        assert_eq!(chest_partner([0, 0, 1], "east", ChestType::Right), Some([0, 0, 0]));
        assert_eq!(chest_partner([0, 0, 0], "south", ChestType::Left), Some([-1, 0, 0]));
        assert_eq!(chest_partner([0, 0, 0], "west", ChestType::Left), Some([0, 0, -1]));
        assert_eq!(chest_partner([0, 0, 0], "north", ChestType::Single), None);
        assert_eq!(chest_partner([0, 0, 0], "up", ChestType::Left), None);
    }

    fn entry(pos: [i32; 3], kind: ContainerKind, ty: ChestType, facing: &str) -> ChestEntry {
        ChestEntry { pos, kind, ty, facing: facing.into() }
    }

    #[test]
    fn a_double_chest_is_one_group_not_two() {
        let e = vec![
            entry([6, 64, 5], ContainerKind::Chest, ChestType::Right, "north"),
            entry([5, 64, 5], ContainerKind::Chest, ChestType::Left, "north"),
            entry([20, 64, 5], ContainerKind::Chest, ChestType::Single, "north"),
        ];
        let g = pair_chests(&e);
        assert_eq!(g, vec![(1, Some(0)), (2, None)], "la izquierda va primero y cada cofre sale una sola vez");
        let mut seen: Vec<usize> = g.iter().flat_map(|(a, b)| std::iter::once(*a).chain(*b)).collect();
        seen.sort();
        assert_eq!(seen, vec![0, 1, 2]);
    }

    #[test]
    fn a_half_without_its_partner_stays_single() {
        let e = vec![entry([5, 64, 5], ContainerKind::Chest, ChestType::Left, "north")];
        assert_eq!(pair_chests(&e), vec![(0, None)]);
    }

    #[test]
    fn trapped_and_normal_chests_do_not_merge() {
        let e = vec![
            entry([5, 64, 5], ContainerKind::Chest, ChestType::Left, "north"),
            entry([6, 64, 5], ContainerKind::TrappedChest, ChestType::Right, "north"),
        ];
        assert_eq!(pair_chests(&e), vec![(0, None), (1, None)]);
    }

    #[test]
    fn two_adjacent_double_chests_pair_correctly() {
        // Dos dobles en fila: (0,1) y (2,3) sobre el eje x, todos mirando al norte.
        let e = vec![
            entry([0, 0, 0], ContainerKind::Chest, ChestType::Left, "north"),
            entry([1, 0, 0], ContainerKind::Chest, ChestType::Right, "north"),
            entry([2, 0, 0], ContainerKind::Chest, ChestType::Left, "north"),
            entry([3, 0, 0], ContainerKind::Chest, ChestType::Right, "north"),
        ];
        assert_eq!(pair_chests(&e), vec![(0, Some(1)), (2, Some(3))]);
    }

    #[test]
    fn boxes_are_split_under_the_chunk_limit() {
        for (min, max) in [([-70, 0, -70], [70, 100, 70]), ([0, 0, 0], [16, 10, 16]), ([-1, 0, -1], [200, 5, 3])] {
            let parts = split_boxes(min, max);
            assert!(!parts.is_empty());
            let mut area = 0i64;
            for (lo, hi) in &parts {
                let cx = (hi[0] - 1).div_euclid(16) - lo[0].div_euclid(16) + 1;
                let cz = (hi[2] - 1).div_euclid(16) - lo[2].div_euclid(16) + 1;
                assert!(cx * cz <= 64, "{lo:?} {hi:?} ocupa {} chunks", cx * cz);
                assert!(lo[0] < hi[0] && lo[2] < hi[2]);
                area += i64::from(hi[0] - lo[0]) * i64::from(hi[2] - lo[2]);
            }
            let whole = i64::from(max[0] - min[0]) * i64::from(max[2] - min[2]);
            assert_eq!(area, whole, "los trozos cubren la caja entera sin solaparse");
        }
    }
}
