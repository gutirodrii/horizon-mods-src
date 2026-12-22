//! Las estructuras imposibles del sueño: 56 formas, cada una con materiales, tamaño y patrón al
//! azar, para que ninguna salga dos veces igual.
//!
//! Todo es puro: escribe nombres de bloque en la copia ([`Snapshot`]) y devuelve la caja que ocupa.
use crate::anomaly::Rarity;
use crate::plan::Snapshot;
use crate::rng::Rng;

const WOODS: [&str; 11] =
    ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "bamboo", "crimson", "warped"];
/// Maderas con hojas (para los árboles).
const TREES: [&str; 8] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry"];
pub const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue",
    "brown", "green", "red", "black",
];
const STONES: [(&str, &str, &str); 16] = [
    ("stone_bricks", "mossy_stone_bricks", "chiseled_stone_bricks"),
    ("cobblestone", "mossy_cobblestone", "stone"),
    ("deepslate_bricks", "deepslate_tiles", "chiseled_deepslate"),
    ("sandstone", "smooth_sandstone", "chiseled_sandstone"),
    ("red_sandstone", "smooth_red_sandstone", "chiseled_red_sandstone"),
    ("bricks", "terracotta", "granite"),
    ("quartz_block", "quartz_bricks", "chiseled_quartz_block"),
    ("prismarine_bricks", "prismarine", "dark_prismarine"),
    ("nether_bricks", "red_nether_bricks", "chiseled_nether_bricks"),
    ("polished_blackstone_bricks", "blackstone", "gilded_blackstone"),
    ("end_stone_bricks", "purpur_block", "purpur_pillar"),
    ("mud_bricks", "packed_mud", "mangrove_planks"),
    ("tuff_bricks", "polished_tuff", "chiseled_tuff"),
    ("cut_copper", "weathered_cut_copper", "oxidized_copper"),
    ("polished_andesite", "andesite", "polished_diorite"),
    ("calcite", "smooth_basalt", "amethyst_block"),
];
const PRECIOUS: [&str; 18] = [
    "gold_block", "iron_block", "diamond_block", "emerald_block", "lapis_block", "redstone_block", "amethyst_block",
    "copper_block", "packed_ice", "blue_ice", "snow_block", "honeycomb_block", "obsidian", "crying_obsidian",
    "bone_block", "sculk", "moss_block", "hay_block",
];
const LIGHTS: [&str; 6] =
    ["glowstone", "sea_lantern", "shroomlight", "ochre_froglight", "pearlescent_froglight", "verdant_froglight"];

fn mc(name: &str) -> String {
    format!("minecraft:{name}")
}

fn log_of(wood: &str) -> String {
    match wood {
        "crimson" | "warped" => mc(&format!("{wood}_stem")),
        "bamboo" => mc("bamboo_block"),
        _ => mc(&format!("{wood}_log")),
    }
}

fn pick<'a>(rng: &mut Rng, items: &[&'a str]) -> &'a str {
    rng.pick(items).copied().unwrap_or("stone")
}

/// Los materiales de una estructura.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub main: String,
    pub alt: String,
    pub accent: String,
    pub light: String,
    pub glass: String,
}

impl Palette {
    /// Una familia de materiales al azar: maderas, piedras, colores o bloques preciosos.
    pub fn random(rng: &mut Rng) -> Palette {
        let (main, alt, accent) = match rng.below(4) {
            0 => {
                let (a, b) = (pick(rng, &WOODS), pick(rng, &WOODS));
                (mc(&format!("{a}_planks")), mc(&format!("{b}_planks")), log_of(a))
            }
            1 => {
                let (m, a, c) = STONES[rng.below(STONES.len() as u32) as usize];
                (mc(m), mc(a), mc(c))
            }
            2 => {
                let material = pick(rng, &["concrete", "wool", "terracotta"]);
                let (a, b, c) = (pick(rng, &COLORS), pick(rng, &COLORS), pick(rng, &COLORS));
                (mc(&format!("{a}_{material}")), mc(&format!("{b}_{material}")), mc(&format!("{c}_concrete")))
            }
            _ => (mc(pick(rng, &PRECIOUS)), mc(pick(rng, &PRECIOUS)), mc(pick(rng, &PRECIOUS))),
        };
        let glass = if rng.chance(0.2) { mc("glass") } else { mc(&format!("{}_stained_glass", pick(rng, &COLORS))) };
        Palette { main, alt, accent, light: mc(pick(rng, &LIGHTS)), glass }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// El material principal, mezclado con el alterno según el patrón.
    Main,
    Alt,
    Accent,
    Light,
    Glass,
}

/// Cómo se mezclan el material principal y el alterno.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pattern {
    Solid,
    /// Franjas horizontales de este grosor.
    StripesY(i32),
    /// Franjas verticales de este grosor.
    StripesX(i32),
    Checker,
    /// Motas: tanto por ciento del alterno.
    Noise(u32),
}

impl Pattern {
    pub fn random(rng: &mut Rng) -> Pattern {
        match rng.below(100) {
            0..=29 => Pattern::Solid,
            30..=49 => Pattern::StripesY(rng.range(1, 4)),
            50..=59 => Pattern::StripesX(rng.range(1, 4)),
            60..=71 => Pattern::Checker,
            _ => Pattern::Noise(15 + rng.below(40)),
        }
    }
}

fn hash3(p: [i32; 3], salt: u64) -> u64 {
    let h = (p[0] as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (p[1] as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (p[2] as i64 as u64).wrapping_mul(0x1656_67B1_9E37_79F9)
        ^ salt;
    Rng::new(h).next_u64()
}

fn round(v: f64) -> i32 {
    v.round() as i32
}

/// Escribe una estructura en la copia y recuerda la caja que ocupa.
pub struct Builder<'a> {
    pub snap: &'a mut Snapshot,
    ids: [u16; 5],
    pub pattern: Pattern,
    salt: u64,
    min: [i32; 3],
    max: [i32; 3],
    placed: u32,
}

impl<'a> Builder<'a> {
    pub fn new(snap: &'a mut Snapshot, palette: &Palette, pattern: Pattern, salt: u64) -> Builder<'a> {
        let ids = [
            snap.id_of(&palette.main),
            snap.id_of(&palette.alt),
            snap.id_of(&palette.accent),
            snap.id_of(&palette.light),
            snap.id_of(&palette.glass),
        ];
        Builder { snap, ids, pattern, salt, min: [i32::MAX; 3], max: [i32::MIN; 3], placed: 0 }
    }

    fn touch(&mut self, p: [i32; 3]) {
        for i in 0..3 {
            self.min[i] = self.min[i].min(p[i]);
            self.max[i] = self.max[i].max(p[i]);
        }
        self.placed += 1;
    }

    fn put_id(&mut self, p: [i32; 3], id: u16) {
        if self.snap.contains(p) {
            self.snap.set_id(p, id);
            self.touch(p);
        }
    }

    /// Azar estable por posición, de 0 a 99.
    fn noise(&self, p: [i32; 3]) -> u32 {
        (hash3(p, self.salt) % 100) as u32
    }

    pub fn role(&mut self, p: [i32; 3], role: Role) {
        let id = match role {
            Role::Main => {
                let alt = match self.pattern {
                    Pattern::Solid => false,
                    Pattern::StripesY(n) => p[1].div_euclid(n.max(1)) % 2 != 0,
                    Pattern::StripesX(n) => (p[0] + p[2]).div_euclid(n.max(1)) % 2 != 0,
                    Pattern::Checker => (p[0] + p[1] + p[2]).rem_euclid(2) != 0,
                    Pattern::Noise(pct) => self.noise(p) < pct,
                };
                self.ids[usize::from(alt)]
            }
            Role::Alt => self.ids[1],
            Role::Accent => self.ids[2],
            Role::Light => self.ids[3],
            Role::Glass => self.ids[4],
        };
        self.put_id(p, id);
    }

    pub fn named(&mut self, p: [i32; 3], name: &str) {
        let id = self.snap.id_of(name);
        self.put_id(p, id);
    }

    /// Quita el bloque (cuenta para la caja: es parte de la forma).
    fn carve(&mut self, p: [i32; 3]) {
        if self.snap.contains(p) {
            self.snap.set_id(p, 0);
            self.touch(p);
        }
    }

    /// Centro y medio lado de lo construido.
    pub fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        if self.placed == 0 {
            return None;
        }
        let mut center = [0.0; 3];
        let mut half = [0.0; 3];
        for i in 0..3 {
            let (lo, hi) = (f64::from(self.min[i]), f64::from(self.max[i]) + 1.0);
            center[i] = (lo + hi) / 2.0;
            half[i] = (hi - lo) / 2.0;
        }
        Some((center, half))
    }

    pub fn placed(&self) -> u32 {
        self.placed
    }

    fn ellipsoid(&mut self, c: [i32; 3], r: [f64; 3], hollow: bool, role: Role) {
        let n = [r[0].ceil() as i32, r[1].ceil() as i32, r[2].ceil() as i32];
        for dx in -n[0]..=n[0] {
            for dy in -n[1]..=n[1] {
                for dz in -n[2]..=n[2] {
                    let e = (f64::from(dx) / r[0]).powi(2) + (f64::from(dy) / r[1]).powi(2) + (f64::from(dz) / r[2]).powi(2);
                    let inner = (f64::from(dx) / (r[0] - 1.0).max(0.1)).powi(2)
                        + (f64::from(dy) / (r[1] - 1.0).max(0.1)).powi(2)
                        + (f64::from(dz) / (r[2] - 1.0).max(0.1)).powi(2);
                    if e <= 1.05 && (!hollow || inner > 1.0) {
                        self.role([c[0] + dx, c[1] + dy, c[2] + dz], role);
                    }
                }
            }
        }
    }

    fn sphere(&mut self, c: [i32; 3], r: f64, hollow: bool, role: Role) {
        self.ellipsoid(c, [r, r, r], hollow, role);
    }

    fn sphere_named(&mut self, c: [i32; 3], r: f64, name: &str) {
        let n = r.ceil() as i32;
        let id = self.snap.id_of(name);
        for dx in -n..=n {
            for dy in -n..=n {
                for dz in -n..=n {
                    if f64::from(dx * dx + dy * dy + dz * dz) <= r * r + 0.3 {
                        self.put_id([c[0] + dx, c[1] + dy, c[2] + dz], id);
                    }
                }
            }
        }
    }

    /// Caja llena, con las esquinas incluidas.
    fn fill(&mut self, a: [i32; 3], b: [i32; 3], role: Role) {
        for x in a[0].min(b[0])..=a[0].max(b[0]) {
            for y in a[1].min(b[1])..=a[1].max(b[1]) {
                for z in a[2].min(b[2])..=a[2].max(b[2]) {
                    self.role([x, y, z], role);
                }
            }
        }
    }

    /// Solo las aristas de la caja.
    fn frame(&mut self, a: [i32; 3], b: [i32; 3], role: Role) {
        for x in a[0]..=b[0] {
            for y in a[1]..=b[1] {
                for z in a[2]..=b[2] {
                    let on = [x == a[0] || x == b[0], y == a[1] || y == b[1], z == a[2] || z == b[2]];
                    if on.iter().filter(|v| **v).count() >= 2 {
                        self.role([x, y, z], role);
                    }
                }
            }
        }
    }

    /// Disco horizontal lleno.
    fn disc(&mut self, c: [i32; 3], r: f64, role: Role) {
        let n = r.ceil() as i32;
        for dx in -n..=n {
            for dz in -n..=n {
                if f64::from(dx * dx + dz * dz) <= r * r + 0.3 {
                    self.role([c[0] + dx, c[1], c[2] + dz], role);
                }
            }
        }
    }

    /// Circunferencia horizontal.
    fn ring(&mut self, c: [i32; 3], r: f64, role: Role) {
        let n = r.ceil() as i32 + 1;
        for dx in -n..=n {
            for dz in -n..=n {
                let d = f64::from(dx * dx + dz * dz).sqrt();
                if d <= r + 0.4 && d > r - 0.7 {
                    self.role([c[0] + dx, c[1], c[2] + dz], role);
                }
            }
        }
    }

    fn column(&mut self, x: i32, z: i32, y0: i32, y1: i32, role: Role) {
        for y in y0.min(y1)..=y0.max(y1) {
            self.role([x, y, z], role);
        }
    }

    fn line(&mut self, a: [i32; 3], b: [i32; 3], role: Role) {
        let n = (0..3).map(|i| (b[i] - a[i]).abs()).max().unwrap_or(0).max(1);
        for t in 0..=n {
            let k = f64::from(t) / f64::from(n);
            let p = [0, 1, 2].map(|i| round(f64::from(a[i]) + f64::from(b[i] - a[i]) * k));
            self.role(p, role);
        }
    }

    /// Rosquilla de radio `big` y grosor `small`, alrededor del eje `axis` (0 x, 1 y, 2 z).
    fn torus(&mut self, c: [i32; 3], big: f64, small: f64, axis: usize, role: Role) {
        let n = (big + small).ceil() as i32 + 1;
        for dx in -n..=n {
            for dy in -n..=n {
                for dz in -n..=n {
                    let d = [f64::from(dx), f64::from(dy), f64::from(dz)];
                    let (along, a, b) = match axis {
                        0 => (d[0], d[1], d[2]),
                        1 => (d[1], d[0], d[2]),
                        _ => (d[2], d[0], d[1]),
                    };
                    let q = (a * a + b * b).sqrt() - big;
                    if q * q + along * along <= small * small {
                        self.role([c[0] + dx, c[1] + dy, c[2] + dz], role);
                    }
                }
            }
        }
    }
}

/// Las formas del catálogo. El orden es el número en el Registro: solo se añade al final.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    CasaInvertida,
    CasaFlotante,
    Torre,
    TorreInvertida,
    Faro,
    Molino,
    Piramide,
    PiramideInvertida,
    Puente,
    EscaleraCielo,
    Caracol,
    PuertaSolitaria,
    Portal,
    Arco,
    Pozo,
    Columnas,
    Muralla,
    Cupula,
    Jaula,
    Biblioteca,
    EsferaHueca,
    Planeta,
    CuboHueco,
    Rubik,
    Diamante,
    Halo,
    AnilloVertical,
    Adn,
    RelojArena,
    Helado,
    Cruz,
    Ajedrez,
    Galaxia,
    Ola,
    CadenaCubos,
    Obelisco,
    Estrella,
    ArbolEspejo,
    IslaArbol,
    Seta,
    Nube,
    AguaArriba,
    Flor,
    Iceberg,
    Meteorito,
    Crater,
    PixelEspada,
    PixelCorazon,
    PixelLlave,
    PixelOjo,
    PixelCreeper,
    PixelCalavera,
    PixelLuna,
    PixelFlecha,
    PixelPregunta,
    PixelPico,
}

/// Datos fijos de una forma.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub name: &'static str,
    pub rarity: Rarity,
    pub icon: &'static str,
    /// Altura sobre el suelo a la que flota su base (mínima y máxima). `(0, 0)`: está en el suelo.
    pub altitude: (i32, i32),
    /// Altura máxima que ocupa.
    pub height: i32,
    /// Medio lado aproximado, para separarla de las demás.
    pub size: i32,
}

const fn info(name: &'static str, rarity: Rarity, icon: &'static str, altitude: (i32, i32), height: i32, size: i32) -> Info {
    Info { name, rarity, icon, altitude, height, size }
}

const SWORD: [&str; 15] = [
    "...o...", "..ooo..", "..ooo..", "..ooo..", "..ooo..", "..ooo..", "..ooo..", "..ooo..", "..ooo..", "*******",
    ".*****.", "...#...", "...#...", "...#...", "..+++..",
];
const HEART: [&str; 8] =
    [".##...##.", "#oo#.####", "#o#######", "#########", ".#######.", "..#####..", "...###...", "....#...."];
const KEY: [&str; 13] = [
    ".###.", "#...#", "#.+.#", "#...#", ".###.", "..#..", "..#..", "..#..", "..#..", "..##.", "..#..", "..##.", "..#..",
];
const EYE: [&str; 7] = [
    "...#######...",
    ".##ooooooo##.",
    "#ooo*****ooo#",
    "#oo**+++**oo#",
    "#ooo*****ooo#",
    ".##ooooooo##.",
    "...#######...",
];
const CREEPER: [&str; 8] =
    ["########", "########", "#**##**#", "#**##**#", "###**###", "##****##", "##****##", "##*##*##"];
const SKULL: [&str; 9] = [
    ".#######.",
    "#########",
    "#**###**#",
    "#**###**#",
    "####*####",
    "#########",
    ".#*#*#*#.",
    ".#######.",
    "..#.#.#..",
];
const MOON: [&str; 9] =
    ["..####..", ".###....", "###.....", "###.....", "###.....", "###.....", ".###...#", "..#####.", "...###.."];
const ARROW: [&str; 11] = [
    "...#...", "..###..", ".#####.", "#######", "..ooo..", "..ooo..", "..ooo..", "..ooo..", "..ooo..", "..ooo..",
    "..ooo..",
];
const QUESTION: [&str; 10] =
    [".####.", "##..##", "##..##", "....##", "...##.", "..##..", "..##..", "......", "..++..", "..++.."];
const PICKAXE: [&str; 9] = [
    "..#####....",
    ".##ooooo#..",
    "....#ooo##.",
    ".....*#oo#.",
    "....*..#o#.",
    "...*...#o#.",
    "..*.....#..",
    ".*.........",
    "*..........",
];

impl Shape {
    pub const ALL: [Shape; 56] = [
        Shape::CasaInvertida,
        Shape::CasaFlotante,
        Shape::Torre,
        Shape::TorreInvertida,
        Shape::Faro,
        Shape::Molino,
        Shape::Piramide,
        Shape::PiramideInvertida,
        Shape::Puente,
        Shape::EscaleraCielo,
        Shape::Caracol,
        Shape::PuertaSolitaria,
        Shape::Portal,
        Shape::Arco,
        Shape::Pozo,
        Shape::Columnas,
        Shape::Muralla,
        Shape::Cupula,
        Shape::Jaula,
        Shape::Biblioteca,
        Shape::EsferaHueca,
        Shape::Planeta,
        Shape::CuboHueco,
        Shape::Rubik,
        Shape::Diamante,
        Shape::Halo,
        Shape::AnilloVertical,
        Shape::Adn,
        Shape::RelojArena,
        Shape::Helado,
        Shape::Cruz,
        Shape::Ajedrez,
        Shape::Galaxia,
        Shape::Ola,
        Shape::CadenaCubos,
        Shape::Obelisco,
        Shape::Estrella,
        Shape::ArbolEspejo,
        Shape::IslaArbol,
        Shape::Seta,
        Shape::Nube,
        Shape::AguaArriba,
        Shape::Flor,
        Shape::Iceberg,
        Shape::Meteorito,
        Shape::Crater,
        Shape::PixelEspada,
        Shape::PixelCorazon,
        Shape::PixelLlave,
        Shape::PixelOjo,
        Shape::PixelCreeper,
        Shape::PixelCalavera,
        Shape::PixelLuna,
        Shape::PixelFlecha,
        Shape::PixelPregunta,
        Shape::PixelPico,
    ];

    pub fn info(self) -> Info {
        use Rarity::{Common as C, Epic as E, Rare as R};
        match self {
            Shape::CasaInvertida => info("La Casa Invertida", R, "minecraft:oak_door", (12, 24), 12, 6),
            Shape::CasaFlotante => info("La casa que se fue volando", C, "minecraft:oak_planks", (8, 18), 18, 7),
            Shape::Torre => info("La torre sin suelo", C, "minecraft:stone_bricks", (6, 14), 18, 5),
            Shape::TorreInvertida => info("La torre del revés", C, "minecraft:cracked_stone_bricks", (10, 18), 18, 5),
            Shape::Faro => info("El faro de las nubes", C, "minecraft:sea_lantern", (6, 12), 23, 4),
            Shape::Molino => info("El molino de viento quieto", C, "minecraft:white_wool", (6, 12), 20, 8),
            Shape::Piramide => info("La pirámide suspendida", C, "minecraft:sandstone", (8, 18), 9, 8),
            Shape::PiramideInvertida => info("La pirámide invertida", R, "minecraft:chiseled_sandstone", (8, 18), 9, 8),
            Shape::Puente => info("El puente a ninguna parte", C, "minecraft:stone_brick_wall", (8, 16), 11, 11),
            Shape::EscaleraCielo => info("La escalera al cielo", C, "minecraft:quartz_stairs", (5, 10), 24, 12),
            Shape::Caracol => info("La escalera de caracol", C, "minecraft:spruce_stairs", (5, 10), 22, 4),
            Shape::PuertaSolitaria => info("La puerta sin casa", C, "minecraft:spruce_door", (6, 14), 11, 4),
            Shape::Portal => info("El portal apagado", R, "minecraft:obsidian", (6, 14), 8, 4),
            Shape::Arco => info("El arco del triunfo de nadie", C, "minecraft:chiseled_stone_bricks", (6, 12), 13, 7),
            Shape::Pozo => info("El pozo que flota", C, "minecraft:water_bucket", (8, 16), 9, 4),
            Shape::Columnas => info("Las columnas rotas", C, "minecraft:quartz_pillar", (6, 14), 14, 7),
            Shape::Muralla => info("La muralla que no protege nada", C, "minecraft:cobblestone_wall", (6, 12), 10, 12),
            Shape::Cupula => info("La cúpula de cristal", C, "minecraft:glass", (8, 16), 9, 8),
            Shape::Jaula => info("La jaula de luz", C, "minecraft:iron_bars", (8, 18), 10, 5),
            Shape::Biblioteca => info("La biblioteca flotante", R, "minecraft:bookshelf", (8, 16), 11, 5),
            Shape::EsferaHueca => info("La esfera hueca", C, "minecraft:slime_ball", (10, 20), 13, 7),
            Shape::Planeta => info("El planeta anillado", R, "minecraft:magma_cream", (12, 22), 12, 10),
            Shape::CuboHueco => info("El cubo de aristas", C, "minecraft:scaffolding", (8, 18), 11, 6),
            Shape::Rubik => info("El cubo de colores", R, "minecraft:lime_concrete", (8, 18), 9, 5),
            Shape::Diamante => info("El octaedro", C, "minecraft:diamond", (10, 20), 13, 7),
            Shape::Halo => info("El halo", C, "minecraft:gold_nugget", (10, 22), 4, 9),
            Shape::AnilloVertical => info("El aro vertical", C, "minecraft:iron_nugget", (5, 12), 17, 9),
            Shape::Adn => info("La doble hélice", R, "minecraft:string", (5, 10), 23, 4),
            Shape::RelojArena => info("El reloj de arena", R, "minecraft:sand", (8, 16), 14, 6),
            Shape::Helado => info("El helado gigante", R, "minecraft:snowball", (6, 12), 22, 4),
            Shape::Cruz => info("La cruz de tres ejes", C, "minecraft:end_rod", (8, 18), 13, 7),
            Shape::Ajedrez => info("El tablero suspendido", C, "minecraft:white_concrete", (8, 16), 7, 10),
            Shape::Galaxia => info("La galaxia plana", R, "minecraft:amethyst_shard", (12, 24), 4, 11),
            Shape::Ola => info("La ola congelada", C, "minecraft:blue_ice", (6, 12), 10, 10),
            Shape::CadenaCubos => info("Los cubos en fila", C, "minecraft:lapis_block", (5, 10), 24, 9),
            Shape::Obelisco => info("El monolito", C, "minecraft:polished_blackstone", (5, 12), 19, 3),
            Shape::Estrella => info("La estrella de seis puntas", C, "minecraft:glowstone_dust", (10, 20), 15, 8),
            Shape::ArbolEspejo => info("El árbol espejo", C, "minecraft:oak_sapling", (3, 6), 18, 5),
            Shape::IslaArbol => info("La isla con su árbol", C, "minecraft:grass_block", (8, 18), 18, 7),
            Shape::Seta => info("La seta colosal", C, "minecraft:red_mushroom", (5, 12), 15, 7),
            Shape::Nube => info("La nube sólida", C, "minecraft:white_wool", (12, 22), 13, 8),
            Shape::AguaArriba => info("Agua que cae hacia arriba", C, "minecraft:soul_sand", (0, 0), 12, 3),
            Shape::Flor => info("La flor gigante", C, "minecraft:sunflower", (5, 10), 18, 6),
            Shape::Iceberg => info("El iceberg volador", C, "minecraft:packed_ice", (8, 18), 13, 8),
            Shape::Meteorito => info("El meteorito detenido", E, "minecraft:fire_charge", (8, 14), 22, 10),
            Shape::Crater => info("El Cráter Sonriente", R, "minecraft:carved_pumpkin", (0, 0), 6, 12),
            Shape::PixelEspada => info("La espada del cielo", C, "minecraft:iron_sword", (6, 14), 15, 5),
            Shape::PixelCorazon => info("El corazón enorme", C, "minecraft:red_dye", (8, 16), 8, 6),
            Shape::PixelLlave => info("La llave de nada", C, "minecraft:tripwire_hook", (6, 14), 13, 4),
            Shape::PixelOjo => info("El ojo que todo lo ve", E, "minecraft:ender_eye", (10, 18), 7, 8),
            Shape::PixelCreeper => info("La cara del creeper", C, "minecraft:creeper_head", (8, 16), 8, 5),
            Shape::PixelCalavera => info("La calavera pintada", C, "minecraft:skeleton_skull", (8, 16), 9, 6),
            Shape::PixelLuna => info("La luna de bloques", C, "minecraft:end_stone", (12, 22), 9, 5),
            Shape::PixelFlecha => info("La flecha que señala", C, "minecraft:arrow", (8, 16), 11, 5),
            Shape::PixelPregunta => info("La gran pregunta", R, "minecraft:writable_book", (8, 16), 10, 4),
            Shape::PixelPico => info("El pico colosal", C, "minecraft:iron_pickaxe", (8, 16), 9, 7),
        }
    }

    pub fn on_ground(self) -> bool {
        self.info().altitude == (0, 0)
    }

    /// Construye la forma con su punto más bajo en `(x, y, z)` (o con el suelo en `y`, si va en el
    /// suelo). Devuelve el centro y el medio lado de la caja que ocupa.
    pub fn build(self, snap: &mut Snapshot, at: [i32; 3], bed: [i32; 3], rng: &mut Rng) -> Option<([f64; 3], [f64; 3])> {
        let palette = Palette::random(rng);
        let mut b = Builder::new(snap, &palette, Pattern::random(rng), rng.next_u64());
        let [x, y, z] = at;
        // Las formas planas se giran al azar: `o` cambia el eje largo entre x y z.
        let swap = rng.chance(0.5);
        let o = move |u: i32, v: i32, w: i32| if swap { [x + w, y + v, z + u] } else { [x + u, y + v, z + w] };
        match self {
            Shape::CasaInvertida => house(&mut b, at, rng.range(2, 5), false),
            Shape::CasaFlotante => {
                let hs = rng.range(2, 4);
                island(&mut b, [x, y + hs + 2, z], hs + 2);
                house(&mut b, [x, y + hs + 3, z], hs, true);
            }
            Shape::Torre => tower(&mut b, at, rng.range(3, 5), rng.range(10, 17), true),
            Shape::TorreInvertida => tower(&mut b, at, rng.range(3, 5), rng.range(10, 17), false),
            Shape::Faro => {
                b.pattern = Pattern::StripesY(rng.range(2, 4));
                let h = rng.range(12, 18);
                for i in 0..h {
                    b.disc([x, y + i, z], 2.0, Role::Main);
                }
                b.disc([x, y + h, z], 3.2, Role::Accent);
                for i in 1..=2 {
                    b.ring([x, y + h + i, z], 2.0, Role::Glass);
                    b.role([x, y + h + i, z], Role::Light);
                }
                b.disc([x, y + h + 3, z], 2.2, Role::Alt);
                b.role([x, y + h + 4, z], Role::Accent);
            }
            Shape::Molino => {
                let h = rng.range(9, 12);
                for i in 0..h {
                    b.ring([x, y + i, z], 2.0, Role::Main);
                }
                b.disc([x, y + h, z], 2.4, Role::Alt);
                b.disc([x, y + h + 1, z], 1.2, Role::Alt);
                // Las aspas, en un plano delante de la torre.
                let (hub, len) = (h - 2, rng.range(5, 7));
                b.role(o(0, hub, 3), Role::Light);
                for (du, dv) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    for i in 1..=len {
                        b.role(o(du * i, hub + dv * i, 3), Role::Accent);
                        if i >= 2 {
                            // La vela, a un lado del mástil.
                            b.role(o(du * i - dv, hub + dv * i + du, 3), Role::Alt);
                        }
                    }
                }
            }
            Shape::Piramide => pyramid(&mut b, at, rng.range(4, 8), true),
            Shape::PiramideInvertida => pyramid(&mut b, at, rng.range(4, 8), false),
            Shape::Puente => {
                let half = rng.range(7, 11);
                for t in -half..=half {
                    let k = f64::from(t) / f64::from(half);
                    let h = 3 + round((1.0 - k * k) * 4.0);
                    for w in -1..=1 {
                        b.role(o(t, h, w), Role::Main);
                    }
                    if t % 2 == 0 {
                        b.role(o(t, h + 1, -1), Role::Accent);
                        b.role(o(t, h + 1, 1), Role::Accent);
                    }
                    if t.abs() == half || t == 0 {
                        b.role(o(t, h + 2, -1), Role::Light);
                        b.role(o(t, h + 2, 1), Role::Light);
                    }
                }
                for t in [-half, half] {
                    for v in 0..3 {
                        b.role(o(t, v, 0), Role::Accent);
                    }
                }
            }
            Shape::EscaleraCielo => {
                let n = rng.range(14, 23);
                for i in 0..n {
                    for w in -1..=1 {
                        b.role(o(i - n / 2, i, w), Role::Main);
                    }
                    if i % 3 == 0 {
                        b.role(o(i - n / 2, i + 1, -1), Role::Accent);
                        b.role(o(i - n / 2, i + 1, 1), Role::Accent);
                    }
                }
                b.role(o(n - 1 - n / 2, n, 0), Role::Light);
            }
            Shape::Caracol => {
                let h = rng.range(14, 21);
                b.column(x, z, y, y + h, Role::Accent);
                for i in 0..h {
                    let a = f64::from(i) * 0.6;
                    for rr in 1..=3 {
                        let (dx, dz) = (round(a.cos() * f64::from(rr)), round(a.sin() * f64::from(rr)));
                        b.role([x + dx, y + i, z + dz], Role::Main);
                    }
                    if i % 5 == 0 {
                        b.role([x + round(a.cos() * 3.0), y + i + 1, z + round(a.sin() * 3.0)], Role::Light);
                    }
                }
                b.role([x, y + h + 1, z], Role::Light);
            }
            Shape::PuertaSolitaria => {
                let h = rng.range(7, 10);
                for v in 0..=h {
                    b.role(o(-3, v, 0), Role::Accent);
                    b.role(o(3, v, 0), Role::Accent);
                    for u in -2..=2 {
                        b.role(o(u, v, 0), Role::Main);
                    }
                }
                for u in -3..=3 {
                    b.role(o(u, h + 1, 0), Role::Accent);
                }
                b.role(o(1, h / 2, 0), Role::Light);
            }
            Shape::Portal => {
                for u in -2..=2 {
                    for v in 0..=6 {
                        let p = o(u, v, 0);
                        if u.abs() == 2 || v == 0 || v == 6 {
                            let name = if b.noise(p) < 20 { "minecraft:crying_obsidian" } else { "minecraft:obsidian" };
                            b.named(p, name);
                        } else {
                            b.named(p, "minecraft:purple_stained_glass");
                        }
                    }
                }
                // Trozos sueltos alrededor.
                for _ in 0..4 {
                    b.named(o(rng.range(-3, 4), rng.range(0, 8), rng.range(-1, 2)), "minecraft:obsidian");
                }
            }
            Shape::Arco => {
                for side in [-4, 4] {
                    for du in -1..=1 {
                        for w in -1..=1 {
                            for v in 0..9 {
                                b.role(o(side + du, v, w), Role::Main);
                            }
                        }
                    }
                }
                for u in -5..=5 {
                    for w in -1..=1 {
                        b.role(o(u, 9, w), Role::Main);
                        b.role(o(u, 10, w), Role::Main);
                    }
                }
                for u in -6..=6 {
                    for w in -1..=1 {
                        b.role(o(u, 11, w), Role::Accent);
                    }
                }
                for u in [-2, 2] {
                    for w in -1..=1 {
                        b.role(o(u, 8, w), Role::Accent);
                    }
                }
                b.role(o(0, 9, -1), Role::Light);
                b.role(o(0, 9, 1), Role::Light);
            }
            Shape::Pozo => {
                b.disc([x, y, z], 2.6, Role::Main);
                for v in 1..=2 {
                    b.ring([x, y + v, z], 2.5, Role::Main);
                }
                for dx in -1..=1 {
                    for dz in -1..=1 {
                        b.named([x + dx, y + 1, z + dz], "minecraft:water");
                    }
                }
                for side in [-2, 2] {
                    b.column(x + side, z, y + 3, y + 5, Role::Accent);
                }
                b.disc([x, y + 6, z], 3.0, Role::Alt);
                b.disc([x, y + 7, z], 1.5, Role::Alt);
                b.role([x, y + 5, z], Role::Light);
            }
            Shape::Columnas => {
                let n = rng.range(6, 9);
                b.ring([x, y, z], 5.0, Role::Main);
                for i in 0..n {
                    let a = f64::from(i) / f64::from(n) * std::f64::consts::TAU;
                    let (px, pz) = (x + round(a.cos() * 5.0), z + round(a.sin() * 5.0));
                    let h = rng.range(4, 11);
                    b.column(px, pz, y + 1, y + h, Role::Accent);
                    if rng.chance(0.5) {
                        b.role([px, y + h + 1, pz], Role::Main);
                    } else {
                        // Rota: un trozo sigue flotando encima.
                        b.role([px, y + h + 3, pz], Role::Accent);
                    }
                }
                b.role([x, y + 3, z], Role::Light);
            }
            Shape::Muralla => {
                let half = rng.range(7, 11);
                for u in -half..=half {
                    for w in 0..=1 {
                        for v in 0..=5 {
                            if u.abs() <= 1 && v <= 3 {
                                continue;
                            }
                            b.role(o(u, v, w), Role::Main);
                        }
                        if u.rem_euclid(2) == 0 {
                            b.role(o(u, 6, w), Role::Main);
                        }
                    }
                    if u.rem_euclid(4) == 2 {
                        b.role(o(u, 7, 0), Role::Light);
                    }
                }
                for u in -1..=1 {
                    b.role(o(u, 4, 0), Role::Accent);
                    b.role(o(u, 4, 1), Role::Accent);
                }
                for end in [-half - 2, half + 2] {
                    for du in -1..=1 {
                        for w in -1..=2 {
                            for v in 0..=8 {
                                b.role(o(end + du, v, w), Role::Accent);
                            }
                        }
                    }
                    b.role(o(end, 9, 0), Role::Light);
                }
            }
            Shape::Cupula => {
                let r = rng.range(5, 8);
                b.disc([x, y, z], f64::from(r), Role::Main);
                for dx in -r..=r {
                    for dy in 1..=r {
                        for dz in -r..=r {
                            let d = f64::from(dx * dx + dy * dy + dz * dz).sqrt();
                            if d <= f64::from(r) + 0.3 && d > f64::from(r) - 0.8 {
                                let rib = dx == 0 || dz == 0 || dx.abs() == dz.abs();
                                b.role([x + dx, y + dy, z + dz], if rib { Role::Accent } else { Role::Glass });
                            }
                        }
                    }
                }
                b.role([x, y + 1, z], Role::Accent);
                b.role([x, y + 2, z], Role::Light);
            }
            Shape::Jaula => {
                let s = rng.range(3, 5);
                let (lo, hi) = ([x - s, y, z - s], [x + s, y + 2 * s, z + s]);
                b.fill([x - s, y, z - s], [x + s, y, z + s], Role::Main);
                b.fill([x - s, y + 2 * s, z - s], [x + s, y + 2 * s, z + s], Role::Main);
                b.frame(lo, hi, Role::Accent);
                let bars = rng.chance(0.5);
                for u in -s + 1..s {
                    if u.rem_euclid(2) != 0 {
                        continue;
                    }
                    for v in 1..2 * s {
                        for p in [[x + u, y + v, z - s], [x + u, y + v, z + s], [x - s, y + v, z + u], [x + s, y + v, z + u]] {
                            if bars {
                                b.named(p, "minecraft:iron_bars");
                            } else {
                                b.role(p, Role::Alt);
                            }
                        }
                    }
                }
                b.role([x, y + s, z], Role::Light);
            }
            Shape::Biblioteca => {
                for floor in 0..3 {
                    let v = floor * 3;
                    for u in -3..=3 {
                        for w in -2..=2 {
                            b.role(o(u, v, w), Role::Main);
                            let edge = u.abs() == 3 || w.abs() == 2;
                            let corner = u.abs() == 3 && w.abs() == 2;
                            if corner {
                                b.role(o(u, v + 1, w), Role::Accent);
                                b.role(o(u, v + 2, w), Role::Light);
                            } else if edge && u != 0 && w != 0 {
                                b.named(o(u, v + 1, w), "minecraft:bookshelf");
                                b.named(o(u, v + 2, w), "minecraft:bookshelf");
                            }
                        }
                    }
                }
                for u in -3..=3 {
                    for w in -2..=2 {
                        b.role(o(u, 9, w), Role::Alt);
                    }
                }
            }
            Shape::EsferaHueca => {
                let r = rng.range(4, 7);
                let c = [x, y + r, z];
                for dx in -r..=r {
                    for dy in -r..=r {
                        for dz in -r..=r {
                            let d = f64::from(dx * dx + dy * dy + dz * dz).sqrt();
                            let p = [c[0] + dx, c[1] + dy, c[2] + dz];
                            // Agujeros por los que se ve el núcleo.
                            if d <= f64::from(r) + 0.3 && d > f64::from(r) - 0.8 && hash3(p, b.salt ^ 7) % 100 >= 18 {
                                b.role(p, Role::Main);
                            }
                        }
                    }
                }
                b.sphere(c, 1.2, false, Role::Light);
            }
            Shape::Planeta => {
                let r = rng.range(3, 6);
                let c = [x, y + r, z];
                b.sphere(c, f64::from(r), false, Role::Main);
                let tilt = 0.15 + rng.unit() * 0.3;
                let outer = r + 4;
                for dx in -outer..=outer {
                    for dz in -outer..=outer {
                        let d = f64::from(dx * dx + dz * dz).sqrt();
                        if d >= f64::from(r) + 1.5 && d <= f64::from(r) + 3.6 {
                            b.role([c[0] + dx, c[1] + round(f64::from(dx) * tilt), c[2] + dz], Role::Alt);
                        }
                    }
                }
            }
            Shape::CuboHueco => {
                let s = rng.range(3, 6);
                let c = [x, y + s, z];
                b.frame([c[0] - s, c[1] - s, c[2] - s], [c[0] + s, c[1] + s, c[2] + s], Role::Accent);
                if s >= 4 {
                    b.frame([c[0] - s + 2, c[1] - s + 2, c[2] - s + 2], [c[0] + s - 2, c[1] + s - 2, c[2] + s - 2], Role::Alt);
                }
                for dx in [-s, s] {
                    for dy in [-s, s] {
                        for dz in [-s, s] {
                            b.role([c[0] + dx, c[1] + dy, c[2] + dz], Role::Light);
                        }
                    }
                }
                b.role(c, Role::Light);
            }
            Shape::Rubik => {
                const STICKERS: [&str; 6] = [
                    "minecraft:white_concrete",
                    "minecraft:yellow_concrete",
                    "minecraft:red_concrete",
                    "minecraft:orange_concrete",
                    "minecraft:blue_concrete",
                    "minecraft:lime_concrete",
                ];
                let salt = b.salt;
                for u in 0..8 {
                    for v in 0..8 {
                        for w in 0..8 {
                            let face = [u == 0, u == 7, v == 0, v == 7, w == 0, w == 7];
                            let Some(f) = face.iter().position(|on| *on) else { continue };
                            let gap = |n: i32| n == 2 || n == 5;
                            let p = [x - 4 + u, y + v, z - 4 + w];
                            if face.iter().filter(|on| **on).count() > 1 || gap(u) || gap(v) || gap(w) {
                                b.named(p, "minecraft:black_concrete");
                            } else {
                                // Cada cara tiene 3×3 pegatinas de 2×2 bloques.
                                let cell = [u / 3, v / 3, w / 3];
                                let sticker = hash3(cell, salt ^ f as u64) % 6;
                                b.named(p, STICKERS[sticker as usize]);
                            }
                        }
                    }
                }
            }
            Shape::Diamante => {
                let r = rng.range(4, 7);
                let c = [x, y + r, z];
                let glass = rng.chance(0.5);
                for dx in -r..=r {
                    for dy in -r..=r {
                        for dz in -r..=r {
                            let m = dx.abs() + dy.abs() + dz.abs();
                            if m == r || (!glass && m < r) {
                                b.role([c[0] + dx, c[1] + dy, c[2] + dz], if glass { Role::Glass } else { Role::Main });
                            }
                        }
                    }
                }
                b.sphere(c, 1.0, false, Role::Light);
            }
            Shape::Halo => {
                let role = if rng.chance(0.35) { Role::Light } else { Role::Main };
                b.torus([x, y + 1, z], f64::from(rng.range(5, 8)), 1.2, 1, role);
            }
            Shape::AnilloVertical => {
                let big = rng.range(5, 8);
                b.torus([x, y + big + 1, z], f64::from(big), 1.2, if swap { 0 } else { 2 }, Role::Main);
                b.role([x, y + big + 1, z], Role::Light);
            }
            Shape::Adn => {
                b.pattern = Pattern::Solid;
                let h = rng.range(16, 23);
                for i in 0..h {
                    let a = f64::from(i) * 0.45;
                    let (dx, dz) = (round(a.cos() * 3.0), round(a.sin() * 3.0));
                    let (p1, p2) = ([x + dx, y + i, z + dz], [x - dx, y + i, z - dz]);
                    if i % 3 == 0 {
                        b.line(p1, p2, Role::Accent);
                    }
                    b.role(p1, Role::Main);
                    b.role(p2, Role::Alt);
                    b.role([p1[0], p1[1] + 1, p1[2]], Role::Main);
                    b.role([p2[0], p2[1] + 1, p2[2]], Role::Alt);
                }
            }
            Shape::RelojArena => {
                let (r, h) = (4.0, 6);
                let c = [x, y + h, z];
                for dy in -h..=h {
                    let rad = (f64::from(dy.abs()) * r / f64::from(h)).max(0.6);
                    if dy.abs() == h {
                        b.disc([c[0], c[1] + dy, c[2]], r + 0.6, Role::Accent);
                        continue;
                    }
                    b.ring([c[0], c[1] + dy, c[2]], rad, Role::Glass);
                    // Arena: arriba queda poca, abajo se amontona.
                    if (dy <= -h / 2 || dy >= h - 2) && rad > 1.4 {
                        b.disc([c[0], c[1] + dy, c[2]], rad - 1.0, Role::Alt);
                    }
                }
                for (dx, dz) in [(4, 0), (-4, 0), (0, 4), (0, -4)] {
                    b.column(c[0] + dx, c[2] + dz, c[1] - h, c[1] + h, Role::Accent);
                }
                b.role(c, Role::Light);
            }
            Shape::Helado => {
                let h = 7;
                for i in 0..h {
                    let rad = 0.5 + f64::from(i) * 0.42;
                    let n = rad.ceil() as i32;
                    for dx in -n..=n {
                        for dz in -n..=n {
                            if f64::from(dx * dx + dz * dz) <= rad * rad + 0.3 {
                                let name = if (dx + dz + i).rem_euclid(2) == 0 { "minecraft:hay_block" } else { "minecraft:stripped_birch_wood" };
                                b.named([x + dx, y + i, z + dz], name);
                            }
                        }
                    }
                }
                let scoops = rng.range(2, 4);
                let mut top = y + h + 1;
                for _ in 0..scoops {
                    let color = pick(rng, &COLORS);
                    b.sphere_named([x + rng.range(-1, 2), top + 1, z + rng.range(-1, 2)], 2.6, &mc(&format!("{color}_wool")));
                    top += 3;
                }
                b.named([x, top + 1, z], "minecraft:red_concrete");
                b.named([x, top + 2, z], "minecraft:green_concrete");
            }
            Shape::Cruz => {
                let l = rng.range(4, 7);
                let c = [x, y + l, z];
                b.fill([c[0] - l, c[1] - 1, c[2] - 1], [c[0] + l, c[1] + 1, c[2] + 1], Role::Main);
                b.fill([c[0] - 1, c[1] - l, c[2] - 1], [c[0] + 1, c[1] + l, c[2] + 1], Role::Main);
                b.fill([c[0] - 1, c[1] - 1, c[2] - l], [c[0] + 1, c[1] + 1, c[2] + l], Role::Main);
                b.sphere(c, 2.0, false, Role::Light);
            }
            Shape::Ajedrez => {
                b.pattern = Pattern::Solid;
                for u in -1..=16 {
                    for w in -1..=16 {
                        let p = [x - 8 + u, y, z - 8 + w];
                        if u < 0 || w < 0 || u > 15 || w > 15 {
                            b.role(p, Role::Accent);
                        } else if (u / 2 + w / 2) % 2 == 0 {
                            b.role(p, Role::Main);
                        } else {
                            b.role(p, Role::Alt);
                        }
                    }
                }
                // Unas pocas piezas a medio mover.
                for _ in 0..rng.range(5, 9) {
                    let (su, sw) = (rng.range(0, 8) * 2, rng.range(0, 8) * 2);
                    let h = rng.range(2, 5);
                    for du in 0..2 {
                        for dw in 0..2 {
                            b.column(x - 8 + su + du, z - 8 + sw + dw, y + 1, y + h, Role::Accent);
                        }
                    }
                    b.role([x - 8 + su, y + h + 1, z - 8 + sw], Role::Light);
                }
            }
            Shape::Galaxia => {
                let arms = rng.range(2, 4);
                for arm in 0..arms {
                    for t in 0..28 {
                        let rr = 1.5 + f64::from(t) * 0.3;
                        let a = f64::from(t) * 0.28 + f64::from(arm) * std::f64::consts::TAU / f64::from(arms);
                        let p = [x + round(a.cos() * rr), y + 1, z + round(a.sin() * rr)];
                        b.role(p, Role::Main);
                        b.role([p[0] + 1, p[1], p[2]], Role::Main);
                        if t % 5 == 4 {
                            b.role([p[0], p[1] + 1, p[2]], Role::Light);
                        }
                    }
                }
                b.sphere([x, y + 1, z], 1.6, false, Role::Light);
            }
            Shape::Ola => {
                let len = rng.range(14, 21);
                let foam = if rng.chance(0.5) { "minecraft:white_wool" } else { "minecraft:snow_block" };
                for i in 0..len {
                    let h = 4 + round((f64::from(i) * 0.5).sin() * 3.0);
                    for v in 0..=h {
                        // La cresta se riza hacia delante.
                        let curl = i32::from(v > h - 2);
                        for w in 0..=1 {
                            if v == h {
                                b.named(o(i - len / 2, v, w + curl), foam);
                            } else {
                                b.role(o(i - len / 2, v, w + curl), Role::Main);
                            }
                        }
                    }
                }
            }
            Shape::CadenaCubos => {
                const SIZES: [i32; 7] = [3, 3, 2, 2, 1, 1, 1];
                let n = rng.range(5, 8) as usize;
                let mut p = [x, y, z];
                let turn = 0.8 + rng.unit() * 0.6;
                for (i, s) in SIZES.iter().take(n).enumerate() {
                    let role = if i + 1 == n {
                        Role::Light
                    } else if i % 2 == 0 {
                        Role::Main
                    } else {
                        Role::Alt
                    };
                    b.fill(p, [p[0] + s - 1, p[1] + s - 1, p[2] + s - 1], role);
                    let a = i as f64 * turn;
                    let step = f64::from(s + 1);
                    p = [p[0] + round(a.cos() * step), p[1] + s + 1, p[2] + round(a.sin() * step)];
                }
            }
            Shape::Obelisco => {
                b.pattern = Pattern::Noise(12 + rng.below(12));
                let h = rng.range(12, 17);
                b.fill([x - 1, y + 2, z - 1], [x + 1, y + h - 3, z + 1], Role::Main);
                for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                    b.role([x + dx, y + h - 2, z + dz], Role::Main);
                }
                b.role([x, y + h - 1, z], Role::Accent);
                b.role([x, y + h, z], Role::Light);
                // La base se deshace.
                for _ in 0..4 {
                    b.role([x + rng.range(-1, 2), y + rng.range(0, 2), z + rng.range(-1, 2)], Role::Main);
                }
            }
            Shape::Estrella => {
                let l = rng.range(5, 8);
                let c = [x, y + l, z];
                for axis in 0..3 {
                    for sign in [-1, 1] {
                        for i in 0..=l {
                            let t = (l - i) / 3;
                            for a in -t..=t {
                                for bb in -t..=t {
                                    let mut p = c;
                                    p[axis] += sign * i;
                                    p[(axis + 1) % 3] += a;
                                    p[(axis + 2) % 3] += bb;
                                    b.role(p, if i == l { Role::Light } else { Role::Main });
                                }
                            }
                        }
                    }
                }
                b.role(c, Role::Light);
            }
            Shape::ArbolEspejo => {
                let wood = pick(rng, &TREES);
                let cloud = y + rng.range(12, 16);
                let cloud_id = b.snap.id_of("minecraft:white_wool");
                b.ids[1] = cloud_id;
                b.ellipsoid([x, cloud, z], [4.4, 1.6, 3.4], false, Role::Alt);
                let log = log_of(wood);
                let leaves = mc(&format!("{wood}_leaves[persistent=true]"));
                for v in y + 3..cloud - 1 {
                    b.named([x, v, z], &log);
                }
                for dx in -2..=2i32 {
                    for dz in -2..=2i32 {
                        for dy in -2..=1i32 {
                            if dx * dx + dz * dz + dy * dy <= 5 && !(dx == 0 && dz == 0 && dy >= 0) {
                                b.named([x + dx, y + 3 + dy, z + dz], &leaves);
                            }
                        }
                    }
                }
            }
            Shape::IslaArbol => {
                let r = rng.range(4, 7);
                let top = y + r;
                island(&mut b, [x, top, z], r);
                let wood = pick(rng, &TREES);
                let h = rng.range(4, 7);
                let log = log_of(wood);
                for v in 1..=h {
                    b.named([x, top + v, z], &log);
                }
                b.sphere_named([x, top + h + 1, z], 2.5, &mc(&format!("{wood}_leaves[persistent=true]")));
                b.named([x, top + h, z], &log);
                for (dx, dz, flower) in [(2, 1, "minecraft:poppy"), (-2, -1, "minecraft:dandelion"), (1, -2, "minecraft:blue_orchid")] {
                    b.named([x + dx, top + 1, z + dz], flower);
                }
                b.role([x, top - r + 1, z], Role::Light);
            }
            Shape::Seta => {
                let h = rng.range(6, 10);
                let r = f64::from(rng.range(4, 7));
                let vanilla = rng.chance(0.5);
                let cap = if rng.chance(0.5) { "minecraft:red_mushroom_block" } else { "minecraft:brown_mushroom_block" };
                for v in 0..h {
                    b.named([x, y + v, z], "minecraft:mushroom_stem");
                }
                let n = r.ceil() as i32;
                for dx in -n..=n {
                    for dy in 0..=n {
                        for dz in -n..=n {
                            let e = (f64::from(dx) / r).powi(2) + (f64::from(dy) / (r * 0.6)).powi(2) + (f64::from(dz) / r).powi(2);
                            let inner = (f64::from(dx) / (r - 1.0)).powi(2)
                                + (f64::from(dy) / (r * 0.6 - 1.0).max(0.3)).powi(2)
                                + (f64::from(dz) / (r - 1.0)).powi(2);
                            if e <= 1.05 && inner > 1.0 {
                                let p = [x + dx, y + h + dy, z + dz];
                                if !vanilla {
                                    b.role(p, Role::Main);
                                } else if b.noise(p) < 12 {
                                    b.named(p, "minecraft:white_wool");
                                } else {
                                    b.named(p, cap);
                                }
                            }
                        }
                    }
                }
                for i in 0..6 {
                    let a = f64::from(i) / 6.0 * std::f64::consts::TAU;
                    b.role([x + round(a.cos() * (r - 2.0)), y + h, z + round(a.sin() * (r - 2.0))], Role::Light);
                }
            }
            Shape::Nube => {
                let wool = match rng.below(100) {
                    0..=14 => "minecraft:pink_wool",
                    15..=39 => "minecraft:light_gray_wool",
                    _ => "minecraft:white_wool",
                };
                let wool_id = b.snap.id_of(wool);
                b.ids[1] = wool_id;
                let c = [x, y + 9, z];
                for _ in 0..rng.range(3, 5) {
                    let center = [c[0] + rng.range(-3, 4), c[1] + rng.range(-1, 2), c[2] + rng.range(-3, 4)];
                    let radii = [f64::from(rng.range(3, 6)), 1.4 + rng.unit(), f64::from(rng.range(3, 5))];
                    b.ellipsoid(center, radii, false, Role::Alt);
                }
                // Lluvia que no llega a caer.
                for _ in 0..rng.range(8, 13) {
                    let (dx, dz) = (rng.range(-4, 5), rng.range(-3, 4));
                    let len = rng.range(3, 8);
                    for i in 0..len {
                        if i % 2 == 0 {
                            b.named([c[0] + dx, c[1] - 3 - i, c[2] + dz], "minecraft:light_blue_stained_glass");
                        }
                    }
                }
            }
            Shape::AguaArriba => {
                let top = y + rng.range(9, 12);
                b.named([x, y, z], "minecraft:soul_sand");
                for (dx, dz) in [(1, 1), (1, -1), (-1, 1), (-1, -1)] {
                    b.role([x + dx, y, z + dz], Role::Light);
                }
                for v in y + 1..top {
                    b.named([x, v, z], "minecraft:bubble_column[drag=false]");
                    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        b.role([x + dx, v, z + dz], Role::Glass);
                    }
                }
                b.role([x, top, z], Role::Glass);
            }
            Shape::Flor => {
                let h = rng.range(8, 13);
                b.sphere_named([x, y + 1, z], 1.5, "minecraft:rooted_dirt");
                let bend = rng.unit() * 2.0;
                let mut head = [x, y + h, z];
                for v in 1..=h {
                    let dx = round((f64::from(v) / f64::from(h) * std::f64::consts::PI).sin() * bend);
                    head = [x + dx, y + v, z];
                    b.named(head, "minecraft:green_concrete");
                    if v == h / 3 || v == h / 2 {
                        let side = if v == h / 3 { 2 } else { -2 };
                        b.named([x + dx + side, y + v, z], "minecraft:moss_block");
                        b.named([x + dx + side / 2, y + v, z], "minecraft:moss_block");
                        b.named([x + dx + side, y + v, z + 1], "minecraft:moss_block");
                    }
                }
                let petals = rng.range(6, 9);
                for i in 0..petals {
                    let a = f64::from(i) / f64::from(petals) * std::f64::consts::TAU;
                    b.sphere([head[0] + round(a.cos() * 3.0), head[1] + 1, head[2] + round(a.sin() * 3.0)], 1.5, false, Role::Main);
                }
                b.sphere([head[0], head[1] + 1, head[2]], 1.5, false, Role::Light);
            }
            Shape::Iceberg => {
                let r = f64::from(rng.range(5, 8));
                let depth = 9;
                let top = y + depth;
                for d in 0..depth {
                    let rad = r * (1.0 - f64::from(d) / f64::from(depth)).powf(0.8) + 0.4;
                    let n = rad.ceil() as i32;
                    for dx in -n..=n {
                        for dz in -n..=n {
                            let p = [x + dx, top - d, z + dz];
                            let wobble = f64::from(b.noise([dx, d, dz]) % 10) / 10.0 - 0.5;
                            if f64::from(dx * dx + dz * dz).sqrt() <= rad + wobble {
                                let name = match b.noise(p) {
                                    0..=59 => "minecraft:packed_ice",
                                    60..=84 => "minecraft:blue_ice",
                                    _ => "minecraft:ice",
                                };
                                b.named(p, name);
                            }
                        }
                    }
                }
                let n = r as i32 - 1;
                for dx in -n..=n {
                    for dz in -n..=n {
                        let p = [x + dx, top + 1, z + dz];
                        if f64::from(dx * dx + dz * dz).sqrt() <= r - 1.5 && b.noise(p) < 70 {
                            b.named(p, "minecraft:snow_block");
                        }
                    }
                }
                b.named([x, top + 2, z], "minecraft:snow_block");
            }
            Shape::Meteorito => {
                let r = rng.range(3, 5);
                let c = [x, y + r, z];
                for dx in -r..=r {
                    for dy in -r..=r {
                        for dz in -r..=r {
                            if f64::from(dx * dx + dy * dy + dz * dz) <= f64::from(r * r) + 0.3 {
                                let p = [c[0] + dx, c[1] + dy, c[2] + dz];
                                let name = match b.noise(p) {
                                    0..=34 => "minecraft:magma_block",
                                    35..=69 => "minecraft:blackstone",
                                    70..=89 => "minecraft:obsidian",
                                    _ => "minecraft:crying_obsidian",
                                };
                                b.named(p, name);
                            }
                        }
                    }
                }
                // La estela, hacia arriba y hacia atrás.
                let dir = [if rng.chance(0.5) { 1.0 } else { -1.0 }, 1.0, rng.unit() - 0.5];
                for i in 2..=10 {
                    let k = f64::from(i) * 1.2;
                    let p = [c[0] + round(dir[0] * k), c[1] + round(dir[1] * k), c[2] + round(dir[2] * k)];
                    let rad = (f64::from(r) - f64::from(i) * 0.35).max(0.6);
                    let glass = if i < 5 { "minecraft:orange_stained_glass" } else { "minecraft:yellow_stained_glass" };
                    b.sphere_named(p, rad, glass);
                    b.role(p, Role::Light);
                }
            }
            Shape::Crater => {
                for dx in -10..=10i32 {
                    for dz in -10..=10i32 {
                        let r = f64::from(dx * dx + dz * dz).sqrt();
                        if r > 10.0 || (x + dx - bed[0]).abs() <= 3 && (z + dz - bed[2]).abs() <= 3 {
                            continue;
                        }
                        let eye = [(-4, -4), (4, -4)].iter().any(|(ex, ez)| (dx - ex).pow(2) + (dz - ez).pow(2) <= 3);
                        let mouth = (5.0..=8.0).contains(&r) && dz >= 2;
                        let depth = if eye || mouth { 4 } else { 1 };
                        let Some(top) = b.snap.top(x + dx, z + dz) else { continue };
                        for v in top - depth + 1..=top {
                            b.carve([x + dx, v, z + dz]);
                        }
                        // El fondo de los ojos y la boca brilla, para que se lea desde arriba.
                        if eye || mouth {
                            b.role([x + dx, top - depth, z + dz], Role::Light);
                        }
                    }
                }
            }
            Shape::PixelEspada => bitmap(&mut b, &o, &SWORD),
            Shape::PixelCorazon => bitmap(&mut b, &o, &HEART),
            Shape::PixelLlave => bitmap(&mut b, &o, &KEY),
            Shape::PixelOjo => bitmap(&mut b, &o, &EYE),
            Shape::PixelCreeper => bitmap(&mut b, &o, &CREEPER),
            Shape::PixelCalavera => bitmap(&mut b, &o, &SKULL),
            Shape::PixelLuna => bitmap(&mut b, &o, &MOON),
            Shape::PixelFlecha => bitmap(&mut b, &o, &ARROW),
            Shape::PixelPregunta => bitmap(&mut b, &o, &QUESTION),
            Shape::PixelPico => bitmap(&mut b, &o, &PICKAXE),
        }
        b.bounds()
    }
}

/// Un dibujo de píxeles en un plano vertical: `#` principal, `o` alterno, `*` detalle, `+` luz.
fn bitmap(b: &mut Builder<'_>, o: &dyn Fn(i32, i32, i32) -> [i32; 3], rows: &[&str]) {
    b.pattern = Pattern::Solid;
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0) as i32;
    for (r, row) in rows.iter().enumerate() {
        let v = (rows.len() - 1 - r) as i32;
        for (u, ch) in row.chars().enumerate() {
            let role = match ch {
                '#' => Role::Main,
                'o' => Role::Alt,
                '*' => Role::Accent,
                '+' => Role::Light,
                _ => continue,
            };
            b.role(o(u as i32 - width / 2, v, 0), role);
        }
    }
}

/// Una casa de medio lado `hs`: derecha desde `at` hacia arriba, o del revés con el tejado abajo.
fn house(b: &mut Builder<'_>, at: [i32; 3], hs: i32, up: bool) {
    let [x, y, z] = at;
    let total = hs + 7;
    let level = |i: i32| if up { y + i } else { y + total - 1 - i };
    for dx in -hs..=hs {
        for dz in -hs..=hs {
            b.role([x + dx, level(0), z + dz], Role::Main);
            let edge = dx.abs() == hs || dz.abs() == hs;
            let corner = dx.abs() == hs && dz.abs() == hs;
            if !edge {
                continue;
            }
            for i in 1..=4 {
                let window = !corner && (dx == 0 || dz == 0) && i == 2;
                let door = dz == hs && dx == 0 && i <= 2;
                if door {
                    continue;
                }
                let role = if corner {
                    Role::Accent
                } else if window {
                    Role::Glass
                } else {
                    Role::Main
                };
                b.role([x + dx, level(i), z + dz], role);
            }
        }
    }
    for k in 0..=hs + 1 {
        let half = hs + 1 - k;
        for dx in -half..=half {
            for dz in -half..=half {
                b.role([x + dx, level(5 + k), z + dz], Role::Alt);
            }
        }
    }
    b.role([x, level(4), z], Role::Light);
}

/// Un trozo de tierra arrancado: hierba arriba (en `top`), tierra y piedra en punta hacia abajo.
fn island(b: &mut Builder<'_>, top: [i32; 3], r: i32) {
    for d in 0..=r {
        let rad = f64::from(r - d) + 0.4;
        let n = rad.ceil() as i32;
        for dx in -n..=n {
            for dz in -n..=n {
                if f64::from(dx * dx + dz * dz) <= rad * rad {
                    let name = match d {
                        0 => "minecraft:grass_block",
                        1 | 2 => "minecraft:dirt",
                        _ => "minecraft:stone",
                    };
                    b.named([top[0] + dx, top[1] - d, top[2] + dz], name);
                }
            }
        }
    }
}

/// Una torre hueca de radio `r` y `h` pisos de alto, con almenas arriba (o abajo, del revés).
fn tower(b: &mut Builder<'_>, at: [i32; 3], r: i32, h: i32, up: bool) {
    let [x, y, z] = at;
    let level = |i: i32| if up { y + i } else { y + h - i };
    for i in 0..h {
        for dx in -r..=r {
            for dz in -r..=r {
                let d = f64::from(dx * dx + dz * dz).sqrt();
                if d > f64::from(r) + 0.4 || d <= f64::from(r) - 0.7 {
                    continue;
                }
                let window = i % 4 == 2 && (dx == 0 || dz == 0);
                b.role([x + dx, level(i), z + dz], if window { Role::Glass } else { Role::Main });
            }
        }
    }
    b.disc([x, level(h - 1), z], f64::from(r), Role::Alt);
    for dx in -r..=r {
        for dz in -r..=r {
            let d = f64::from(dx * dx + dz * dz).sqrt();
            if d <= f64::from(r) + 0.4 && d > f64::from(r) - 0.7 && (dx + dz).rem_euclid(2) == 0 {
                b.role([x + dx, level(h), z + dz], Role::Accent);
            }
        }
    }
    b.role([x, level(h), z], Role::Light);
}

/// Una pirámide de medio lado `half`, con la punta arriba o abajo.
fn pyramid(b: &mut Builder<'_>, at: [i32; 3], half: i32, up: bool) {
    let [x, y, z] = at;
    for k in 0..=half {
        let side = half - k;
        let v = if up { y + k } else { y + half - k };
        for dx in -side..=side {
            for dz in -side..=side {
                b.role([x + dx, v, z + dz], if side == 0 { Role::Light } else { Role::Main });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> Snapshot {
        Snapshot::new([-40, 0, -40], [80, 96, 80])
    }

    #[test]
    fn every_shape_builds_something_inside_its_declared_size() {
        let mut wrong = Vec::new();
        for shape in Shape::ALL {
            for seed in 0..12u64 {
                let mut snap = empty();
                // El cráter necesita suelo que cavar.
                let stone = snap.id_of("minecraft:stone");
                for x in -40..40 {
                    for z in -40..40 {
                        for y in 0..20 {
                            snap.set_id([x, y, z], stone);
                        }
                    }
                }
                let info = shape.info();
                let base = if shape.on_ground() { 19 } else { 30 };
                let mut rng = Rng::new(seed);
                let Some((center, half)) = shape.build(&mut snap, [0, base, 0], [30, 20, 30], &mut rng) else {
                    wrong.push(format!("{shape:?} no construyó nada"));
                    continue;
                };
                let height = half[1] * 2.0;
                if height > f64::from(info.height) + 0.01 {
                    wrong.push(format!("{shape:?} mide {height}, declara {}", info.height));
                }
                if !shape.on_ground() && center[1] - half[1] < f64::from(base) - 0.01 {
                    wrong.push(format!("{shape:?} baja de su base"));
                }
                let reach = f64::from(info.size) + 1.5;
                if half[0] > reach || half[2] > reach {
                    wrong.push(format!("{shape:?} ocupa {half:?}, declara {}", info.size));
                }
            }
        }
        wrong.dedup();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn same_shape_is_never_the_same_twice() {
        let mut variants = std::collections::HashSet::new();
        for seed in 0..20u64 {
            let mut snap = empty();
            let mut rng = Rng::new(seed);
            Shape::Torre.build(&mut snap, [0, 30, 0], [30, 20, 30], &mut rng);
            let mut palette = snap.palette.clone();
            palette.sort();
            variants.insert((palette, snap.cells.iter().filter(|c| **c != 0).count()));
        }
        assert!(variants.len() >= 15, "{}", variants.len());
    }

    #[test]
    fn names_are_unique() {
        let names: std::collections::HashSet<&str> = Shape::ALL.iter().map(|s| s.info().name).collect();
        assert_eq!(names.len(), Shape::ALL.len());
        assert!(Shape::ALL.len() >= 50);
    }

    #[test]
    fn palettes_are_full_block_names() {
        let mut rng = Rng::new(3);
        for _ in 0..50 {
            let p = Palette::random(&mut rng);
            for name in [&p.main, &p.alt, &p.accent, &p.light, &p.glass] {
                assert!(name.starts_with("minecraft:"), "{name}");
            }
        }
    }
}
