//! Estructuras decorativas de cada arena (criptas, torres, ruinas, huesos gigantes) y
//! terreno hundido. Todo son funciones puras de `(día, x, z)` y altura sobre el suelo.

use crate::wave;

/// Edificios huecos con puerta: `(centro x, centro z, semilado, altura, kind)`.
/// `kind`: 0 cripta, 1 torre, 2 mausoleo.
fn buildings(day: u8) -> &'static [(i32, i32, i32, i32, u8)] {
    match day {
        2 => &[(-18, -18, 3, 5, 0), (18, -18, 3, 5, 0), (-18, 18, 3, 5, 0), (18, 18, 3, 5, 0)],
        3 => &[(-2, 9, 2, 4, 0), (14, -4, 2, 4, 0), (0, 20, 2, 4, 0)],
        4 => &[
            (-41, -41, 3, 14, 1), (41, -41, 3, 14, 1), (-41, 41, 3, 14, 1), (41, 41, 3, 14, 1),
            (-26, -26, 3, 5, 0), (26, -26, 3, 5, 0), (-26, 26, 3, 5, 0), (26, 26, 3, 5, 0),
        ],
        5 => &[(-58, -25, 4, 9, 2), (58, -25, 4, 9, 2), (-58, 30, 4, 9, 2), (58, 30, 4, 9, 2), (0, 64, 4, 11, 2)],
        _ => &[],
    }
}

/// ¿Cae `(x, z)` dentro de la huella de un edificio, con `margin` bloques de holgura?
pub fn reserved(day: u8, x: i32, z: i32, margin: i32) -> bool {
    buildings(day).iter().any(|&(cx, cz, half, ..)| (x - cx).abs() <= half + margin && (z - cz).abs() <= half + margin)
        || (day == 5 && ribcage_area(x, z, margin))
}

fn ribcage_area(x: i32, z: i32, margin: i32) -> bool {
    RIBCAGES.iter().any(|&(cx, cz)| (x - cx).abs() <= RIB_R + margin && (z - cz).abs() <= 10 + margin)
}

const RIBCAGES: [(i32, i32); 2] = [(-35, 40), (35, 40)];
const RIB_R: i32 = 7;

fn hash(day: u8, x: i32, z: i32, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x85EB_CA6B) ^ (z as u32).wrapping_mul(0x9E37_79B1) ^ u32::from(day).wrapping_mul(0xC2B2_AE35) ^ salt.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

pub fn near_spawn(day: u8, x: i32, z: i32, r: f64) -> bool {
    wave::spawn_points(day).iter().any(|p| {
        let (dx, dz) = (f64::from(x) - p[0], f64::from(z) - p[1]);
        dx * dx + dz * dz < r * r
    })
}

/// Profundidad del terreno hundido en la columna (0 = suelo normal).
pub fn sunken(day: u8, x: i32, z: i32) -> i32 {
    if x * x + z * z < 12 * 12 || near_spawn(day, x, z, 11.0) || reserved(day, x, z, 2) {
        return 0;
    }
    let margin_ok = |m: i32| [(m, 0), (-m, 0), (0, m), (0, -m)].iter().all(|(dx, dz)| crate::arena::inside(day, x + dx, z + dz));
    match day {
        // Tumbas abiertas: huecos de 1 x 2 repartidos por celdas.
        2 => {
            const CELL: i32 = 11;
            let (cx, cz) = (x.div_euclid(CELL), z.div_euclid(CELL));
            let h = hash(day, cx, cz, 1);
            if h % 2 != 0 {
                return 0;
            }
            let (ox, oz) = (cx * CELL + 2 + (h >> 4) as i32 % 6, cz * CELL + 2 + (h >> 9) as i32 % 6);
            if (x == ox) && (z == oz || z == oz + 1) && margin_ok(2) { 2 } else { 0 }
        }
        // Terreno hundido: hoyos redondos de 4-6 bloques con barro o agua oscura.
        3 => {
            const CELL: i32 = 14;
            let (cx, cz) = (x.div_euclid(CELL), z.div_euclid(CELL));
            let h = hash(day, cx, cz, 2);
            if h % 5 == 0 {
                return 0;
            }
            let (ox, oz) = (cx * CELL + 4 + (h >> 4) as i32 % 6, cz * CELL + 4 + (h >> 9) as i32 % 6);
            let r = 3 + (h >> 14) as i32 % 3;
            let d2 = (x - ox) * (x - ox) + (z - oz) * (z - oz);
            if d2 > r * r || !margin_ok(3) || near_spawn(day, ox, oz, 12.0) {
                0
            } else if d2 > (r - 2) * (r - 2) {
                1
            } else {
                2
            }
        }
        _ => 0,
    }
}

/// Bloque del fondo de un hueco.
pub fn pit_bottom(day: u8, x: i32, z: i32) -> &'static str {
    match day {
        3 => if hash(day, x, z, 3) % 4 == 0 { "minecraft:water" } else { "minecraft:mud" },
        _ => "minecraft:soul_soil",
    }
}

fn brick(day: u8, h: u32) -> &'static str {
    match (day >= 4, h % 5) {
        (false, 0) => "minecraft:cracked_stone_bricks",
        (false, 1) => "minecraft:mossy_stone_bricks",
        (false, _) => "minecraft:stone_bricks",
        (true, 0) => "minecraft:cracked_deepslate_bricks",
        (true, 1) => "minecraft:deepslate_bricks",
        (true, _) => "minecraft:polished_blackstone_bricks",
    }
}

/// Bloque decorativo a `dy` bloques sobre el suelo (`dy >= 1`), o `None` si no hay.
pub fn at(day: u8, x: i32, dy: i32, z: i32) -> Option<&'static str> {
    let h = hash(day, x, z, dy as u32);
    for &(cx, cz, half, height, kind) in buildings(day) {
        let (lx, lz) = (x - cx, z - cz);
        if lx.abs() > half || lz.abs() > half {
            continue;
        }
        return building(day, kind, half, height, lx, lz, dy, h, [cx, cz]);
    }
    match day {
        2 => day2(day, x, dy, z, h),
        3 => day3(day, x, dy, z, h),
        4 => day4(day, x, dy, z, h),
        5 => day5(day, x, dy, z, h),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn building(day: u8, kind: u8, half: i32, height: i32, lx: i32, lz: i32, dy: i32, h: u32, c: [i32; 2]) -> Option<&'static str> {
    let wall = lx.abs() == half || lz.abs() == half;
    if dy > height + 1 {
        return None;
    }
    // Puerta en el lado que mira al centro de la arena.
    let door_on_x = c[0].abs() < c[1].abs();
    let door = if door_on_x { lx == 0 && lz == -half * c[1].signum() } else { lz == 0 && lx == -half * c[0].signum() };
    if dy == height + 1 {
        // Almenas en torres, nada más en el resto.
        return (kind == 1 && wall && (lx + lz).rem_euclid(2) == 0).then(|| brick(day, h));
    }
    if dy == height {
        return Some(if kind == 2 && lx == 0 && lz == 0 { "minecraft:chiseled_stone_bricks" } else { brick(day, h) });
    }
    if !wall {
        // Sarcófago central en criptas y mausoleos.
        return (dy == 1 && lx == 0 && lz == 0 && kind != 1).then_some("minecraft:chiseled_stone_bricks");
    }
    if door && dy <= 2 {
        return None;
    }
    // Ventanas con reja en el centro de los otros lados.
    let mid = (lx == 0 && lz.abs() == half) || (lz == 0 && lx.abs() == half);
    if mid && !door && (2..=3).contains(&dy) && kind != 1 {
        return Some("minecraft:iron_bars");
    }
    if kind == 1 && dy % 5 == 3 && mid && !door {
        return Some("minecraft:iron_bars");
    }
    Some(brick(day, h))
}

fn column(x: i32, z: i32, cx: i32, cz: i32, h: i32, dy: i32, tone: u32) -> Option<&'static str> {
    if x != cx || z != cz || dy > h {
        return None;
    }
    Some(if dy == h { "minecraft:chiseled_stone_bricks" } else if tone % 4 == 0 { "minecraft:cracked_stone_bricks" } else { "minecraft:stone_bricks" })
}

fn day2(day: u8, x: i32, dy: i32, z: i32, h: u32) -> Option<&'static str> {
    // Columnas ceremoniales alrededor del círculo central y un estrado bajo y roto.
    for (cx, cz) in [(-8, -8), (8, -8), (-8, 8), (8, 8)] {
        if let Some(b) = column(x, z, cx, cz, 6, dy, h) {
            return Some(b);
        }
    }
    let r2 = x * x + z * z;
    if (100..=121).contains(&r2) && dy == 1 && h % 4 != 0 {
        return Some(brick(day, h));
    }
    // Rejas de hierro cerrando el camino entre cada cripta y el muro.
    for (sx, sz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        let (bx, bz) = (x * sx, z * sz);
        if (bx == 22 && (14..=22).contains(&bz) && dy <= 2) || (bz == 22 && (14..=22).contains(&bx) && dy <= 2) {
            if reserved(day, x, z, 0) {
                continue;
            }
            return Some("minecraft:iron_bars");
        }
    }
    // Tumbas: lápida a la cabecera de cada hueco.
    None
}

fn day3(day: u8, x: i32, dy: i32, z: i32, h: u32) -> Option<&'static str> {
    // Muros funerarios derruidos en L y montones de huesos.
    const CELL: i32 = 16;
    let (cx, cz) = (x.div_euclid(CELL), z.div_euclid(CELL));
    let ch = hash(day, cx, cz, 7);
    let (ox, oz) = (cx * CELL + 4 + (ch >> 3) as i32 % 6, cz * CELL + 4 + (ch >> 8) as i32 % 6);
    if x * x + z * z < 16 * 16 || near_spawn(day, ox, oz, 12.0) || near_spawn(day, x, z, 10.0) || reserved(day, x, z, 2) || sunken(day, x, z) > 0 {
        return None;
    }
    let (lx, lz) = (x - ox, z - oz);
    match ch % 3 {
        0 => {
            let in_l = (lz == 0 && (0..=5).contains(&lx)) || (lx == 0 && (0..=4).contains(&lz));
            let height = 1 + ((lx + lz) as u32 ^ ch) as i32 % 4;
            (in_l && dy <= height).then(|| brick(day, h))
        }
        1 => {
            let near = lx.abs() <= 1 && lz.abs() <= 1;
            (near && dy == 1 && h % 3 != 0).then_some("minecraft:bone_block")
        }
        2 => {
            let wall = lz == 0 && (0..=6).contains(&lx);
            let height = 1 + ((lx as u32) ^ ch) as i32 % 3;
            (wall && dy <= height).then(|| brick(day, h))
        }
        _ => None,
    }
}

fn day4(day: u8, x: i32, dy: i32, z: i32, h: u32) -> Option<&'static str> {
    // Muralla interior con cuatro puertas de acceso y pilares en cada puerta.
    let m = x.abs().max(z.abs());
    let gate = x.abs() <= 4 || z.abs() <= 4;
    if (15..=16).contains(&m) {
        if x.abs().min(z.abs()) == 5 {
            return (dy <= 8).then(|| brick(day, h));
        }
        if gate {
            return None;
        }
        let height = 4 + i32::from((x + z) % 2 == 0);
        return (dy <= height).then(|| brick(day, h));
    }
    // Restos de armaduras: hierro y calaveras sobre tumbas.
    if dy <= 2 && x.abs() > 20 && z.abs() > 8 && hash(day, x, z, 11) % 211 == 0 && !reserved(day, x, z, 1) {
        return Some(if dy == 1 { "minecraft:cobbled_deepslate_wall" } else { "minecraft:skeleton_skull" });
    }
    None
}

fn day5(day: u8, x: i32, dy: i32, z: i32, h: u32) -> Option<&'static str> {
    // Costillas gigantes: arcos de hueso espaciados cada 3 bloques con una columna vertebral.
    for (cx, cz) in RIBCAGES {
        let (lx, lz) = (x - cx, z - cz);
        if lz.abs() <= 9 {
            let d = f64::from(lx * lx + dy * dy).sqrt();
            if lz.rem_euclid(3) == 0 && (d - f64::from(RIB_R)).abs() <= 0.7 {
                return Some("minecraft:bone_block");
            }
            if lx == 0 && dy == RIB_R && lz.abs() <= 9 {
                return Some("minecraft:bone_block");
            }
        }
    }
    // Fémur gigante tendido en el suelo.
    if (30..=31).contains(&z) && x.abs() <= 10 && dy <= 2 && !(x.abs() > 8 && dy == 2 && z == 30) {
        return Some("minecraft:bone_block");
    }
    if (29..=32).contains(&z) && x.abs() == 11 && dy <= 3 {
        return Some("minecraft:bone_block");
    }
    // Columnas derruidas de altura irregular.
    const CELL: i32 = 22;
    let (cx, cz) = (x.div_euclid(CELL), z.div_euclid(CELL));
    let ch = hash(day, cx, cz, 5);
    let (ox, oz) = (cx * CELL + 3 + (ch >> 4) as i32 % 14, cz * CELL + 3 + (ch >> 9) as i32 % 14);
    let (lx, lz) = (x - ox, z - oz);
    let ok = (0..=1).contains(&lx) && (0..=1).contains(&lz) && ox.abs() < 72 && oz.abs() < 72;
    if ok && ox * ox + oz * oz > 18 * 18 && !near_spawn(day, ox, oz, 14.0) && !reserved(day, ox, oz, 4) {
        let height = 3 + (ch >> 15) as i32 % 10;
        if dy <= height {
            return Some(if dy == height { "minecraft:cracked_deepslate_bricks" } else { brick(day, h) });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::{block_at, inside, FLOOR_Y};

    #[test]
    fn spawn_points_stay_clear() {
        for day in 1..=5 {
            for p in wave::spawn_points(day) {
                for dx in -4..=4 {
                    for dz in -4..=4 {
                        let (x, z) = (p[0].round() as i32 + dx, p[1].round() as i32 + dz);
                        if crate::arena::is_edge(day, x, z) || !inside(day, x, z) {
                            continue;
                        }
                        assert_eq!(sunken(day, x, z), 0, "hueco en aparición día {day}");
                        for dy in 1..=4 {
                            assert_eq!(block_at(crate::config::Creature::Zombie, day, x, FLOOR_Y + dy, z), None, "obstáculo día {day} ({x},{dy},{z})");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn buildings_are_inside_and_clear_of_walls() {
        for day in 1..=5 {
            for &(cx, cz, half, ..) in buildings(day) {
                for dx in [-half - 2, half + 2] {
                    for dz in [-half - 2, half + 2] {
                        assert!(inside(day, cx + dx, cz + dz), "edificio fuera día {day} ({cx},{cz})");
                    }
                }
            }
        }
    }

    #[test]
    fn something_is_built_each_day() {
        for day in 2..=5 {
            let mut blocks = 0;
            for x in -80..=80 {
                for z in -80..=80 {
                    for dy in 1..=14 {
                        if inside(day, x, z) && !crate::arena::is_edge(day, x, z) && at(day, x, dy, z).is_some() {
                            blocks += 1;
                        }
                    }
                }
            }
            assert!(blocks > 150, "día {day}: {blocks} bloques");
        }
    }

    #[test]
    fn pits_exist_and_are_shallow() {
        for day in [2, 3] {
            let mut n = 0;
            for x in -60..=60 {
                for z in -60..=60 {
                    let d = sunken(day, x, z);
                    assert!((0..=2).contains(&d));
                    n += usize::from(d > 0 && inside(day, x, z));
                }
            }
            assert!(n > 3, "día {day}: {n} columnas hundidas");
        }
    }
}
