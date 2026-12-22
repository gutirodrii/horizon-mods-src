//! El Registro Onírico: el catálogo de anomalías (sección 4 del encargo, ampliado) y la geometría
//! de «detectarlas con la mirada».
//!
//! Cada anomalía del catálogo es una *especie* con un número estable (lo que se guarda en el
//! Registro del jugador). Un sueño elige al azar unas cuantas, de cualquier categoría: puede
//! tocar tres objetos y dos estructuras y ningún efecto.
use std::sync::OnceLock;

use crate::rng::Rng;
use crate::structures::Shape;

/// Número estable de una especie del Registro.
pub type Id = u16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Criatura,
    Objeto,
    Estructura,
    Efecto,
}

impl Category {
    pub const ALL: [Category; 4] = [Category::Criatura, Category::Objeto, Category::Estructura, Category::Efecto];

    pub fn name(self) -> &'static str {
        match self {
            Category::Criatura => "Criaturas",
            Category::Objeto => "Objetos",
            Category::Estructura => "Estructuras",
            Category::Efecto => "Efectos",
        }
    }

    pub fn singular(self) -> &'static str {
        match self {
            Category::Criatura => "Criatura",
            Category::Objeto => "Objeto",
            Category::Estructura => "Estructura",
            Category::Efecto => "Efecto",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// Color de la categoría en la interfaz (ARGB).
    pub fn color(self) -> u32 {
        match self {
            Category::Criatura => 0xFF_FF_8A_7A,
            Category::Objeto => 0xFF_FF_D8_6A,
            Category::Estructura => 0xFF_7A_C8_FF,
            Category::Efecto => 0xFF_C8_8A_FF,
        }
    }

    /// Peso de la categoría al repartir las anomalías de un sueño.
    fn weight(self) -> u32 {
        match self {
            Category::Criatura => 34,
            Category::Objeto => 24,
            Category::Estructura => 27,
            Category::Efecto => 15,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rarity {
    Common,
    Rare,
    Epic,
}

impl Rarity {
    pub fn name(self) -> &'static str {
        match self {
            Rarity::Common => "Común",
            Rarity::Rare => "Rara",
            Rarity::Epic => "Legendaria",
        }
    }

    pub fn color(self) -> u32 {
        match self {
            Rarity::Common => 0xFF_C8_C8_D8,
            Rarity::Rare => 0xFF_6A_C8_FF,
            Rarity::Epic => 0xFF_FF_C8_4A,
        }
    }

    /// Fragmentos de lucidez que da detectarla.
    pub fn fragments(self) -> u32 {
        match self {
            Rarity::Common | Rarity::Rare => 1,
            Rarity::Epic => 3,
        }
    }

    /// Experiencia de soñador que da detectarla.
    pub fn xp(self) -> u32 {
        match self {
            Rarity::Common => 10,
            Rarity::Rare => 25,
            Rarity::Epic => 60,
        }
    }

    pub fn essence(self) -> Essence {
        match self {
            Rarity::Common => Essence::Reflejo,
            Rarity::Rare => Essence::Eco,
            Rarity::Epic => Essence::OtroLado,
        }
    }
}

/// Esencias oníricas (sección 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Essence {
    Reflejo,
    Eco,
    OtroLado,
}

impl Essence {
    pub const ALL: [Essence; 3] = [Essence::Reflejo, Essence::Eco, Essence::OtroLado];

    pub fn item(self) -> &'static str {
        match self {
            Essence::Reflejo => "oniricraft:esencia_reflejo",
            Essence::Eco => "oniricraft:esencia_eco",
            Essence::OtroLado => "oniricraft:esencia_otro_lado",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// Qué es exactamente una especie: de qué está hecha la anomalía.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spec {
    /// Un mob que sostiene algo que no le toca (un zombi con arco).
    Armed { mob: &'static str, item: &'static str },
    /// Un mob con algo en la cabeza que no le toca.
    Hat { mob: &'static str, item: &'static str },
    /// Un mob con la voz de otro (el pollo que muge).
    Voice { mob: &'static str, sound: &'static str },
    /// Un mob de un tamaño imposible.
    Sized { mob: &'static str, scale: f32 },
    /// Un objeto gigante que flota sobre un pedestal.
    Floating { item: &'static str },
    /// Un maniquí con cabeza y algo en la mano.
    Mannequin { head: &'static str, hand: &'static str },
    /// Llueven objetos fantasma. `item` vacío: los que perdiste (La Lluvia de Ayer).
    Rain { item: &'static str },
    /// Un bloque que no debería estar ahí, sobre un altar.
    Misplaced { block: &'static str },
    /// Una estructura imposible.
    Structure { shape: Shape },
    /// Una zona donde el cuerpo se comporta raro.
    Zone { effect: &'static str, amplifier: u8 },
    /// Una zona donde suena algo que no está.
    Sound { sound: &'static str },
    /// Tu sombra, con dos segundos de retraso.
    Shadow,
}

/// Cómo se detecta una anomalía.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detection {
    /// Mirándola un momento.
    Stare,
    /// Quedándose dentro de su zona.
    Enter,
}

impl Spec {
    pub fn detection(&self) -> Detection {
        match self {
            Spec::Zone { .. } | Spec::Sound { .. } => Detection::Enter,
            _ => Detection::Stare,
        }
    }

    /// El mob que hay que hacer aparecer, si es una criatura.
    pub fn mob(&self) -> Option<&'static str> {
        match self {
            Spec::Armed { mob, .. } | Spec::Hat { mob, .. } | Spec::Voice { mob, .. } | Spec::Sized { mob, .. } => Some(mob),
            _ => None,
        }
    }

    /// Pista para una especie aún no descubierta.
    pub fn hint(&self) -> &'static str {
        match self {
            Spec::Armed { .. } => "Alguien sostiene algo que no le corresponde.",
            Spec::Hat { .. } => "Fíjate en lo que llevan en la cabeza.",
            Spec::Voice { .. } => "Escucha: su voz no es la suya.",
            Spec::Sized { .. } => "Su tamaño no es el que recuerdas.",
            Spec::Floating { .. } => "Un objeto enorme flota sobre un pedestal.",
            Spec::Mannequin { .. } => "Una figura inmóvil que nadie talló.",
            Spec::Rain { .. } => "Mira al cielo: no llueve agua.",
            Spec::Misplaced { .. } => "Un bloque que no pertenece a este lugar.",
            Spec::Structure { .. } => "Algo imposible cuelga del cielo o deforma el suelo.",
            Spec::Zone { .. } => "Un círculo en el suelo donde tu cuerpo no obedece.",
            Spec::Sound { .. } => "Un círculo en el suelo donde suena lo que no está.",
            Spec::Shadow => "Mira detrás de ti.",
        }
    }

    /// Cómo se detecta, en palabras.
    pub fn how(&self) -> &'static str {
        match self.detection() {
            Detection::Stare => "Se detecta mirándola fijamente un segundo.",
            Detection::Enter => "Se detecta quedándote dentro del círculo.",
        }
    }
}

/// Una especie del Registro.
#[derive(Clone, Debug, PartialEq)]
pub struct Species {
    pub id: Id,
    pub category: Category,
    pub rarity: Rarity,
    pub name: String,
    /// Ítem que la representa en la interfaz.
    pub icon: &'static str,
    pub spec: Spec,
}

// ───────────────────────────── tablas ─────────────────────────────

/// Mobs que pueden sostener o llevar puesto algo: id y nombre.
const HOLDERS: [(&str, &str); 6] = [
    ("minecraft:zombie", "Zombi"),
    ("minecraft:skeleton", "Esqueleto"),
    ("minecraft:husk", "Zombi momificado"),
    ("minecraft:stray", "Esqueleto glacial"),
    ("minecraft:drowned", "Ahogado"),
    ("minecraft:villager", "Aldeano"),
];

/// Cosas que sostener: ítem, nombre con artículo implícito, rareza y mobs para los que es normal.
const HELD: [(&str, &str, Rarity, &[&str]); 8] = [
    ("minecraft:bow", "arco", Rarity::Common, &["minecraft:skeleton", "minecraft:stray"]),
    ("minecraft:iron_sword", "espada", Rarity::Common, &["minecraft:zombie", "minecraft:husk"]),
    ("minecraft:trident", "tridente", Rarity::Rare, &["minecraft:drowned"]),
    ("minecraft:fishing_rod", "caña de pescar", Rarity::Common, &["minecraft:drowned"]),
    ("minecraft:clock", "reloj", Rarity::Common, &[]),
    ("minecraft:torch", "antorcha", Rarity::Common, &[]),
    ("minecraft:poppy", "amapola", Rarity::Common, &[]),
    ("minecraft:diamond_pickaxe", "pico de diamante", Rarity::Rare, &[]),
];

/// Sombreros: ítem, nombre y rareza. Los aldeanos no llevan.
const HATS: [(&str, &str, Rarity); 4] = [
    ("minecraft:creeper_head", "cabeza de creeper", Rarity::Common),
    ("minecraft:carved_pumpkin", "calabaza", Rarity::Common),
    ("minecraft:turtle_helmet", "caparazón de tortuga", Rarity::Common),
    ("minecraft:dragon_head", "cabeza de dragón", Rarity::Rare),
];

/// Voces cambiadas: mob, nombre de la anomalía, sonido y rareza.
const VOICES: [(&str, &str, &str, Rarity); 11] = [
    ("minecraft:chicken", "El pollo que muge", "minecraft:entity.cow.ambient", Rarity::Common),
    ("minecraft:cow", "La vaca que cacarea", "minecraft:entity.chicken.ambient", Rarity::Common),
    ("minecraft:pig", "El cerdo que ladra", "minecraft:entity.wolf.ambient", Rarity::Common),
    ("minecraft:sheep", "La oveja que maúlla", "minecraft:entity.cat.ambient", Rarity::Common),
    ("minecraft:wolf", "El lobo que gruñe como un cerdo", "minecraft:entity.pig.ambient", Rarity::Common),
    ("minecraft:cat", "El gato que bala", "minecraft:entity.sheep.ambient", Rarity::Common),
    ("minecraft:villager", "El aldeano que relincha", "minecraft:entity.horse.ambient", Rarity::Common),
    ("minecraft:horse", "El caballo que regatea", "minecraft:entity.villager.ambient", Rarity::Common),
    ("minecraft:rabbit", "El conejo que ruge", "minecraft:entity.ravager.roar", Rarity::Rare),
    ("minecraft:iron_golem", "El gólem que ronronea", "minecraft:entity.cat.purr", Rarity::Rare),
    ("minecraft:frog", "La rana que aúlla", "minecraft:entity.wolf.howl", Rarity::Rare),
];

/// Mobs de tamaño imposible: id, nombre y si su versión gigante es rara.
const SIZED: [(&str, &str, bool); 8] = [
    ("minecraft:chicken", "Pollo", false),
    ("minecraft:cow", "Vaca", false),
    ("minecraft:pig", "Cerdo", false),
    ("minecraft:sheep", "Oveja", false),
    ("minecraft:rabbit", "Conejo", false),
    ("minecraft:villager", "Aldeano", false),
    ("minecraft:zombie", "Zombi", true),
    ("minecraft:spider", "Araña", true),
];

pub const TINY: f32 = 0.4;
pub const GIANT: f32 = 2.4;

/// Objetos gigantes que flotan: ítem, nombre y rareza.
const FLOATING: [(&str, &str, Rarity); 16] = [
    ("minecraft:clock", "El reloj suspendido", Rarity::Common),
    ("minecraft:compass", "La brújula sin norte", Rarity::Common),
    ("minecraft:diamond", "El diamante colosal", Rarity::Common),
    ("minecraft:emerald", "La esmeralda colosal", Rarity::Common),
    ("minecraft:cookie", "La galleta imposible", Rarity::Common),
    ("minecraft:egg", "El huevo en el aire", Rarity::Common),
    ("minecraft:golden_carrot", "La zanahoria dorada gigante", Rarity::Common),
    ("minecraft:spyglass", "El catalejo que te mira", Rarity::Common),
    ("minecraft:ender_eye", "El ojo que flota", Rarity::Common),
    ("minecraft:music_disc_13", "El disco que gira solo", Rarity::Common),
    ("minecraft:experience_bottle", "La botella de recuerdos", Rarity::Common),
    ("minecraft:totem_of_undying", "El tótem vigilante", Rarity::Rare),
    ("minecraft:elytra", "Las alas sin dueño", Rarity::Rare),
    ("minecraft:enchanted_golden_apple", "La manzana prohibida", Rarity::Rare),
    ("minecraft:heart_of_the_sea", "El corazón del mar", Rarity::Rare),
    ("minecraft:nether_star", "La estrella caída", Rarity::Epic),
];

/// Maniquíes: cabeza, mano, nombre y rareza.
const MANNEQUINS: [(&str, &str, &str, Rarity); 8] = [
    ("minecraft:carved_pumpkin", "minecraft:diamond_sword", "El espantapájaros armado", Rarity::Common),
    ("minecraft:creeper_head", "minecraft:tnt", "El maniquí explosivo", Rarity::Common),
    ("minecraft:player_head", "minecraft:fishing_rod", "El pescador inmóvil", Rarity::Common),
    ("minecraft:skeleton_skull", "minecraft:bow", "El arquero de madera", Rarity::Common),
    ("minecraft:zombie_head", "minecraft:poppy", "El pretendiente", Rarity::Common),
    ("minecraft:golden_helmet", "minecraft:golden_sword", "El rey de palo", Rarity::Common),
    ("minecraft:turtle_helmet", "minecraft:trident", "El buzo de madera", Rarity::Rare),
    ("minecraft:dragon_head", "minecraft:end_crystal", "El heraldo del dragón", Rarity::Rare),
];

/// Lluvias de objetos: ítem (vacío: los perdidos), nombre y rareza.
const RAINS: [(&str, &str, Rarity); 7] = [
    ("", "La Lluvia de Ayer", Rarity::Rare),
    ("minecraft:cod", "Lluvia de peces", Rarity::Common),
    ("minecraft:cookie", "Lluvia de galletas", Rarity::Common),
    ("minecraft:feather", "Lluvia de plumas", Rarity::Common),
    ("minecraft:clock", "Lluvia de relojes", Rarity::Common),
    ("minecraft:bone", "Lluvia de huesos", Rarity::Common),
    ("minecraft:diamond", "Lluvia de diamantes", Rarity::Rare),
];

/// Bloques fuera de lugar: bloque, nombre y rareza.
const MISPLACED: [(&str, &str, Rarity); 14] = [
    ("minecraft:spawner", "El generador vacío", Rarity::Common),
    ("minecraft:end_portal_frame", "El marco sin portal", Rarity::Common),
    ("minecraft:bell", "La campana sola", Rarity::Common),
    ("minecraft:jukebox", "El tocadiscos mudo", Rarity::Common),
    ("minecraft:enchanting_table", "La mesa que susurra", Rarity::Common),
    ("minecraft:lodestone", "La piedra imán", Rarity::Common),
    ("minecraft:cake", "La tarta intacta", Rarity::Common),
    ("minecraft:anvil", "El yunque olvidado", Rarity::Common),
    ("minecraft:tnt", "La dinamita olvidada", Rarity::Common),
    ("minecraft:sponge", "La esponja seca", Rarity::Common),
    ("minecraft:ancient_debris", "Los escombros antiguos", Rarity::Rare),
    ("minecraft:conduit", "El canalizador en tierra", Rarity::Rare),
    ("minecraft:beacon", "El faro sin luz", Rarity::Rare),
    ("minecraft:dragon_egg", "El huevo de dragón", Rarity::Epic),
];

/// Zonas de efecto: efecto, amplificador, nombre, icono y rareza.
const ZONES: [(&str, u8, &str, &str, Rarity); 7] = [
    ("minecraft:jump_boost", 4, "Gravedad lunar", "minecraft:rabbit_foot", Rarity::Common),
    ("minecraft:slowness", 3, "Tiempo espeso", "minecraft:cobweb", Rarity::Common),
    ("minecraft:speed", 4, "Viento a favor", "minecraft:sugar", Rarity::Common),
    ("minecraft:levitation", 1, "El suelo que sube", "minecraft:feather", Rarity::Common),
    ("minecraft:darkness", 0, "El apagón", "minecraft:ink_sac", Rarity::Common),
    ("minecraft:night_vision", 0, "Ojos de gato", "minecraft:golden_carrot", Rarity::Common),
    ("minecraft:nausea", 0, "El mareo", "minecraft:pufferfish", Rarity::Rare),
];

/// Zonas de sonido: sonido, nombre, icono y rareza.
const SOUNDS: [(&str, &str, &str, Rarity); 8] = [
    ("minecraft:entity.cow.ambient", "La vaca invisible", "minecraft:leather", Rarity::Common),
    ("minecraft:block.bell.use", "Campanas de ninguna parte", "minecraft:bell", Rarity::Common),
    ("minecraft:block.wooden_door.open", "La puerta que no está", "minecraft:oak_door", Rarity::Common),
    ("minecraft:entity.villager.ambient", "El aldeano invisible", "minecraft:emerald", Rarity::Common),
    ("minecraft:block.anvil.use", "La forja fantasma", "minecraft:anvil", Rarity::Common),
    ("minecraft:block.note_block.harp", "El piano de aire", "minecraft:note_block", Rarity::Common),
    ("minecraft:ambient.cave", "Susurros de la cueva", "minecraft:sculk", Rarity::Rare),
    ("minecraft:entity.ghast.ambient", "El lamento lejano", "minecraft:ghast_tear", Rarity::Rare),
];

const BASE_ARMED: Id = 0;
const BASE_HAT: Id = 200;
const BASE_VOICE: Id = 400;
const BASE_SIZED: Id = 500;
const BASE_FLOATING: Id = 1000;
const BASE_MANNEQUIN: Id = 1100;
const BASE_RAIN: Id = 1200;
const BASE_MISPLACED: Id = 1300;
const BASE_STRUCTURE: Id = 2000;
const BASE_ZONE: Id = 3000;
const BASE_SOUND: Id = 3100;
pub const SHADOW_ID: Id = 3200;

fn egg_of(mob: &str) -> &'static str {
    match mob {
        "minecraft:zombie" => "minecraft:zombie_spawn_egg",
        "minecraft:skeleton" => "minecraft:skeleton_spawn_egg",
        "minecraft:husk" => "minecraft:husk_spawn_egg",
        "minecraft:stray" => "minecraft:stray_spawn_egg",
        "minecraft:drowned" => "minecraft:drowned_spawn_egg",
        "minecraft:villager" => "minecraft:villager_spawn_egg",
        "minecraft:chicken" => "minecraft:chicken_spawn_egg",
        "minecraft:cow" => "minecraft:cow_spawn_egg",
        "minecraft:pig" => "minecraft:pig_spawn_egg",
        "minecraft:sheep" => "minecraft:sheep_spawn_egg",
        "minecraft:wolf" => "minecraft:wolf_spawn_egg",
        "minecraft:cat" => "minecraft:cat_spawn_egg",
        "minecraft:horse" => "minecraft:horse_spawn_egg",
        "minecraft:rabbit" => "minecraft:rabbit_spawn_egg",
        "minecraft:iron_golem" => "minecraft:iron_golem_spawn_egg",
        "minecraft:frog" => "minecraft:frog_spawn_egg",
        "minecraft:spider" => "minecraft:spider_spawn_egg",
        _ => "minecraft:egg",
    }
}

fn build_catalog() -> Vec<Species> {
    let mut out = Vec::new();
    let mut add = |id: Id, category, rarity, name: String, icon: &'static str, spec| {
        out.push(Species { id, category, rarity, name, icon, spec });
    };
    for (mi, (mob, mob_name)) in HOLDERS.iter().enumerate() {
        for (ii, (item, item_name, rarity, normal)) in HELD.iter().enumerate() {
            if normal.contains(mob) {
                continue;
            }
            let id = BASE_ARMED + (mi * 16 + ii) as Id;
            add(id, Category::Criatura, *rarity, format!("{mob_name} con {item_name}"), item, Spec::Armed { mob, item });
        }
        if *mob == "minecraft:villager" {
            continue;
        }
        for (hi, (item, item_name, rarity)) in HATS.iter().enumerate() {
            let id = BASE_HAT + (mi * 16 + hi) as Id;
            add(id, Category::Criatura, *rarity, format!("{mob_name} con {item_name}"), item, Spec::Hat { mob, item });
        }
    }
    for (i, (mob, name, sound, rarity)) in VOICES.iter().enumerate() {
        add(BASE_VOICE + i as Id, Category::Criatura, *rarity, (*name).to_owned(), egg_of(mob), Spec::Voice { mob, sound });
    }
    for (i, (mob, name, giant_rare)) in SIZED.iter().enumerate() {
        let id = BASE_SIZED + (i * 2) as Id;
        add(id, Category::Criatura, Rarity::Common, format!("{name} en miniatura"), egg_of(mob), Spec::Sized { mob, scale: TINY });
        let rarity = if *giant_rare { Rarity::Rare } else { Rarity::Common };
        add(id + 1, Category::Criatura, rarity, format!("{name} gigante"), egg_of(mob), Spec::Sized { mob, scale: GIANT });
    }
    for (i, (item, name, rarity)) in FLOATING.iter().enumerate() {
        add(BASE_FLOATING + i as Id, Category::Objeto, *rarity, (*name).to_owned(), item, Spec::Floating { item });
    }
    for (i, (head, hand, name, rarity)) in MANNEQUINS.iter().enumerate() {
        add(BASE_MANNEQUIN + i as Id, Category::Objeto, *rarity, (*name).to_owned(), "minecraft:armor_stand", Spec::Mannequin { head, hand });
    }
    for (i, (item, name, rarity)) in RAINS.iter().enumerate() {
        let icon = if item.is_empty() { "minecraft:bundle" } else { item };
        add(BASE_RAIN + i as Id, Category::Objeto, *rarity, (*name).to_owned(), icon, Spec::Rain { item });
    }
    for (i, (block, name, rarity)) in MISPLACED.iter().enumerate() {
        add(BASE_MISPLACED + i as Id, Category::Objeto, *rarity, (*name).to_owned(), block, Spec::Misplaced { block });
    }
    for (i, shape) in Shape::ALL.iter().enumerate() {
        let info = shape.info();
        add(BASE_STRUCTURE + i as Id, Category::Estructura, info.rarity, info.name.to_owned(), info.icon, Spec::Structure { shape: *shape });
    }
    for (i, (effect, amplifier, name, icon, rarity)) in ZONES.iter().enumerate() {
        add(BASE_ZONE + i as Id, Category::Efecto, *rarity, (*name).to_owned(), icon, Spec::Zone { effect, amplifier: *amplifier });
    }
    for (i, (sound, name, icon, rarity)) in SOUNDS.iter().enumerate() {
        add(BASE_SOUND + i as Id, Category::Efecto, *rarity, (*name).to_owned(), icon, Spec::Sound { sound });
    }
    add(SHADOW_ID, Category::Efecto, Rarity::Common, "Sombra duplicada".to_owned(), "minecraft:black_dye", Spec::Shadow);
    out.sort_by_key(|s| s.id);
    out
}

/// Todas las especies, ordenadas por número.
pub fn catalog() -> &'static [Species] {
    static CATALOG: OnceLock<Vec<Species>> = OnceLock::new();
    CATALOG.get_or_init(build_catalog)
}

pub fn species(id: Id) -> Option<&'static Species> {
    let all = catalog();
    all.binary_search_by_key(&id, |s| s.id).ok().map(|i| &all[i])
}

/// Número de especies de una categoría.
pub fn count_in(category: Category) -> usize {
    catalog().iter().filter(|s| s.category == category).count()
}

/// Probabilidades de que una anomalía sea rara o legendaria, según el nivel de soñador.
pub fn rarity_odds(level: u32) -> (f64, f64) {
    let level = f64::from(level.min(30));
    ((0.22 + 0.008 * level).min(0.45), (0.03 + 0.004 * level).min(0.15))
}

/// Elige al azar la siguiente anomalía de un sueño: categoría por pesos, rareza según el nivel y
/// una especie que no esté ya en `taken`. `has_lost`: si hay objetos perdidos para La Lluvia de Ayer.
pub fn roll(rng: &mut Rng, level: u32, has_lost: bool, taken: &[Id]) -> Option<&'static Species> {
    let total: u32 = Category::ALL.iter().map(|c| c.weight()).sum();
    let mut pick = rng.below(total);
    let mut category = Category::Criatura;
    for c in Category::ALL {
        if pick < c.weight() {
            category = c;
            break;
        }
        pick -= c.weight();
    }
    let (rare, epic) = rarity_odds(level);
    let r = rng.unit();
    let wanted = if r < epic {
        Rarity::Epic
    } else if r < epic + rare {
        Rarity::Rare
    } else {
        Rarity::Common
    };
    let allowed = |s: &&Species| {
        s.category == category && !taken.contains(&s.id) && (has_lost || s.spec != Spec::Rain { item: "" })
    };
    // Si no queda ninguna de esa rareza, vale una más corriente; y si no, cualquiera de la categoría.
    for rarity in [wanted, Rarity::Rare, Rarity::Common] {
        if rarity > wanted {
            continue;
        }
        let pool: Vec<&Species> = catalog().iter().filter(allowed).filter(|s| s.rarity == rarity).collect();
        if let Some(s) = rng.pick(&pool) {
            return Some(s);
        }
    }
    let pool: Vec<&Species> = catalog().iter().filter(allowed).collect();
    rng.pick(&pool).copied()
}

/// Ticks mirando fijamente para detectar una anomalía.
pub const STARE_TICKS: u32 = 20;
/// Ticks dentro de una zona para detectarla.
pub const ENTER_TICKS: u32 = 30;
/// Distancia a la que la Lucidez 1 ilumina las anomalías.
pub const GLOW_RANGE: f64 = 10.0;
/// Distancia máxima a la que se detecta con la mirada.
pub const REACH: f64 = 56.0;

/// ¿Mira quien está en `eye`, hacia `view` (no hace falta normalizado), a la caja centrada en
/// `center` de medio lado `half`, a no más de `reach` bloques? La caja crece un poco con la
/// distancia (unos 2°) para que no haga falta apuntar al píxel: vale mirar cualquier parte de ella.
pub fn looking_at(eye: [f64; 3], view: [f64; 3], center: [f64; 3], half: [f64; 3], reach: f64) -> bool {
    let vlen = (view[0] * view[0] + view[1] * view[1] + view[2] * view[2]).sqrt();
    if vlen < 1e-9 {
        return false;
    }
    let d = [center[0] - eye[0], center[1] - eye[1], center[2] - eye[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let grow = dist * 0.035;
    let (mut t0, mut t1) = (0.0f64, reach);
    for i in 0..3 {
        let dir = view[i] / vlen;
        let (lo, hi) = (center[i] - half[i] - grow - eye[i], center[i] + half[i] + grow - eye[i]);
        if dir.abs() < 1e-9 {
            if lo > 0.0 || hi < 0.0 {
                return false;
            }
            continue;
        }
        let (a, b) = (lo / dir, hi / dir);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Distancia de `p` a la caja (0 si está dentro).
pub fn distance_to_box(p: [f64; 3], center: [f64; 3], half: [f64; 3]) -> f64 {
    let mut sum = 0.0;
    for i in 0..3 {
        let d = ((p[i] - center[i]).abs() - half[i]).max(0.0);
        sum += d * d;
    }
    sum.sqrt()
}

/// Distancia horizontal entre dos puntos.
pub fn flat_distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINT: [f64; 3] = [0.5, 0.5, 0.5];

    #[test]
    fn looking_straight_counts() {
        assert!(looking_at([0.0; 3], [1.0, 0.0, 0.0], [10.0, 0.0, 0.0], POINT, REACH));
    }

    #[test]
    fn looking_away_does_not() {
        assert!(!looking_at([0.0; 3], [-1.0, 0.0, 0.0], [10.0, 0.0, 0.0], POINT, REACH));
        assert!(!looking_at([0.0; 3], [0.0, 0.0, 1.0], [10.0, 0.0, 0.0], POINT, REACH));
    }

    #[test]
    fn too_far_does_not() {
        assert!(!looking_at([0.0; 3], [1.0, 0.0, 0.0], [80.0, 0.0, 0.0], POINT, REACH));
    }

    #[test]
    fn any_part_of_a_tall_thing_counts() {
        // Una columna de 12 de alto a 10 bloques: vale mirar la base, el centro o la punta.
        let (center, half) = ([10.0, 6.0, 0.0], [1.0, 6.0, 1.0]);
        for y in [0.5, 6.0, 11.5] {
            assert!(looking_at([0.0; 3], [10.0, y, 0.0], center, half, REACH), "altura {y}");
        }
        assert!(!looking_at([0.0; 3], [10.0, 20.0, 0.0], center, half, REACH));
    }

    #[test]
    fn box_distance() {
        assert_eq!(distance_to_box([0.0; 3], [0.0; 3], [1.0; 3]), 0.0);
        assert_eq!(distance_to_box([5.0, 0.0, 0.0], [0.0; 3], [1.0; 3]), 4.0);
    }

    #[test]
    fn catalogue_ids_are_unique_and_sorted() {
        let all = catalog();
        assert!(all.len() >= 190, "{}", all.len());
        assert!(all.windows(2).all(|w| w[0].id < w[1].id));
        for s in all {
            assert_eq!(species(s.id).map(|x| x.id), Some(s.id));
            assert!(!s.name.is_empty());
        }
        assert!(count_in(Category::Estructura) >= 50);
        assert!(species(60_000).is_none());
    }

    #[test]
    fn normal_equipment_is_not_an_anomaly() {
        // Un esqueleto con arco o un zombi con espada son vanilla.
        assert!(catalog().iter().all(|s| s.spec != Spec::Armed { mob: "minecraft:skeleton", item: "minecraft:bow" }));
        assert!(catalog().iter().any(|s| s.spec == Spec::Armed { mob: "minecraft:zombie", item: "minecraft:bow" }));
        assert!(catalog().iter().any(|s| s.spec == Spec::Armed { mob: "minecraft:skeleton", item: "minecraft:iron_sword" }));
    }

    #[test]
    fn rolls_are_varied_and_never_repeat() {
        let mut seen_categories = std::collections::HashSet::new();
        let mut mixes = std::collections::HashSet::new();
        for seed in 0..60 {
            let mut rng = Rng::new(seed);
            let mut taken = Vec::new();
            let mut mix = [0u8; 4];
            for _ in 0..8 {
                let s = roll(&mut rng, 5, false, &taken).expect("hay especies de sobra");
                assert!(!taken.contains(&s.id));
                assert!(s.spec != Spec::Rain { item: "" }, "sin objetos perdidos no hay Lluvia de Ayer");
                taken.push(s.id);
                mix[s.category.index()] += 1;
                seen_categories.insert(s.category);
            }
            mixes.insert(mix);
        }
        assert_eq!(seen_categories.len(), 4);
        // El reparto por categorías cambia de un sueño a otro.
        assert!(mixes.len() > 10, "{}", mixes.len());
        // Y a veces falta una categoría entera.
        assert!(mixes.iter().any(|m| m.contains(&0)));
    }

    #[test]
    fn odds_grow_with_level() {
        let (r1, e1) = rarity_odds(1);
        let (r30, e30) = rarity_odds(30);
        assert!(r30 > r1 && e30 > e1);
        assert!(r30 + e30 < 1.0);
    }
}
