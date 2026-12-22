//! Buscador: normaliza texto, entiende nombre completo o parcial, variantes (plural, sin tildes, id
//! en inglés), categorías propias y tags del juego, y agrupa los resultados por objeto o por
//! contenedor. Todo es puro: el cliente le pasa los datos ya resueltos del juego.
use crate::model::{Container, Snapshot};

/// Minúsculas, sin tildes y con espacios en lugar de guiones bajos.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            '_' => ' ',
            other => other,
        };
        if c.is_whitespace() || c == ' ' {
            if !last_space {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(c);
            last_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Categorías propias, con las palabras con que se buscan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Tools,
    Weapons,
    Armor,
    Food,
    Ores,
    Blocks,
    Redstone,
    Potions,
}

impl Category {
    pub const ALL: [Category; 8] = [
        Category::Tools,
        Category::Weapons,
        Category::Armor,
        Category::Food,
        Category::Ores,
        Category::Blocks,
        Category::Redstone,
        Category::Potions,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Tools => "Herramientas",
            Category::Weapons => "Armas",
            Category::Armor => "Armadura",
            Category::Food => "Comida",
            Category::Ores => "Minerales",
            Category::Blocks => "Bloques",
            Category::Redstone => "Redstone",
            Category::Potions => "Pociones",
        }
    }

    /// Palabras (ya normalizadas) que nombran la categoría, en singular y plural.
    pub fn words(self) -> &'static [&'static str] {
        match self {
            Category::Tools => &["herramienta", "herramientas", "tool", "tools"],
            Category::Weapons => &["arma", "armas", "weapon", "weapons"],
            Category::Armor => &["armadura", "armaduras", "armor", "armour"],
            Category::Food => &["comida", "comidas", "alimento", "alimentos", "food"],
            Category::Ores => &["mineral", "minerales", "ore", "ores"],
            Category::Blocks => &["bloque", "bloques", "block", "blocks"],
            Category::Redstone => &["redstone"],
            Category::Potions => &["pocion", "pociones", "potion", "potions"],
        }
    }
}

const FOODS: &[&str] = &[
    "apple", "golden apple", "enchanted golden apple", "bread", "cookie", "cake", "pumpkin pie", "melon slice",
    "sweet berries", "glow berries", "carrot", "golden carrot", "potato", "baked potato", "poisonous potato",
    "beetroot", "beef", "porkchop", "chicken", "mutton", "rabbit", "cod", "salmon", "tropical fish", "pufferfish",
    "cooked beef", "cooked porkchop", "cooked chicken", "cooked mutton", "cooked rabbit", "cooked cod",
    "cooked salmon", "rotten flesh", "spider eye", "dried kelp", "honey bottle", "chorus fruit",
    "mushroom stew", "rabbit stew", "beetroot soup", "suspicious stew", "milk bucket",
];

/// Categorías de un objeto por su id (sin espacio de nombres), sus tags y si es un bloque colocable.
pub fn categories_of(path: &str, tags: &[String], is_block: bool) -> Vec<Category> {
    let p = normalize(path);
    let has_tag = |t: &str| tags.iter().any(|x| x.rsplit('/').next() == Some(t) || x == t);
    let ends = |s: &[&str]| s.iter().any(|x| p.ends_with(x));
    let mut out = Vec::new();
    let mut add = |c: Category, cond: bool| {
        if cond && !out.contains(&c) {
            out.push(c);
        }
    };
    add(
        Category::Tools,
        ends(&[" pickaxe", " axe", " shovel", " hoe"])
            || matches!(p.as_str(), "shears" | "fishing rod" | "flint and steel" | "brush" | "spyglass" | "compass" | "clock")
            || has_tag("pickaxes")
            || has_tag("axes")
            || has_tag("shovels")
            || has_tag("hoes"),
    );
    add(
        Category::Weapons,
        ends(&[" sword", " spear"])
            || matches!(p.as_str(), "bow" | "crossbow" | "trident" | "mace" | "arrow" | "spectral arrow" | "wind charge")
            || has_tag("swords")
            || has_tag("arrows"),
    );
    add(
        Category::Armor,
        ends(&[" helmet", " chestplate", " leggings", " boots", " horse armor", " wolf armor"])
            || matches!(p.as_str(), "elytra" | "shield" | "turtle shell")
            || has_tag("head armor")
            || has_tag("head_armor")
            || has_tag("chest_armor")
            || has_tag("leg_armor")
            || has_tag("foot_armor"),
    );
    add(Category::Food, FOODS.contains(&p.as_str()));
    add(
        Category::Ores,
        ends(&[" ingot", " nugget", " ore"])
            || p.starts_with("raw ")
            || matches!(p.as_str(), "diamond" | "emerald" | "lapis lazuli" | "coal" | "charcoal" | "quartz" | "amethyst shard" | "netherite scrap")
            || has_tag("ores")
            || has_tag("ingots")
            || has_tag("gems"),
    );
    add(
        Category::Redstone,
        p.contains("redstone")
            || ends(&[" button", " pressure plate"])
            || matches!(
                p.as_str(),
                "repeater" | "comparator" | "piston" | "sticky piston" | "observer" | "hopper" | "dropper" | "dispenser"
                    | "lever" | "tripwire hook" | "daylight detector" | "target" | "note block" | "tnt" | "lectern"
                    | "lightning rod" | "crafter"
            ),
    );
    add(
        Category::Potions,
        matches!(p.as_str(), "potion" | "splash potion" | "lingering potion" | "glass bottle" | "tipped arrow"),
    );
    // Un bloque que no encaja en nada más cuenta como bloque; los demás también pueden serlo.
    add(Category::Blocks, is_block);
    out
}

/// Palabras en español con que se llama a un tag del juego (`logs` → troncos, madera...).
pub fn tag_words(tag: &str) -> &'static [&'static str] {
    // Los tags vienen como `minecraft:logs` o `c:ingots/iron`; se compara con cada segmento.
    let seg = tag.rsplit([':', '/']).next().unwrap_or(tag);
    match seg {
        "logs" | "logs_that_burn" | "overworld_natural_logs" => &["tronco", "troncos", "madera"],
        "planks" => &["tablon", "tablones", "madera"],
        "wooden_slabs" | "wooden_stairs" | "wooden_doors" | "wooden_fences" | "wooden_buttons" | "wooden_trapdoors" => &["madera"],
        "wool" | "wool_carpets" => &["lana"],
        "leaves" => &["hojas", "hoja"],
        "saplings" => &["brote", "brotes", "arbol"],
        "flowers" | "small_flowers" | "tall_flowers" => &["flor", "flores"],
        "sand" => &["arena"],
        "dirt" => &["tierra"],
        "coals" => &["carbon"],
        "fishes" => &["pescado", "pez"],
        "boats" | "chest_boats" => &["bote", "barco"],
        "beds" => &["cama", "camas"],
        "doors" => &["puerta", "puertas"],
        "trapdoors" => &["trampilla", "trampillas"],
        "slabs" => &["losa", "losas"],
        "stairs" => &["escalera", "escaleras"],
        "fences" | "fence_gates" => &["valla", "vallas"],
        "signs" | "hanging_signs" => &["cartel", "carteles"],
        "candles" => &["vela", "velas"],
        "banners" => &["estandarte", "estandartes"],
        "swords" => &["espada", "espadas"],
        "pickaxes" => &["pico", "picos"],
        "axes" => &["hacha", "hachas"],
        "shovels" => &["pala", "palas"],
        "hoes" => &["azada", "azadas"],
        "head_armor" => &["casco", "cascos"],
        "chest_armor" => &["peto", "petos"],
        "leg_armor" => &["pantalones", "grebas"],
        "foot_armor" => &["botas"],
        "arrows" => &["flecha", "flechas"],
        "music_discs" => &["disco", "discos", "musica"],
        "skulls" => &["cabeza", "cabezas", "craneo"],
        "terracotta" => &["terracota"],
        "shulker_boxes" => &["shulker"],
        "ores" => &["mena", "menas", "mineral", "minerales"],
        "ingots" => &["lingote", "lingotes"],
        "gems" => &["gema", "gemas"],
        "nuggets" => &["pepita", "pepitas"],
        "dyes" => &["tinte", "tintes"],
        "eggs" => &["huevo", "huevos"],
        "bookshelf_books" | "books" => &["libro", "libros"],
        _ => &[],
    }
}

/// Todo lo que el buscador sabe de un objeto, ya resuelto por el cliente.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemInfo {
    pub id: String,
    /// Nombre tal como lo ve el jugador.
    pub name: String,
    norm_name: String,
    norm_id: String,
    /// Tags del juego, sin espacio de nombres y normalizados.
    tags: Vec<String>,
    /// Palabras de categorías y de alias de tags.
    words: Vec<&'static str>,
}

impl ItemInfo {
    /// `tags` son los ids de los tags del objeto (`minecraft:logs`).
    pub fn new(id: &str, display_name: &str, tags: &[String], is_block: bool) -> ItemInfo {
        let path = id.rsplit(':').next().unwrap_or(id);
        let tag_paths: Vec<String> = tags.iter().map(|t| t.rsplit(':').next().unwrap_or(t).to_owned()).collect();
        let mut words: Vec<&'static str> = Vec::new();
        for c in categories_of(path, &tag_paths, is_block) {
            words.extend_from_slice(c.words());
        }
        for t in tags {
            words.extend_from_slice(tag_words(t));
        }
        words.sort_unstable();
        words.dedup();
        ItemInfo {
            id: id.to_owned(),
            name: display_name.to_owned(),
            norm_name: normalize(display_name),
            norm_id: normalize(path),
            tags: tag_paths.iter().map(|t| normalize(t)).collect(),
            words,
        }
    }

    /// Nombre de reserva a partir del id (`diamond_sword` → `Diamond sword`).
    pub fn fallback_name(id: &str) -> String {
        let path = id.rsplit(':').next().unwrap_or(id).replace('_', " ");
        let mut chars = path.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    }
}

/// Una búsqueda: todas las palabras deben encontrarse (cada una con sus variantes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    tokens: Vec<Token>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Token {
    /// `#logs`: solo tags del juego.
    tag_only: bool,
    variants: Vec<String>,
}

fn variants_of(word: &str) -> Vec<String> {
    let mut v = vec![word.to_owned()];
    // Plural → singular: «diamantes», «espadas», «pociones», «cofres».
    if let Some(s) = word.strip_suffix("es").filter(|s| s.chars().count() >= 3) {
        v.push(s.to_owned());
    }
    if let Some(s) = word.strip_suffix('s').filter(|s| s.chars().count() >= 3) {
        v.push(s.to_owned());
    }
    v
}

impl Query {
    pub fn parse(text: &str) -> Query {
        let tokens = normalize(text)
            .split(' ')
            .filter(|w| !w.is_empty() && *w != "#")
            .map(|w| match w.strip_prefix('#') {
                Some(rest) => Token { tag_only: true, variants: variants_of(rest) },
                None => Token { tag_only: false, variants: variants_of(w) },
            })
            .collect();
        Query { tokens }
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    pub fn matches(&self, info: &ItemInfo) -> bool {
        self.tokens.iter().all(|t| token_matches(t, info))
    }
}

fn token_matches(t: &Token, info: &ItemInfo) -> bool {
    t.variants.iter().any(|v| {
        if t.tag_only {
            return info.tags.iter().any(|tag| tag.contains(v.as_str()));
        }
        info.norm_name.contains(v.as_str())
            || info.norm_id.contains(v.as_str())
            // Categorías y alias de tags: la palabra buscada es el principio de una de ellas.
            || (v.chars().count() >= 3 && info.words.iter().any(|w| w.starts_with(v.as_str())))
            || (v.chars().count() >= 4 && info.tags.iter().any(|tag| tag.contains(v.as_str())))
    })
}

/// Un objeto encontrado en un contenedor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    /// Índice en `Snapshot::containers`.
    pub container: usize,
    /// Índice en `Snapshot::items`.
    pub item: u32,
    pub direct: u32,
    pub nested: u32,
}

impl Hit {
    pub fn total(&self) -> u64 {
        u64::from(self.direct) + u64::from(self.nested)
    }
}

/// Todo lo que cumple la búsqueda. `infos` va en el mismo orden que `snapshot.items`.
pub fn search(snapshot: &Snapshot, infos: &[ItemInfo], query: &Query) -> Vec<Hit> {
    let ok: Vec<bool> = infos.iter().map(|i| query.is_empty() || query.matches(i)).collect();
    let mut hits = Vec::new();
    for (ci, c) in snapshot.containers.iter().enumerate() {
        for l in &c.lines {
            if ok.get(l.item as usize).copied().unwrap_or(false) {
                hits.push(Hit { container: ci, item: l.item, direct: l.direct, nested: l.nested });
            }
        }
    }
    hits
}

/// Una fila de la lista: un encabezado de grupo o un resultado.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// Grupo por objeto: total y en cuántos contenedores está.
    ItemHeader { item: u32, total: u64, containers: usize },
    /// Grupo por contenedor: cuántas unidades coinciden.
    ContainerHeader { container: usize, total: u64 },
    Entry(Hit),
}

impl Row {
    pub fn height(&self) -> f32 {
        match self {
            Row::Entry(_) => ENTRY_H,
            _ => HEADER_H,
        }
    }
}

pub const HEADER_H: f32 = 14.0;
pub const ENTRY_H: f32 = 22.0;

fn dist(c: &Container, from: [f64; 3]) -> f64 {
    c.distance_to(from)
}

fn by_distance(snapshot: &Snapshot, from: [f64; 3], a: &Hit, b: &Hit) -> std::cmp::Ordering {
    dist(&snapshot.containers[a.container], from).total_cmp(&dist(&snapshot.containers[b.container], from))
}

/// Resultados agrupados por tipo de objeto (por nombre); dentro de cada uno, del más cercano al más lejano.
pub fn rows_by_item(snapshot: &Snapshot, infos: &[ItemInfo], hits: &[Hit], from: [f64; 3]) -> Vec<Row> {
    let mut groups: std::collections::BTreeMap<(String, u32), Vec<Hit>> = std::collections::BTreeMap::new();
    for h in hits {
        let name = infos.get(h.item as usize).map(|i| i.norm_name.clone()).unwrap_or_default();
        groups.entry((name, h.item)).or_default().push(*h);
    }
    let mut rows = Vec::new();
    for ((_, item), mut list) in groups {
        list.sort_by(|a, b| by_distance(snapshot, from, a, b));
        rows.push(Row::ItemHeader { item, total: list.iter().map(Hit::total).sum(), containers: list.len() });
        rows.extend(list.into_iter().map(Row::Entry));
    }
    rows
}

/// Resultados agrupados por contenedor, del más cercano al más lejano; dentro, los objetos por nombre.
pub fn rows_by_container(snapshot: &Snapshot, infos: &[ItemInfo], hits: &[Hit], from: [f64; 3]) -> Vec<Row> {
    let mut groups: std::collections::BTreeMap<usize, Vec<Hit>> = std::collections::BTreeMap::new();
    for h in hits {
        groups.entry(h.container).or_default().push(*h);
    }
    let mut order: Vec<(usize, Vec<Hit>)> = groups.into_iter().collect();
    order.sort_by(|a, b| {
        dist(&snapshot.containers[a.0], from)
            .total_cmp(&dist(&snapshot.containers[b.0], from))
            .then(snapshot.containers[a.0].pos.cmp(&snapshot.containers[b.0].pos))
    });
    let mut rows = Vec::new();
    for (container, mut list) in order {
        list.sort_by_key(|h| infos.get(h.item as usize).map(|i| i.norm_name.clone()).unwrap_or_default());
        rows.push(Row::ContainerHeader { container, total: list.iter().map(Hit::total).sum() });
        rows.extend(list.into_iter().map(Row::Entry));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Container, ContainerKind, Line};

    fn info(id: &str, name: &str, tags: &[&str], is_block: bool) -> ItemInfo {
        let tags: Vec<String> = tags.iter().map(|t| (*t).to_owned()).collect();
        ItemInfo::new(id, name, &tags, is_block)
    }

    fn catalog() -> Vec<ItemInfo> {
        vec![
            info("minecraft:diamond", "Diamante", &["c:gems/diamond", "minecraft:trim_materials"], false),
            info("minecraft:diamond_sword", "Espada de diamante", &["minecraft:swords"], false),
            info("minecraft:oak_log", "Tronco de roble", &["minecraft:logs", "minecraft:logs_that_burn"], true),
            info("minecraft:oak_planks", "Tablones de roble", &["minecraft:planks"], true),
            info("minecraft:bread", "Pan", &[], false),
            info("minecraft:iron_ingot", "Lingote de hierro", &["c:ingots/iron"], false),
        ]
    }

    fn matching(q: &str) -> Vec<&'static str> {
        let cat = catalog();
        let query = Query::parse(q);
        let ids = [
            "diamond", "diamond_sword", "oak_log", "oak_planks", "bread", "iron_ingot",
        ];
        cat.iter().zip(ids).filter(|(i, _)| query.matches(i)).map(|(_, id)| id).collect()
    }

    #[test]
    fn normalize_strips_accents_case_and_underscores() {
        assert_eq!(normalize("  Poción_de   CURACIÓN "), "pocion de curacion");
        assert_eq!(normalize("Ñandú"), "nandu");
        assert_eq!(normalize(""), "");
    }

    #[test]
    fn full_and_partial_names_match() {
        assert_eq!(matching("diamante"), vec!["diamond", "diamond_sword"]);
        assert_eq!(matching("espada de diamante"), vec!["diamond_sword"]);
        assert_eq!(matching("diaman"), vec!["diamond", "diamond_sword"]);
        assert_eq!(matching("PAN"), vec!["bread"]);
    }

    #[test]
    fn variants_cover_plural_accents_and_english_id() {
        assert_eq!(matching("diamantes"), vec!["diamond", "diamond_sword"]);
        assert_eq!(matching("lingotes"), vec!["iron_ingot"]);
        assert_eq!(matching("diamond"), vec!["diamond", "diamond_sword"]);
        assert_eq!(matching("tablón"), vec!["oak_planks"]);
        assert_eq!(matching("hierro lingote"), vec!["iron_ingot"], "el orden de las palabras no importa");
    }

    #[test]
    fn categories_match_by_word() {
        assert_eq!(matching("armas"), vec!["diamond_sword"]);
        assert_eq!(matching("comida"), vec!["bread"]);
        assert_eq!(matching("minerales"), vec!["diamond", "iron_ingot"]);
        assert_eq!(matching("bloques"), vec!["oak_log", "oak_planks"]);
    }

    #[test]
    fn game_tags_match_with_spanish_aliases() {
        assert_eq!(matching("madera"), vec!["oak_log", "oak_planks"]);
        assert_eq!(matching("troncos"), vec!["oak_log"]);
        assert_eq!(matching("#logs"), vec!["oak_log"]);
        assert_eq!(matching("#planks"), vec!["oak_planks"]);
        assert_eq!(matching("#nope"), Vec::<&str>::new());
    }

    #[test]
    fn short_words_do_not_match_categories_by_accident() {
        let sword = &catalog()[1];
        assert!(!sword.name.contains("ar"));
        // «ar» abre «armas» pero una categoría pide tres letras como mínimo; con tres ya vale.
        assert!(!Query::parse("ar").matches(sword));
        assert!(Query::parse("arm").matches(sword));
        assert_eq!(matching("zz"), Vec::<&str>::new());
    }

    #[test]
    fn empty_query_matches_everything() {
        assert!(Query::parse("   ").is_empty());
        assert_eq!(matching("").len(), 6);
    }

    #[test]
    fn categories_of_known_items() {
        assert!(categories_of("netherite_pickaxe", &[], false).contains(&Category::Tools));
        assert!(categories_of("bow", &[], false).contains(&Category::Weapons));
        assert!(categories_of("iron_chestplate", &[], false).contains(&Category::Armor));
        assert!(categories_of("cooked_beef", &[], false).contains(&Category::Food));
        assert!(categories_of("copper_ingot", &[], false).contains(&Category::Ores));
        assert!(categories_of("redstone", &[], false).contains(&Category::Redstone));
        assert!(categories_of("oak_button", &[], true).contains(&Category::Redstone));
        assert!(categories_of("splash_potion", &[], false).contains(&Category::Potions));
        assert!(categories_of("stick", &[], false).is_empty());
    }

    fn world() -> (Snapshot, Vec<ItemInfo>) {
        let infos = catalog();
        let snapshot = Snapshot {
            dimension: "minecraft:overworld".into(),
            radius: 32,
            truncated: false,
            items: vec!["minecraft:diamond".into(), "minecraft:bread".into(), "minecraft:diamond_sword".into()],
            containers: vec![
                Container {
                    kind: ContainerKind::Chest,
                    pos: [10, 64, 0],
                    pos2: None,
                    lines: vec![Line { item: 0, direct: 12, nested: 0 }, Line { item: 1, direct: 5, nested: 0 }],
                },
                Container {
                    kind: ContainerKind::Barrel,
                    pos: [2, 64, 0],
                    pos2: None,
                    lines: vec![Line { item: 0, direct: 5, nested: 0 }],
                },
                Container {
                    kind: ContainerKind::ShulkerBox,
                    pos: [30, 64, 0],
                    pos2: None,
                    lines: vec![Line { item: 0, direct: 20, nested: 12 }, Line { item: 2, direct: 1, nested: 0 }],
                },
            ],
        };
        // `infos` del catálogo va en otro orden: se reordena para que coincida con `snapshot.items`.
        let by_id = |id: &str| infos.iter().find(|i| i.id == id).cloned().expect(id);
        let infos = snapshot.items.iter().map(|id| by_id(id)).collect();
        (snapshot, infos)
    }

    #[test]
    fn search_finds_every_container_with_the_item() {
        let (s, infos) = world();
        let hits = search(&s, &infos, &Query::parse("diamante"));
        let found: Vec<(usize, u32, u64)> = hits.iter().map(|h| (h.container, h.item, h.total())).collect();
        assert_eq!(found, vec![(0, 0, 12), (1, 0, 5), (2, 0, 32), (2, 2, 1)]);
        assert!(search(&s, &infos, &Query::parse("netherita")).is_empty());
    }

    #[test]
    fn rows_by_item_group_and_sort_by_distance() {
        let (s, infos) = world();
        let hits = search(&s, &infos, &Query::parse("diamante"));
        let rows = rows_by_item(&s, &infos, &hits, [0.5, 64.5, 0.5]);
        // Primero «Diamante» (d antes que e: «diamante» < «espada de diamante»), luego la espada.
        assert_eq!(rows[0], Row::ItemHeader { item: 0, total: 49, containers: 3 });
        let order: Vec<usize> = rows[1..4]
            .iter()
            .map(|r| match r {
                Row::Entry(h) => h.container,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(order, vec![1, 0, 2], "del más cercano al más lejano");
        assert_eq!(rows[4], Row::ItemHeader { item: 2, total: 1, containers: 1 });
        assert_eq!(rows.len(), 6);
    }

    #[test]
    fn rows_by_container_group_nearest_first() {
        let (s, infos) = world();
        let hits = search(&s, &infos, &Query::parse(""));
        let rows = rows_by_container(&s, &infos, &hits, [0.5, 64.5, 0.5]);
        let headers: Vec<(usize, u64)> = rows
            .iter()
            .filter_map(|r| match r {
                Row::ContainerHeader { container, total } => Some((*container, *total)),
                _ => None,
            })
            .collect();
        assert_eq!(headers, vec![(1, 5), (0, 17), (2, 33)]);
        // Dentro del cofre: «Diamante» antes que «Pan».
        let chest: Vec<u32> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Entry(h) if h.container == 0 => Some(h.item),
                _ => None,
            })
            .collect();
        assert_eq!(chest, vec![0, 1]);
    }

    #[test]
    fn row_heights_are_stable() {
        assert_eq!(Row::Entry(Hit { container: 0, item: 0, direct: 1, nested: 0 }).height(), ENTRY_H);
        assert_eq!(Row::ItemHeader { item: 0, total: 1, containers: 1 }.height(), HEADER_H);
    }
}
