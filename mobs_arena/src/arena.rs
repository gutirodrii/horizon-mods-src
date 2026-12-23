//! Geometría y decoración de las arenas (sección 7). Todo son funciones puras de
//! `(día, x, y, z)`: el generador de chunks solo traduce nombres de bloque a claves.

use crate::config::Creature;

/// Altura del último bloque de suelo; los jugadores aparecen en `FLOOR_Y + 1`.
pub const FLOOR_Y: i32 = 63;
pub const MIN_Y: i32 = 0;
pub const HEIGHT: i32 = 160;
/// Altura de la barrera invisible que mantiene a todos dentro.
const BARRIER_TOP: i32 = FLOOR_Y + 40;
/// Techo invisible sobre toda la arena.
pub const CEILING_Y: i32 = BARRIER_TOP + 1;
/// Altura de los muros perimetrales, en bloques sobre el suelo.
pub const WALL_HEIGHT: i32 = 9;

/// Todos los bloques que el generador puede escribir (para resolver sus claves al registrar).
pub const BLOCKS: &[&str] = &[
    "minecraft:bedrock", "minecraft:dirt", "minecraft:coarse_dirt", "minecraft:podzol", "minecraft:rooted_dirt",
    "minecraft:mossy_cobblestone", "minecraft:cracked_stone_bricks", "minecraft:stone_bricks",
    "minecraft:cobblestone_wall", "minecraft:cobbled_deepslate_wall", "minecraft:dark_oak_log",
    "minecraft:soul_lantern", "minecraft:barrier", "minecraft:mud",
    "minecraft:packed_mud", "minecraft:water", "minecraft:blackstone", "minecraft:deepslate_bricks",
    "minecraft:cracked_deepslate_bricks", "minecraft:deepslate", "minecraft:bone_block",
    "minecraft:polished_blackstone_bricks", "minecraft:soul_soil", "minecraft:mossy_stone_bricks",
    "minecraft:chiseled_stone_bricks", "minecraft:iron_bars", "minecraft:skeleton_skull",
    // Arenas del Esqueleto.
    "minecraft:sand", "minecraft:sandstone", "minecraft:gravel", "minecraft:red_sand", "minecraft:red_sandstone",
    "minecraft:terracotta", "minecraft:smooth_sandstone", "minecraft:cut_sandstone", "minecraft:chiseled_sandstone",
    "minecraft:cut_red_sandstone", "minecraft:dead_bush", "minecraft:red_sandstone_wall",
    // Arenas de la Araña.
    "minecraft:cobweb", "minecraft:white_wool", "minecraft:light_gray_wool", "minecraft:purple_wool", "minecraft:black_wool",
    "minecraft:pale_moss_block", "minecraft:pale_oak_log", "minecraft:spruce_planks", "minecraft:spruce_log",
    "minecraft:dark_oak_planks", "minecraft:tuff", "minecraft:tuff_bricks", "minecraft:polished_tuff",
    "minecraft:muddy_mangrove_roots", "minecraft:moss_block", "minecraft:deepslate_tiles",
    "minecraft:cracked_deepslate_tiles", "minecraft:chiseled_deepslate",
];

/// Criatura y día de la arena a partir del id del nivel (`mobs_arena:<letra>_d<día>_<jugador>_<partida>`).
pub fn parse_level(level: &str) -> Option<(Creature, u8)> {
    let rest = level.strip_prefix(crate::MOD_ID)?.strip_prefix(':')?;
    let mut chars = rest.chars();
    let creature = Creature::from_letter(chars.next()?)?;
    let rest = chars.as_str().strip_prefix("_d")?;
    let day: u8 = rest.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()?;
    (1..=5).contains(&day).then_some((creature, day))
}

/// Día de la arena a partir del id del nivel.
pub fn day_of_level(level: &str) -> Option<u8> {
    parse_level(level).map(|(_, d)| d)
}

/// Nombre de carpeta de una arena de cualquier criatura (`z_d…`, `s_d…`, `a_d…`).
pub fn is_arena_folder(name: &str) -> bool {
    parse_level(&format!("{}:{name}", crate::MOD_ID)).is_some()
}

/// Id de una partida: cada intento usa una arena nueva (`run` distinto), así nunca se
/// reabre una arena guardada con restos del intento anterior.
pub fn level_id(creature: Creature, day: u8, player: u128, run: u64) -> String {
    format!("{}:{}_d{day}_{:08x}_{run:x}", crate::MOD_ID, creature.letter(), (player & 0xffff_ffff) as u32)
}

/// ¿Está la columna `(x, z)` dentro de la forma de la arena del día?
pub fn inside(day: u8, x: i32, z: i32) -> bool {
    let (fx, fz) = (x as f64 + 0.5, z as f64 + 0.5);
    match day {
        1 => fx * fx + fz * fz <= 24.0 * 24.0,
        2 => square(fx, fz, 24.0),
        3 => triangle(fx, fz, 64.0),
        4 => square(fx, fz, 48.0),
        _ => square(fx, fz, 80.0),
    }
}

fn square(x: f64, z: f64, half: f64) -> bool {
    x.abs() <= half && z.abs() <= half
}

/// Triángulo equilátero de lado `side`, con el centroide en el origen y un vértice hacia +z.
fn triangle(x: f64, z: f64, side: f64) -> bool {
    let inr = side / (2.0 * 3f64.sqrt());
    // Lado inferior (z = -inr) y los dos lados inclinados.
    let s3 = 3f64.sqrt();
    z >= -inr && (s3 * x + z) <= inr * 2.0 && (-s3 * x + z) <= inr * 2.0
}

/// ¿Es un borde (dentro, con algún vecino fuera)?
pub fn is_edge(day: u8, x: i32, z: i32) -> bool {
    inside(day, x, z) && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| !inside(day, x + dx, z + dz))
}

fn hash(day: u8, x: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (z as u32).wrapping_mul(0x85EB_CA6B) ^ (day as u32).wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

fn floor_block(day: u8, h: u32) -> &'static str {
    let r = h % 10;
    match day {
        1 => match r { 0..=3 => "minecraft:coarse_dirt", 4..=6 => "minecraft:podzol", 7 => "minecraft:rooted_dirt", _ => "minecraft:dirt" },
        2 => match r { 0..=4 => "minecraft:cracked_stone_bricks", 5..=7 => "minecraft:coarse_dirt", _ => "minecraft:soul_soil" },
        3 => match r { 0..=5 => "minecraft:mud", 6..=7 => "minecraft:packed_mud", _ => "minecraft:coarse_dirt" },
        4 => match r { 0..=4 => "minecraft:blackstone", 5..=7 => "minecraft:deepslate_bricks", _ => "minecraft:cracked_deepslate_bricks" },
        _ => match r { 0..=5 => "minecraft:deepslate", 6..=8 => "minecraft:blackstone", _ => "minecraft:soul_soil" },
    }
}

fn wall_block(day: u8, h: u32) -> &'static str {
    match day {
        1 => if h % 3 == 0 { "minecraft:cracked_stone_bricks" } else { "minecraft:mossy_cobblestone" },
        2 | 3 => if h % 3 == 0 { "minecraft:cracked_stone_bricks" } else { "minecraft:stone_bricks" },
        _ => if h % 3 == 0 { "minecraft:cracked_deepslate_bricks" } else { "minecraft:polished_blackstone_bricks" },
    }
}

fn grave_wall(day: u8) -> &'static str {
    if day <= 2 { "minecraft:cobblestone_wall" } else { "minecraft:cobbled_deepslate_wall" }
}

/// Bloque en `(x, y, z)` de la arena del día de la criatura, o `None` para aire.
pub fn block_at(creature: Creature, day: u8, x: i32, y: i32, z: i32) -> Option<&'static str> {
    if !inside(day, x, z) {
        // Barrera invisible justo fuera del borde, para que nadie salga ni caiga al vacío.
        let near = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)]
            .iter()
            .any(|(dx, dz)| inside(day, x + dx, z + dz));
        return (near && (FLOOR_Y - 6..=CEILING_Y).contains(&y)).then_some("minecraft:barrier");
    }
    let h = hash(day, x, z);
    if y == CEILING_Y {
        return Some("minecraft:barrier");
    }
    if y == FLOOR_Y - 5 || y == FLOOR_Y - 4 {
        return Some("minecraft:bedrock");
    }
    if y < FLOOR_Y - 5 {
        return None;
    }
    match creature {
        Creature::Zombie => {}
        Creature::Skeleton => return crate::osario::body(day, x, y, z),
        Creature::Spider => return crate::nido::body(day, x, y, z),
    }
    let depth = crate::decor::sunken(day, x, z);
    if depth > 0 && !is_edge(day, x, z) {
        let ground = FLOOR_Y - depth;
        return match y.cmp(&ground) {
            std::cmp::Ordering::Less => (y > FLOOR_Y - 4).then_some("minecraft:dirt"),
            std::cmp::Ordering::Equal => Some(crate::decor::pit_bottom(day, x, z)),
            std::cmp::Ordering::Greater => None,
        };
    }
    if y < FLOOR_Y {
        return (y > FLOOR_Y - 4).then_some("minecraft:dirt");
    }
    if y == FLOOR_Y {
        // Charcos de agua oscura en la necrópolis del día 3.
        if day == 3 && h % 97 < 3 && x * x + z * z > 100 && !is_edge(day, x, z) {
            return Some("minecraft:water");
        }
        return Some(floor_block(day, h));
    }
    // Sobre el suelo.
    if is_edge(day, x, z) {
        return match y {
            y if y <= FLOOR_Y + WALL_HEIGHT => Some(wall_block(day, h.wrapping_add(y as u32))),
            _ => None,
        };
    }
    if x * x + z * z < 36 {
        return None; // zona de llegada despejada
    }
    if let Some(b) = crate::decor::at(day, x, y - FLOOR_Y, z) {
        return Some(b);
    }
    if crate::decor::reserved(day, x, z, 1) || crate::decor::near_spawn(day, x, z, 6.0) {
        return None;
    }
    let d = h % 1000;
    match (d, y - FLOOR_Y) {
        (0..=14, 1) => Some(grave_wall(day)),
        (0..=14, 2) if d < 5 => Some(grave_wall(day)),
        (15..=29, 1) => Some("minecraft:soul_lantern"),
        (30..=32, 1..=5) if day != 5 => Some("minecraft:dark_oak_log"),
        (30..=34, 1..=9) if day == 5 => Some("minecraft:bone_block"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn all_days() -> Vec<(Creature, u8)> {
        Creature::ALL.into_iter().flat_map(|c| (1..=5u8).map(move |d| (c, d))).collect()
    }

    fn area(day: u8, r: i32) -> usize {
        (-r..=r).flat_map(|x| (-r..=r).map(move |z| (x, z))).filter(|&(x, z)| inside(day, x, z)).count()
    }

    #[test]
    fn shapes_have_the_right_size() {
        let near = |a: usize, b: f64| (a as f64 - b).abs() / b < 0.03;
        assert!(near(area(1, 30), std::f64::consts::PI * 24.0 * 24.0), "círculo de 48 de diámetro");
        assert_eq!(area(2, 30), 48 * 48, "cuadrado de 48 x 48");
        assert!(near(area(3, 50), 64.0 * 64.0 * 3f64.sqrt() / 4.0), "triángulo de 64 por lado: {}", area(3, 50));
        assert!(near(area(4, 60), 96.0 * 96.0));
        assert!(near(area(5, 90), 160.0 * 160.0));
    }

    #[test]
    fn spawn_area_is_clear() {
        for (c, day) in all_days() {
            assert!(inside(day, 0, 0));
            for x in -5..=5 {
                for z in -5..=5 {
                    if x * x + z * z < 36 {
                        assert_eq!(block_at(c, day, x, FLOOR_Y + 1, z), None, "día {day} ({x},{z})");
                    }
                }
            }
        }
    }

    #[test]
    fn every_arena_is_sealed_by_walls_and_barriers() {
        for (c, day) in all_days() {
            let r = 90;
            for x in -r..=r {
                for z in -r..=r {
                    if is_edge(day, x, z) {
                        assert!(block_at(c, day, x, FLOOR_Y + 1, z).is_some(), "sin muro en día {day} ({x},{z})");
                    }
                    if !inside(day, x, z) && (x.abs() < r && z.abs() < r) {
                        let adjacent = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| inside(day, x + dx, z + dz));
                        if adjacent {
                            assert_eq!(block_at(c, day, x, FLOOR_Y + 10, z), Some("minecraft:barrier"));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn all_blocks_used_are_declared() {
        for (c, day) in all_days() {
            for x in -90..=90 {
                for z in -90..=90 {
                    for y in FLOOR_Y - 5..FLOOR_Y + 20 {
                        if let Some(b) = block_at(c, day, x, y, z) {
                            assert!(BLOCKS.contains(&b), "{b} no está en BLOCKS");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn level_ids_roundtrip() {
        for (c, day) in all_days() {
            assert_eq!(parse_level(&level_id(c, day, 0xabcdef_1234, 0x1234)), Some((c, day)));
            let id = level_id(c, day, 7, 9);
            assert!(is_arena_folder(id.split_once(':').unwrap().1));
        }
        assert!(!is_arena_folder("overworld"));
        assert_eq!(day_of_level("minecraft:overworld"), None);
    }
}

#[cfg(test)]
mod closed_tests {
    use super::*;
    use super::tests::all_days;

    #[test]
    fn arena_is_closed_above_and_below() {
        for (c, day) in all_days() {
            for (x, z) in [(0, 0), (10, 10), (-9, 3)] {
                assert!(inside(day, x, z));
                assert_eq!(block_at(c, day, x, CEILING_Y, z), Some("minecraft:barrier"), "techo día {day}");
                assert_eq!(block_at(c, day, x, FLOOR_Y - 5, z), Some("minecraft:bedrock"));
                assert_eq!(block_at(c, day, x, FLOOR_Y - 4, z), Some("minecraft:bedrock"));
            }
        }
    }
}
