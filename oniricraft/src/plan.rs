//! El plan del sueño (secciones 2.2 y 9): la copia de la zona de la cama y sus distorsiones.
//!
//! Todo es puro: recibe la copia de los bloques como nombres, la deforma con la semilla y el
//! historial y devuelve dónde va cada anomalía. El servidor solo traduce nombres a estados.
use crate::anomaly::{self, Id, Spec, Species};
use crate::history::Summary;
use crate::rng::Rng;
use crate::structures::{Builder, Palette, Pattern, Role};

pub const AIR: &str = "minecraft:air";
/// Bloques por debajo y por encima de la cama que se copian.
pub const BELOW: i32 = 48;
pub const ABOVE: i32 = 64;
/// Chunks a cada lado del de la cama que se copian.
pub const CHUNK_RADIUS: i32 = 3;

/// Bloques copiados en una caja, como índices a una paleta de nombres completos
/// (`minecraft:oak_stairs[facing=north,half=bottom]`). El índice 0 es siempre el aire.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Esquina mínima de la caja (coordenadas del mundo).
    pub origin: [i32; 3],
    /// Tamaño en x, y, z.
    pub size: [i32; 3],
    pub palette: Vec<String>,
    /// Índices en orden `((y * sz) + z) * sx + x`, relativos a `origin`.
    pub cells: Vec<u16>,
}

/// Nombre sin propiedades: `minecraft:oak_log[axis=y]` → `minecraft:oak_log`.
pub fn base_name(name: &str) -> &str {
    name.split('[').next().unwrap_or(name)
}

pub fn is_air(name: &str) -> bool {
    matches!(base_name(name), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}

pub fn is_liquid(name: &str) -> bool {
    matches!(base_name(name), "minecraft:water" | "minecraft:lava" | "minecraft:bubble_column")
}

/// Plantas, hojas y cosas finas que no cuentan como suelo.
pub fn is_soft(name: &str) -> bool {
    const SOFT: [&str; 22] = [
        "leaves", "grass", "flower", "sapling", "fern", "vine", "bush", "torch", "snow", "carpet", "wheat", "carrots",
        "potatoes", "beetroots", "kelp", "seagrass", "dandelion", "poppy", "tulip", "orchid", "petals", "mushroom",
    ];
    let b = base_name(name);
    // `grass_block` es suelo aunque contenga «grass».
    b != "minecraft:grass_block" && SOFT.iter().any(|s| b.contains(s))
}

/// ¿Sirve el bloque como material de una zona del sueño (un bloque entero, no una planta o un mueble)?
pub fn is_zone_material(name: &str) -> bool {
    const NOT: [&str; 34] = [
        "leaves", "wire", "torch", "grass", "flower", "sapling", "wheat", "carrots", "potatoes", "beetroots", "fern",
        "vine", "rail", "button", "lever", "door", "bed", "sign", "slab", "stairs", "fence", "wall", "pane", "carpet",
        "pressure", "banner", "head", "skull", "candle", "lantern", "chain", "ladder", "snow", "bush",
    ];
    let b = base_name(name);
    b.starts_with("minecraft:")
        && !is_air(b)
        && !is_liquid(b)
        && !NOT.iter().any(|s| b.contains(s))
        && !matches!(b, "minecraft:sand" | "minecraft:gravel" | "minecraft:red_sand" | "minecraft:tnt")
}

impl Snapshot {
    pub fn new(origin: [i32; 3], size: [i32; 3]) -> Snapshot {
        let n = (size[0].max(0) * size[1].max(0) * size[2].max(0)) as usize;
        Snapshot { origin, size, palette: vec![AIR.to_owned()], cells: vec![0; n] }
    }

    /// Caja de la copia alrededor de la cama: los chunks vecinos y una franja de altura.
    pub fn around_bed(bed: [i32; 3], min_y: i32, max_y: i32) -> Snapshot {
        let (cx, cz) = (bed[0].div_euclid(16), bed[2].div_euclid(16));
        let lo = (bed[1] - BELOW).max(min_y);
        let hi = (bed[1] + ABOVE).min(max_y);
        let side = (CHUNK_RADIUS * 2 + 1) * 16;
        Snapshot::new([(cx - CHUNK_RADIUS) * 16, lo, (cz - CHUNK_RADIUS) * 16], [side, (hi - lo).max(1), side])
    }

    fn index(&self, p: [i32; 3]) -> Option<usize> {
        let l = [p[0] - self.origin[0], p[1] - self.origin[1], p[2] - self.origin[2]];
        if (0..3).any(|i| l[i] < 0 || l[i] >= self.size[i]) {
            return None;
        }
        Some((((l[1] * self.size[2]) + l[2]) * self.size[0] + l[0]) as usize)
    }

    pub fn contains(&self, p: [i32; 3]) -> bool {
        self.index(p).is_some()
    }

    pub fn id(&self, p: [i32; 3]) -> u16 {
        self.index(p).and_then(|i| self.cells.get(i).copied()).unwrap_or(0)
    }

    pub fn get(&self, p: [i32; 3]) -> &str {
        self.palette.get(self.id(p) as usize).map_or(AIR, String::as_str)
    }

    /// Índice de `name` en la paleta, añadiéndolo si no está.
    pub fn id_of(&mut self, name: &str) -> u16 {
        if let Some(i) = self.palette.iter().position(|n| n == name) {
            return i as u16;
        }
        if self.palette.len() >= u16::MAX as usize {
            return 0;
        }
        self.palette.push(name.to_owned());
        (self.palette.len() - 1) as u16
    }

    pub fn set_id(&mut self, p: [i32; 3], id: u16) {
        if let Some(i) = self.index(p) {
            self.cells[i] = id;
        }
    }

    pub fn set(&mut self, p: [i32; 3], name: &str) {
        let id = self.id_of(name);
        self.set_id(p, id);
    }

    pub fn top_y(&self) -> i32 {
        self.origin[1] + self.size[1] - 1
    }

    /// El bloque más alto de la columna que no es aire.
    pub fn top(&self, x: i32, z: i32) -> Option<i32> {
        (self.origin[1]..=self.top_y()).rev().find(|y| !is_air(self.get([x, *y, z])))
    }

    /// El suelo de la columna: el bloque más alto que no es aire, líquido ni planta.
    pub fn ground(&self, x: i32, z: i32) -> Option<i32> {
        (self.origin[1]..=self.top_y()).rev().find(|y| {
            let n = self.get([x, *y, z]);
            !is_air(n) && !is_liquid(n) && !is_soft(n)
        })
    }

    /// Escribe una sección de 16³ de un chunk (`SectionData`): paleta de nombres e índices en
    /// orden `(y << 8) | (z << 4) | x`.
    pub fn write_section(&mut self, chunk: [i32; 2], section_y: i32, palette: &[String], blocks: &[u16]) {
        let ids: Vec<u16> = palette.iter().map(|n| if is_air(n) { 0 } else { self.id_of(n) }).collect();
        let (bx, by, bz) = (chunk[0] * 16, section_y * 16, chunk[1] * 16);
        for (i, b) in blocks.iter().enumerate().take(4096) {
            let (x, z, y) = ((i & 15) as i32, ((i >> 4) & 15) as i32, (i >> 8) as i32);
            if let Some(id) = ids.get(*b as usize) {
                self.set_id([bx + x, by + y, bz + z], *id);
            }
        }
    }
}

/// Una anomalía colocada por el plan.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedAnomaly {
    /// Especie del Registro.
    pub id: Id,
    /// Centro de lo que hay que mirar (o de la zona; o donde aparece la criatura).
    pub pos: [f64; 3],
    /// Medio lado de la caja que ocupa.
    pub half: [f64; 3],
}

/// Lo que el servidor necesita además de los bloques.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DreamPlan {
    pub anomalies: Vec<PlannedAnomaly>,
    /// Versiones oníricas de mobs del historial: tipo y posición.
    pub mobs: Vec<(String, [f64; 3])>,
    /// Jugadores encontrados que aparecen como Visitantes: nombre y posición.
    pub visitors: Vec<(String, [f64; 3])>,
    /// Bloques en los que se convierte el suelo al pisarlo con Lucidez 2.
    pub walk_palette: Vec<String>,
    /// Franjas de biomas visitados: bioma, esquina mínima y máxima.
    pub biome_patches: Vec<(String, [i32; 3], [i32; 3])>,
    /// Mapa del sueño visto desde arriba, para el diario.
    pub map: Vec<String>,
    /// Objetos que llueven en La Lluvia de Ayer.
    pub lost: Vec<String>,
    /// Bloques de la cama copiada (se recolocan para que tengan su entidad de bloque).
    pub bed_blocks: Vec<([i32; 3], String)>,
}

/// Ajustes del plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// Radio de la isla del sueño alrededor de la cama.
    pub radius: i32,
    /// Nivel de soñador: con más nivel salen más anomalías raras.
    pub level: u32,
    /// Anomalías que debe tener el sueño.
    pub count: usize,
}

impl Default for Params {
    fn default() -> Self {
        Params { radius: 40, level: 1, count: 6 }
    }
}

/// Lado del mapa del diario, en caracteres.
pub const MAP_SIZE: usize = 11;

const MOB_DENY: [&str; 15] = [
    "minecraft:ender_dragon",
    "minecraft:wither",
    "minecraft:warden",
    "minecraft:elder_guardian",
    "minecraft:guardian",
    "minecraft:giant",
    "minecraft:player",
    "minecraft:armor_stand",
    "minecraft:cod",
    "minecraft:salmon",
    "minecraft:tropical_fish",
    "minecraft:pufferfish",
    "minecraft:squid",
    "minecraft:glow_squid",
    "minecraft:dolphin",
];

/// ¿Puede aparecer este tipo de mob como versión onírica?
pub fn dream_mob_allowed(kind: &str) -> bool {
    kind.starts_with("minecraft:") && !MOB_DENY.contains(&kind) && kind != "minecraft:tadpole"
}

const DEFAULT_WALK: [&str; 4] = ["minecraft:amethyst_block", "minecraft:moss_block", "minecraft:white_wool", "minecraft:light_blue_concrete"];

/// Construye el sueño sobre `snap`: corta la isla, aplica el historial y coloca las anomalías.
pub fn build(snap: &mut Snapshot, bed: [i32; 3], summary: &Summary, seed: u64, params: Params) -> DreamPlan {
    let mut rng = Rng::new(seed);
    let radius = params.radius.clamp(12, CHUNK_RADIUS * 16 + 4);
    let mut plan = DreamPlan { lost: summary.lost.clone(), ..Default::default() };
    // La cama, tal como se copió (sus dos mitades).
    for dx in -1..=1 {
        for dz in -1..=1 {
            let p = [bed[0] + dx, bed[1], bed[2] + dz];
            let n = snap.get(p);
            if base_name(n).ends_with("_bed") {
                plan.bed_blocks.push((p, n.to_owned()));
            }
        }
    }
    cut_island(snap, bed, radius, &mut rng);
    for (material, _) in summary.mined.iter().filter(|(m, _)| is_zone_material(m)).take(3) {
        for _ in 0..2 {
            material_zone(snap, bed, radius, material, &mut rng);
        }
    }
    let fractures = ((summary.damage / 8.0) as usize).min(8);
    for _ in 0..fractures {
        fracture(snap, bed, radius, &mut rng);
    }

    // Anomalías: cada una de una categoría y una especie al azar, sin repetir. Si una no cabe
    // (no hay sitio), se prueba con otra.
    let mut spots = Spots { ground: vec![([bed[0], bed[2]], 4)], sky: Vec::new() };
    let mut taken_ids: Vec<Id> = Vec::new();
    let mut tries = params.count * 6;
    while plan.anomalies.len() < params.count && tries > 0 {
        tries -= 1;
        let Some(species) = anomaly::roll(&mut rng, params.level, !summary.lost.is_empty(), &taken_ids) else { break };
        taken_ids.push(species.id);
        if let Some(placed) = place(snap, species, bed, radius, &mut spots, &mut rng) {
            plan.anomalies.push(placed);
        }
    }
    let taken: Vec<[i32; 2]> = spots.ground.iter().map(|(p, _)| *p).collect();
    let mut taken = taken;

    for (kind, _) in summary.mobs.iter().filter(|(k, _)| dream_mob_allowed(k)).take(4) {
        if let Some(spot) = find_spot(snap, bed, radius - 6, 8, 4, &taken, &mut rng) {
            taken.push(spot);
            let g = snap.top(spot[0], spot[1]).unwrap_or(bed[1]);
            plan.mobs.push((kind.clone(), [f64::from(spot[0]) + 0.5, f64::from(g + 1), f64::from(spot[1]) + 0.5]));
        }
    }
    for name in summary.players.iter().take(3) {
        if let Some(spot) = find_spot(snap, bed, radius - 6, 10, 4, &taken, &mut rng) {
            taken.push(spot);
            let g = snap.ground(spot[0], spot[1]).unwrap_or(bed[1]);
            plan.visitors.push((name.clone(), [f64::from(spot[0]) + 0.5, f64::from(g + 1), f64::from(spot[1]) + 0.5]));
        }
    }

    plan.walk_palette = summary.mined.iter().map(|(m, _)| m.clone()).filter(|m| is_zone_material(m)).take(3).collect();
    if plan.walk_palette.is_empty() {
        plan.walk_palette = DEFAULT_WALK.iter().map(|s| (*s).to_owned()).collect();
    }

    // Franjas de los biomas visitados (mezclan sus colores de hierba, agua y follaje).
    let biomes: Vec<&String> = summary.biomes.iter().take(4).collect();
    if !biomes.is_empty() {
        let width = snap.size[0] / biomes.len() as i32;
        for (i, b) in biomes.iter().enumerate() {
            let x0 = snap.origin[0] + width * i as i32;
            let x1 = if i + 1 == biomes.len() { snap.origin[0] + snap.size[0] - 1 } else { x0 + width - 1 };
            plan.biome_patches.push((
                (*b).clone(),
                [x0, snap.origin[1], snap.origin[2]],
                [x1, snap.top_y(), snap.origin[2] + snap.size[2] - 1],
            ));
        }
    }
    plan.map = draw_map(snap, bed, radius);
    plan
}

/// Celda del mapa del diario de una posición, si cae dentro.
pub fn map_cell(bed: [i32; 3], radius: i32, pos: [f64; 3]) -> Option<(usize, usize)> {
    let span = f64::from(radius * 2 + 1) / MAP_SIZE as f64;
    let col = ((pos[0] - f64::from(bed[0] - radius)) / span).floor();
    let row = ((pos[2] - f64::from(bed[2] - radius)) / span).floor();
    let ok = |v: f64| v >= 0.0 && v < MAP_SIZE as f64;
    (ok(col) && ok(row)).then_some((col as usize, row as usize))
}

/// El mapa del sueño visto desde arriba: `_` vacío, `~` agua, `#` suelo, `^` alto, `H` la cama.
pub fn draw_map(snap: &Snapshot, bed: [i32; 3], radius: i32) -> Vec<String> {
    let span = (radius * 2 + 1) as f64 / MAP_SIZE as f64;
    (0..MAP_SIZE)
        .map(|row| {
            (0..MAP_SIZE)
                .map(|col| {
                    let x = bed[0] - radius + ((col as f64 + 0.5) * span) as i32;
                    let z = bed[2] - radius + ((row as f64 + 0.5) * span) as i32;
                    if map_cell(bed, radius, [f64::from(bed[0]), 0.0, f64::from(bed[2])]) == Some((col, row)) {
                        return 'H';
                    }
                    match snap.top(x, z) {
                        None => '_',
                        Some(y) if is_liquid(snap.get([x, y, z])) => '~',
                        Some(y) if y > bed[1] + 6 => '^',
                        Some(_) => '#',
                    }
                })
                .collect()
        })
        .collect()
}

/// Borde de la isla en el ángulo `a`: el radio con un contorno ondulado.
fn edge(radius: i32, a: f64, phases: [f64; 3]) -> f64 {
    f64::from(radius) + 4.0 * (3.0 * a + phases[0]).sin() + 3.0 * (5.0 * a + phases[1]).sin() + 2.0 * (9.0 * a + phases[2]).sin()
}

/// Recorta la copia en una isla flotante: fuera del borde no hay nada y por debajo acaba en cono.
fn cut_island(snap: &mut Snapshot, bed: [i32; 3], radius: i32, rng: &mut Rng) {
    let phases = [rng.unit() * 6.3, rng.unit() * 6.3, rng.unit() * 6.3];
    let (x0, z0) = (snap.origin[0], snap.origin[2]);
    for x in x0..x0 + snap.size[0] {
        for z in z0..z0 + snap.size[2] {
            let (dx, dz) = (f64::from(x - bed[0]), f64::from(z - bed[2]));
            let d = (dx * dx + dz * dz).sqrt();
            let e = edge(radius, dz.atan2(dx), phases);
            let bottom = if d > e { i32::MAX } else { bed[1] - 6 - ((e - d) * 0.8) as i32 };
            for y in snap.origin[1]..=snap.top_y() {
                if y < bottom || bottom == i32::MAX {
                    snap.set_id([x, y, z], 0);
                }
            }
        }
    }
}

/// Un punto de la isla con suelo, a entre `min_d` y `max_d` de la cama y a `sep` de los ya usados.
fn find_spot(snap: &Snapshot, bed: [i32; 3], max_d: i32, min_d: i32, sep: i32, taken: &[[i32; 2]], rng: &mut Rng) -> Option<[i32; 2]> {
    for _ in 0..40 {
        let a = rng.unit() * std::f64::consts::TAU;
        let d = f64::from(min_d) + rng.unit() * f64::from((max_d - min_d).max(1));
        let p = [bed[0] + (a.cos() * d) as i32, bed[2] + (a.sin() * d) as i32];
        let far = taken.iter().all(|t| (t[0] - p[0]).pow(2) + (t[1] - p[1]).pow(2) >= sep * sep);
        if far && snap.ground(p[0], p[1]).is_some() {
            return Some(p);
        }
    }
    None
}

/// Zona hecha del material minado: una mancha que cambia las capas de arriba del suelo.
fn material_zone(snap: &mut Snapshot, bed: [i32; 3], radius: i32, material: &str, rng: &mut Rng) {
    let Some(c) = find_spot(snap, bed, radius - 6, 6, 0, &[], rng) else { return };
    let r = rng.range(4, 8);
    let id = snap.id_of(material);
    for x in c[0] - r..=c[0] + r {
        for z in c[1] - r..=c[1] + r {
            if (x - c[0]).pow(2) + (z - c[1]).pow(2) > r * r || (x - bed[0]).abs() <= 2 && (z - bed[2]).abs() <= 2 {
                continue;
            }
            let Some(g) = snap.ground(x, z) else { continue };
            for y in g - 2..=g {
                let n = snap.get([x, y, z]);
                if !is_air(n) && !is_liquid(n) && !base_name(n).ends_with("_bed") {
                    snap.set_id([x, y, z], id);
                }
            }
        }
    }
}

/// Zona «herida»: una grieta en el terreno.
fn fracture(snap: &mut Snapshot, bed: [i32; 3], radius: i32, rng: &mut Rng) {
    let Some(start) = find_spot(snap, bed, radius - 6, 7, 0, &[], rng) else { return };
    let a = rng.unit() * std::f64::consts::TAU;
    let len = rng.range(8, 17);
    let floor = snap.id_of("minecraft:crying_obsidian");
    for t in 0..len {
        let (fx, fz) = (f64::from(start[0]) + a.cos() * f64::from(t), f64::from(start[1]) + a.sin() * f64::from(t));
        for w in [0.0, 0.7] {
            let (x, z) = ((fx + w * a.sin()) as i32, (fz - w * a.cos()) as i32);
            if (x - bed[0]).abs() <= 4 && (z - bed[2]).abs() <= 4 {
                continue;
            }
            let Some(g) = snap.top(x, z) else { continue };
            let depth = 4 + (t % 3);
            for y in g - depth..=g {
                snap.set_id([x, y, z], 0);
            }
            snap.set_id([x, g - depth - 1, z], floor);
        }
    }
}

/// Sitios ya ocupados, con su medio lado: en el suelo y en el cielo se reparten por separado
/// (una criatura puede pasear bajo una estructura que flota).
struct Spots {
    ground: Vec<([i32; 2], i32)>,
    sky: Vec<([i32; 2], i32)>,
}

/// Un punto con suelo a entre `min_d` y `max_d` de la cama, sin pisar lo ya puesto en `used`.
fn free_spot(snap: &Snapshot, bed: [i32; 3], min_d: i32, max_d: i32, size: i32, used: &[([i32; 2], i32)], rng: &mut Rng) -> Option<[i32; 2]> {
    for _ in 0..40 {
        let a = rng.unit() * std::f64::consts::TAU;
        let d = f64::from(min_d) + rng.unit() * f64::from((max_d - min_d).max(1));
        let p = [bed[0] + (a.cos() * d) as i32, bed[2] + (a.sin() * d) as i32];
        let far = used.iter().all(|(t, s)| {
            let gap = size + s + 2;
            (t[0] - p[0]).pow(2) + (t[1] - p[1]).pow(2) >= gap * gap
        });
        if far && snap.ground(p[0], p[1]).is_some() {
            return Some(p);
        }
    }
    None
}

/// Suelo firme con dos bloques libres encima (para algo que está de pie): su altura.
fn standing_room(snap: &Snapshot, x: i32, z: i32) -> Option<i32> {
    let g = snap.ground(x, z)?;
    let free = |y: i32| {
        let n = snap.get([x, y, z]);
        !is_liquid(n) && (is_air(n) || is_soft(n))
    };
    (free(g + 1) && free(g + 2) && !base_name(snap.get([x, g, z])).ends_with("_bed")).then_some(g)
}

/// Un pedestal de materiales al azar sobre `(x, g, z)`: devuelve la altura de su punto más alto.
fn pedestal(snap: &mut Snapshot, x: i32, g: i32, z: i32, rng: &mut Rng) -> i32 {
    let palette = Palette::random(rng);
    let style = rng.below(3);
    let mut b = Builder::new(snap, &palette, Pattern::random(rng), rng.next_u64());
    for dx in -2..=2i32 {
        for dz in -2..=2i32 {
            let on = match style {
                0 => dx.abs() <= 1 && dz.abs() <= 1,
                1 => dx.abs() + dz.abs() <= 2,
                _ => dx * dx + dz * dz <= 5,
            };
            if on {
                b.role([x + dx, g + 1, z + dz], Role::Main);
            }
        }
    }
    for (dx, dz) in [(1, 1), (1, -1), (-1, 1), (-1, -1)] {
        b.role([x + dx, g + 1, z + dz], Role::Light);
    }
    let top = g + 2 + i32::from(style == 1);
    for y in g + 2..=top {
        b.role([x, y, z], Role::Accent);
    }
    top
}

/// Marca en el suelo el círculo de una zona, con materiales al azar.
fn zone_floor(snap: &mut Snapshot, x: i32, g: i32, z: i32, rng: &mut Rng) {
    let palette = Palette::random(rng);
    let columns: Vec<(i32, i32, i32)> = (-2..=2i32)
        .flat_map(|dx| (-2..=2i32).map(move |dz| (dx, dz)))
        .filter(|(dx, dz)| dx * dx + dz * dz <= 5)
        .filter_map(|(dx, dz)| snap.ground(x + dx, z + dz).map(|y| (dx, dz, y)))
        .filter(|(_, _, y)| (y - g).abs() <= 2)
        .collect();
    let mut b = Builder::new(snap, &palette, Pattern::random(rng), rng.next_u64());
    for (dx, dz, y) in columns {
        let p = [x + dx, y, z + dz];
        if base_name(b.snap.get(p)).ends_with("_bed") {
            continue;
        }
        b.role(p, if dx == 0 && dz == 0 { Role::Light } else { Role::Main });
    }
}

/// Coloca la especie en el sueño (construyendo lo que haga falta) y devuelve dónde quedó.
fn place(snap: &mut Snapshot, species: &Species, bed: [i32; 3], radius: i32, spots: &mut Spots, rng: &mut Rng) -> Option<PlannedAnomaly> {
    let id = species.id;
    let center = |x: i32, y: f64, z: i32| [f64::from(x) + 0.5, y, f64::from(z) + 0.5];
    match species.spec {
        Spec::Shadow => {
            // Sigue al jugador: no tiene sitio propio.
            Some(PlannedAnomaly { id, pos: [f64::from(bed[0]) + 0.5, f64::from(bed[1]) + 1.0, f64::from(bed[2]) + 0.5], half: [0.5, 1.0, 0.5] })
        }
        Spec::Structure { shape } => {
            let info = shape.info();
            let ground = shape.on_ground();
            let used = if ground { &spots.ground } else { &spots.sky };
            let min_d = if ground { info.size + 5 } else { (info.size + 2).max(6) };
            let [x, z] = free_spot(snap, bed, min_d, (radius - 4).max(min_d + 1), info.size, used, rng)?;
            let g = snap.ground(x, z)?;
            let y = if ground {
                g
            } else {
                let base = (g + rng.range(info.altitude.0, info.altitude.1 + 1)).min(snap.top_y() - info.height - 1);
                if base < g + 3 {
                    return None;
                }
                base
            };
            let (pos, half) = shape.build(snap, [x, y, z], bed, rng)?;
            if ground { spots.ground.push(([x, z], info.size)) } else { spots.sky.push(([x, z], info.size)) }
            Some(PlannedAnomaly { id, pos, half })
        }
        spec => {
            let size = match spec {
                Spec::Zone { .. } | Spec::Sound { .. } | Spec::Rain { .. } => 3,
                _ => 2,
            };
            let mut found = None;
            for _ in 0..6 {
                let Some([x, z]) = free_spot(snap, bed, 6, (radius - 6).max(8), size, &spots.ground, rng) else { continue };
                if let Some(g) = standing_room(snap, x, z) {
                    found = Some((x, g, z));
                    break;
                }
            }
            let (x, g, z) = found?;
            spots.ground.push(([x, z], size));
            let (pos, half) = match spec {
                Spec::Floating { .. } => {
                    let top = pedestal(snap, x, g, z, rng);
                    (center(x, f64::from(top) + 2.6, z), [1.4, 1.6, 1.4])
                }
                Spec::Misplaced { block } => {
                    let top = pedestal(snap, x, g, z, rng);
                    snap.set([x, top + 1, z], block);
                    (center(x, f64::from(top) + 1.5, z), [0.6, 0.6, 0.6])
                }
                Spec::Mannequin { .. } => {
                    let palette = Palette::random(rng);
                    let mut b = Builder::new(snap, &palette, Pattern::Solid, rng.next_u64());
                    for dx in -1..=1 {
                        for dz in -1..=1 {
                            b.role([x + dx, g + 1, z + dz], if dx == 0 && dz == 0 { Role::Accent } else { Role::Main });
                        }
                    }
                    (center(x, f64::from(g) + 3.0, z), [0.5, 1.0, 0.5])
                }
                Spec::Rain { .. } => (center(x, f64::from(g) + 5.0, z), [2.5, 5.0, 2.5]),
                Spec::Zone { .. } | Spec::Sound { .. } => {
                    zone_floor(snap, x, g, z, rng);
                    (center(x, f64::from(g) + 1.0, z), [2.6, 2.5, 2.6])
                }
                // Criaturas: aparecen de pie en el suelo.
                _ => (center(x, f64::from(g) + 1.0, z), [0.6, 1.0, 0.6]),
            };
            Some(PlannedAnomaly { id, pos, half })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un mundo de prueba: suelo de hierba a y=64 sobre piedra, con la cama en el centro.
    fn flat_world(bed: [i32; 3]) -> Snapshot {
        let mut s = Snapshot::around_bed(bed, -64, 320);
        let (stone, grass) = (s.id_of("minecraft:stone"), s.id_of("minecraft:grass_block[snowy=false]"));
        for x in s.origin[0]..s.origin[0] + s.size[0] {
            for z in s.origin[2]..s.origin[2] + s.size[2] {
                for y in s.origin[1]..64 {
                    s.set_id([x, y, z], stone);
                }
                s.set_id([x, 64, z], grass);
            }
        }
        s.set(bed, "minecraft:red_bed[facing=north,occupied=false,part=foot]");
        s.set([bed[0], bed[1], bed[2] - 1], "minecraft:red_bed[facing=north,occupied=false,part=head]");
        s
    }

    fn summary() -> Summary {
        Summary {
            mined: vec![("minecraft:deepslate".into(), 80), ("minecraft:oak_leaves".into(), 70)],
            biomes: vec!["minecraft:plains".into(), "minecraft:desert".into()],
            mobs: vec![("minecraft:zombie".into(), 9), ("minecraft:cod".into(), 5), ("minecraft:cow".into(), 2)],
            damage: 20.0,
            players: vec!["Alex".into()],
            awake_hours: 30,
            lost: vec!["minecraft:diamond".into()],
        }
    }

    #[test]
    fn box_around_bed() {
        let s = Snapshot::around_bed([5, 65, -20], -64, 320);
        assert_eq!(s.size, [112, BELOW + ABOVE, 112]);
        assert_eq!(s.origin, [-48, 65 - BELOW, -80]);
        assert!(s.contains([5, 65, -20]));
        let low = Snapshot::around_bed([0, -60, 0], -64, 320);
        assert_eq!(low.origin[1], -64);
    }

    #[test]
    fn sections_are_copied_in_vanilla_order() {
        let mut s = Snapshot::new([0, 0, 0], [16, 16, 16]);
        let palette = vec!["minecraft:air".to_owned(), "minecraft:stone".to_owned()];
        let mut blocks = vec![0u16; 4096];
        blocks[(3 << 8) | (2 << 4) | 1] = 1;
        s.write_section([0, 0], 0, &palette, &blocks);
        assert_eq!(s.get([1, 3, 2]), "minecraft:stone");
        assert_eq!(s.get([2, 3, 1]), AIR);
    }

    #[test]
    fn names() {
        assert_eq!(base_name("minecraft:oak_log[axis=y]"), "minecraft:oak_log");
        assert!(is_soft("minecraft:short_grass"));
        assert!(!is_soft("minecraft:grass_block[snowy=false]"));
        assert!(is_zone_material("minecraft:deepslate"));
        assert!(!is_zone_material("minecraft:oak_leaves"));
        assert!(!is_zone_material("minecraft:redstone_wire"));
        assert!(!dream_mob_allowed("minecraft:wither"));
        assert!(dream_mob_allowed("minecraft:zombie"));
    }

    #[test]
    fn same_seed_same_dream() {
        let bed = [8, 65, 8];
        let mut a = flat_world(bed);
        let mut b = flat_world(bed);
        let pa = build(&mut a, bed, &summary(), 99, Params::default());
        let pb = build(&mut b, bed, &summary(), 99, Params::default());
        assert_eq!(pa, pb);
        assert_eq!(a, b);
        let mut c = flat_world(bed);
        let pc = build(&mut c, bed, &summary(), 100, Params::default());
        assert_ne!(pa.anomalies, pc.anomalies);
    }

    #[test]
    fn island_floats_and_keeps_the_bed() {
        let bed = [8, 65, 8];
        let mut s = flat_world(bed);
        let plan = build(&mut s, bed, &summary(), 5, Params::default());
        assert!(s.get(bed).contains("_bed"));
        assert_eq!(plan.bed_blocks.len(), 2);
        // Lejos de la cama, nada.
        assert_eq!(s.top(bed[0] + 54, bed[2]), None);
        // Bajo la isla, vacío.
        assert_eq!(s.get([bed[0], s.origin[1], bed[2]]), AIR);
        assert!(s.ground(bed[0] + 2, bed[2]).is_some());
    }

    #[test]
    fn anomalies_follow_the_catalogue() {
        let bed = [8, 65, 8];
        let mut s = flat_world(bed);
        let params = Params { count: 8, ..Params::default() };
        let plan = build(&mut s, bed, &summary(), 1234, params);
        assert_eq!(plan.anomalies.len(), 8);
        let ids: std::collections::HashSet<Id> = plan.anomalies.iter().map(|a| a.id).collect();
        assert_eq!(ids.len(), 8, "sin especies repetidas");
        for a in &plan.anomalies {
            assert!(anomaly::species(a.id).is_some());
            assert!(a.half.iter().all(|h| *h > 0.0));
        }
        // Mobs del historial, sin peces.
        assert!(plan.mobs.iter().any(|(k, _)| k == "minecraft:zombie"));
        assert!(plan.mobs.iter().all(|(k, _)| k != "minecraft:cod"));
        assert_eq!(plan.visitors.len(), 1);
        assert_eq!(plan.walk_palette, vec!["minecraft:deepslate".to_owned()]);
        assert_eq!(plan.biome_patches.len(), 2);
        assert_eq!(plan.map.len(), MAP_SIZE);
        assert!(plan.map.iter().any(|r| r.contains('H')));
    }

    #[test]
    fn every_night_is_a_different_mix() {
        let bed = [8, 65, 8];
        let mut mixes = std::collections::HashSet::new();
        let mut all = std::collections::HashSet::new();
        for seed in 0..25 {
            let mut s = flat_world(bed);
            let plan = build(&mut s, bed, &summary(), seed, Params::default());
            assert_eq!(plan.anomalies.len(), 6, "semilla {seed}");
            let mut mix = [0u8; 4];
            for a in &plan.anomalies {
                mix[anomaly::species(a.id).unwrap().category.index()] += 1;
                all.insert(a.id);
            }
            mixes.insert(mix);
        }
        assert!(mixes.len() >= 8, "repartos distintos: {}", mixes.len());
        assert!(all.len() >= 60, "especies distintas en 25 noches: {}", all.len());
    }

    #[test]
    fn structures_float_above_the_ground() {
        let bed = [8, 65, 8];
        let mut seen = 0;
        for seed in 0..30 {
            let mut s = flat_world(bed);
            let plan = build(&mut s, bed, &summary(), seed, Params { count: 10, ..Params::default() });
            for a in &plan.anomalies {
                let Spec::Structure { shape } = anomaly::species(a.id).unwrap().spec else { continue };
                seen += 1;
                assert!(a.pos[1] + a.half[1] <= f64::from(s.top_y()) + 1.0);
                if !shape.on_ground() {
                    assert!(a.pos[1] - a.half[1] >= 67.0, "{shape:?} toca el suelo");
                }
            }
        }
        assert!(seen > 30);
    }

    #[test]
    fn no_lost_items_no_rain() {
        let bed = [8, 65, 8];
        let mut sum = summary();
        sum.lost.clear();
        for seed in 0..40 {
            let mut s = flat_world(bed);
            let plan = build(&mut s, bed, &sum, seed, Params { count: 10, ..Params::default() });
            assert!(plan.anomalies.iter().all(|a| anomaly::species(a.id).unwrap().spec != Spec::Rain { item: "" }));
        }
    }

    #[test]
    fn mined_material_shows_up() {
        let bed = [8, 65, 8];
        let mut s = flat_world(bed);
        build(&mut s, bed, &summary(), 77, Params::default());
        assert!(s.palette.iter().any(|n| n == "minecraft:deepslate"));
        let deep = s.palette.iter().position(|n| n == "minecraft:deepslate").unwrap() as u16;
        assert!(s.cells.iter().any(|c| *c == deep));
    }

    #[test]
    fn map_cells() {
        let bed = [0, 64, 0];
        assert_eq!(map_cell(bed, 40, [0.0, 0.0, 0.0]), Some((5, 5)));
        assert_eq!(map_cell(bed, 40, [-40.0, 0.0, -40.0]), Some((0, 0)));
        assert_eq!(map_cell(bed, 40, [100.0, 0.0, 0.0]), None);
    }
}
