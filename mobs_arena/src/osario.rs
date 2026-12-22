//! Arenas del Esqueleto: osario y fósiles. Misma geometría por día que las del Zombie
//! (círculo, cuadrado, triángulo, cuadrado grande y cuadrado enorme) con su propia
//! ambientación. Funciones puras de `(día, x, y, z)`; `arena::block_at` resuelve antes el
//! exterior, el techo y el lecho de roca.
//!
//! - Día 1, Cañón de los fósiles: arena y tierra seca, costillares fósiles, arbustos secos.
//! - Día 2, Catacumbas de hueso: losas de piedra y hueso, pilares, muretes con calaveras.
//! - Día 3, Puestos de arqueros: arena roja, torres de vigía en ruinas y parapetos.
//! - Día 4, Osario fortificado: arenisca tallada, torres de hueso, pilas de calaveras.
//! - Día 5, Coliseo de huesos: costillares gigantes y pabellones techados en los que
//!   cobijarse de la lluvia de huesos del jefe.

use crate::arena::{inside, is_edge, FLOOR_Y, WALL_HEIGHT};
use crate::decor::near_spawn;

/// Altura del tejado de los pabellones del coliseo (sobre el suelo): deja pasar al jefe (unos 6 bloques).
pub const ROOF_DY: i32 = 8;
/// Separación de la rejilla de pabellones y semilado de cada uno.
const PAVILION_GRID: i32 = 24;
const PAVILION_HALF: i32 = 3;

fn hash(day: u8, x: i32, z: i32, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (z as u32).wrapping_mul(0x85EB_CA6B)
        ^ u32::from(day + 40).wrapping_mul(0xC2B2_AE35)
        ^ salt.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

fn floor(day: u8, h: u32) -> &'static str {
    let r = h % 10;
    match day {
        1 => match r { 0..=4 => "minecraft:sand", 5..=6 => "minecraft:sandstone", 7..=8 => "minecraft:coarse_dirt", _ => "minecraft:gravel" },
        2 => match r { 0..=3 => "minecraft:stone_bricks", 4..=5 => "minecraft:cracked_stone_bricks", 6..=7 => "minecraft:gravel", _ => "minecraft:bone_block" },
        3 => match r { 0..=4 => "minecraft:red_sand", 5..=7 => "minecraft:red_sandstone", _ => "minecraft:terracotta" },
        4 => match r { 0..=4 => "minecraft:smooth_sandstone", 5..=7 => "minecraft:sandstone", 8 => "minecraft:cut_sandstone", _ => "minecraft:bone_block" },
        _ => match r { 0..=4 => "minecraft:smooth_sandstone", 5..=6 => "minecraft:sand", 7..=8 => "minecraft:sandstone", _ => "minecraft:bone_block" },
    }
}

fn wall(day: u8, h: u32) -> &'static str {
    match day {
        1 => if h % 3 == 0 { "minecraft:cut_sandstone" } else { "minecraft:sandstone" },
        2 => if h % 3 == 0 { "minecraft:bone_block" } else { "minecraft:stone_bricks" },
        3 => if h % 3 == 0 { "minecraft:cut_red_sandstone" } else { "minecraft:red_sandstone" },
        _ => match h % 5 { 0 => "minecraft:bone_block", 1 => "minecraft:chiseled_sandstone", _ => "minecraft:cut_sandstone" },
    }
}

/// Bloque en una columna dentro de la arena del Esqueleto (por debajo del techo y sobre el lecho de roca).
pub fn body(day: u8, x: i32, y: i32, z: i32) -> Option<&'static str> {
    let h = hash(day, x, z, 0);
    if y < FLOOR_Y {
        return (y > FLOOR_Y - 4).then_some(if day == 3 { "minecraft:red_sandstone" } else { "minecraft:sandstone" });
    }
    if y == FLOOR_Y {
        return Some(floor(day, h));
    }
    let dy = y - FLOOR_Y;
    if is_edge(day, x, z) {
        return (dy <= WALL_HEIGHT).then(|| wall(day, h.wrapping_add(y as u32)));
    }
    if day == 5 {
        if let Some(b) = arcade(x, dy, z).or_else(|| pavilion(x, dy, z)) {
            return Some(b);
        }
    }
    if x * x + z * z < 36 {
        return None; // zona de llegada despejada
    }
    if let Some(b) = structures(day, x, dy, z) {
        return Some(b);
    }
    if near_spawn(day, x, z, 6.0) || reserved(day, x, z) {
        return None;
    }
    scatter(day, x, dy, z, h)
}

/// ¿Ocupa `(x, z)` una estructura grande (para no sembrar decoración suelta encima)?
fn reserved(day: u8, x: i32, z: i32) -> bool {
    fossils(day).iter().any(|f| (x - f.0).abs() <= f.2 + 1 && (z - f.1).abs() <= f.3 + 1)
        || towers(day).iter().any(|t| (x - t.0).abs() <= t.2 + 1 && (z - t.1).abs() <= t.2 + 1)
        || (day == 5 && pavilion_at(x, z).is_some())
}

/// Costillares fósiles: `(centro x, centro z, radio, semilargo del espinazo)`, espinazo a lo largo de z.
fn fossils(day: u8) -> &'static [(i32, i32, i32, i32)] {
    match day {
        1 => &[(-12, 8, 3, 5), (13, 3, 2, 4)],
        2 => &[],
        4 => &[(-24, 6, 4, 7), (24, -8, 4, 7)],
        5 => &[(-36, 36, 7, 11), (36, 36, 7, 11), (-12, -36, 5, 8)],
        _ => &[],
    }
}

/// Torres de vigía huecas: `(centro x, centro z, semilado, altura)`.
fn towers(day: u8) -> &'static [(i32, i32, i32, i32)] {
    match day {
        3 => &[(0, 20, 2, 6), (-16, -9, 2, 7), (16, -9, 2, 7)],
        4 => &[(-41, -41, 3, 13), (41, -41, 3, 13), (-41, 41, 3, 13), (41, 41, 3, 13), (0, -20, 2, 8), (0, 20, 2, 8)],
        _ => &[],
    }
}

fn structures(day: u8, x: i32, dy: i32, z: i32) -> Option<&'static str> {
    for &(cx, cz, r, len) in fossils(day) {
        if let Some(b) = fossil(x - cx, dy, z - cz, r, len) {
            return Some(b);
        }
    }
    for &(cx, cz, half, height) in towers(day) {
        if let Some(b) = tower(day, x - cx, dy, z - cz, half, height) {
            return Some(b);
        }
    }
    match day {
        2 => catacomb(x, dy, z),
        _ => None,
    }
}

/// Costillar fósil: espinazo de hueso tumbado y costillas en arco cada dos bloques.
fn fossil(lx: i32, dy: i32, lz: i32, r: i32, len: i32) -> Option<&'static str> {
    if lz.abs() > len || lx.abs() > r || dy < 1 {
        return None;
    }
    if lx == 0 && dy == 1 {
        return Some("minecraft:bone_block");
    }
    // Las costillas forman medio anillo de radio `r` sobre el espinazo.
    if lz % 2 == 0 && lz.abs() < len {
        let d = ((lx * lx + (dy - 1) * (dy - 1)) as f64).sqrt();
        if (d - r as f64).abs() < 0.6 && dy >= 1 {
            return Some("minecraft:bone_block");
        }
    }
    // Calavera en la cabeza del fósil.
    (lz == len && lx == 0 && dy == 2).then_some("minecraft:skeleton_skull")
}

fn tower(day: u8, lx: i32, dy: i32, lz: i32, half: i32, height: i32) -> Option<&'static str> {
    if lx.abs() > half || lz.abs() > half || dy < 1 || dy > height + 1 {
        return None;
    }
    let shell = lx.abs() == half || lz.abs() == half;
    let stone = if day == 3 { "minecraft:cut_red_sandstone" } else { "minecraft:cut_sandstone" };
    // Plataforma del arquero arriba, almenas alternas encima.
    if dy == height {
        return Some(if day == 4 && shell { "minecraft:bone_block" } else { stone });
    }
    if dy == height + 1 {
        return (shell && (lx + lz) % 2 == 0).then_some(stone);
    }
    if !shell {
        return None;
    }
    // Puerta hacia el centro de la arena y troneras.
    if dy <= 2 && (lx == 0 || lz == 0) {
        return None;
    }
    if dy % 3 == 0 && (lx == 0 || lz == 0) {
        return None;
    }
    // Las torres del día 3 están en ruinas: les falta un trozo de muro.
    if day == 3 && dy > height - 3 && lx > 0 && lz > 0 {
        return None;
    }
    Some(if (lx.abs() == half) && (lz.abs() == half) { "minecraft:bone_block" } else { stone })
}

/// Catacumbas: rejilla de pilares de hueso y muretes-osario con calaveras.
fn catacomb(x: i32, dy: i32, z: i32) -> Option<&'static str> {
    const CELL: i32 = 9;
    let (lx, lz) = (x.rem_euclid(CELL), z.rem_euclid(CELL));
    if near_spawn(2, x, z, 5.0) || x * x + z * z < 100 {
        return None;
    }
    if lx == 4 && lz == 4 {
        return match dy {
            1..=4 => Some("minecraft:bone_block"),
            5 => Some("minecraft:chiseled_stone_bricks"),
            6 => Some("minecraft:soul_lantern"),
            _ => None,
        };
    }
    // Murete de huesos de 3 de largo entre algunos pilares.
    let cell = hash(2, x.div_euclid(CELL), z.div_euclid(CELL), 7);
    if cell % 3 == 0 && lz == 0 && (3..=5).contains(&lx) {
        return match dy {
            1 => Some("minecraft:bone_block"),
            2 => Some(if lx == 4 { "minecraft:skeleton_skull" } else { "minecraft:bone_block" }),
            _ => None,
        };
    }
    None
}

/// Centro y semilado del pabellón del coliseo que cubre `(x, z)`, si lo hay. El central es
/// más ancho para que sus pilares queden fuera de la zona de llegada.
pub fn pavilion_at(x: i32, z: i32) -> Option<(i32, i32, i32)> {
    let c = |v: i32| (v + PAVILION_GRID / 2).div_euclid(PAVILION_GRID) * PAVILION_GRID;
    let (cx, cz) = (c(x), c(z));
    let half = if (cx, cz) == (0, 0) { 5 } else { PAVILION_HALF };
    let inside_one = (x - cx).abs() <= half && (z - cz).abs() <= half;
    let usable = inside(5, cx + half + 3, cz)
        && inside(5, cx - half - 3, cz)
        && inside(5, cx, cz + half + 3)
        && inside(5, cx, cz - half - 3)
        && !fossils(5).iter().any(|f| (cx - f.0).abs() <= f.2 + half + 1 && (cz - f.1).abs() <= f.3 + half + 1);
    (inside_one && usable).then_some((cx, cz, half))
}

/// Pabellón: cuatro pilares de hueso y un tejado de arenisca a `ROOF_DY`.
fn pavilion(x: i32, dy: i32, z: i32) -> Option<&'static str> {
    let (cx, cz, half) = pavilion_at(x, z)?;
    let (lx, lz) = (x - cx, z - cz);
    let corner = lx.abs() == half && lz.abs() == half;
    match dy {
        1..=7 if corner => Some("minecraft:bone_block"),
        d if d == ROOF_DY => Some(if lx == 0 && lz == 0 { "minecraft:chiseled_sandstone" } else { "minecraft:cut_sandstone" }),
        d if d == ROOF_DY + 1 && corner => Some("minecraft:skeleton_skull"),
        _ => None,
    }
}

/// Soportal techado a lo largo de los muros del coliseo: 3 bloques de fondo.
fn arcade(x: i32, dy: i32, z: i32) -> Option<&'static str> {
    const DEPTH: i32 = 3;
    let near_wall = (1..=DEPTH).any(|d| is_edge(5, x + d, z) || is_edge(5, x - d, z) || is_edge(5, x, z + d) || is_edge(5, x, z - d));
    if !near_wall {
        return None;
    }
    let wall_dist = (1..=DEPTH + 1)
        .find(|d| is_edge(5, x + d, z) || is_edge(5, x - d, z) || is_edge(5, x, z + d) || is_edge(5, x, z - d))
        .unwrap_or(DEPTH + 1);
    if dy == ROOF_DY {
        return Some("minecraft:cut_sandstone");
    }
    // Columnas en el borde interior del soportal, cada 6 bloques.
    let along = if is_edge(5, x + wall_dist, z) || is_edge(5, x - wall_dist, z) { z } else { x };
    (wall_dist == DEPTH && along.rem_euclid(6) == 0 && (1..ROOF_DY).contains(&dy)).then_some("minecraft:bone_block")
}

/// Decoración suelta: calaveras, arbustos secos, pilas de hueso y faroles.
fn scatter(day: u8, _x: i32, dy: i32, _z: i32, h: u32) -> Option<&'static str> {
    let d = h % 1000;
    match (day, d, dy) {
        (1 | 3, 0..=24, 1) => Some("minecraft:dead_bush"),
        (_, 25..=34, 1) => Some("minecraft:skeleton_skull"),
        (_, 35..=44, 1) => Some("minecraft:bone_block"),
        (_, 35..=39, 2) => Some("minecraft:skeleton_skull"),
        (_, 45..=56, 1) => Some("minecraft:soul_lantern"),
        (4 | 5, 57..=62, 1..=3) => Some("minecraft:bone_block"),
        (3, 63..=76, 1) => Some("minecraft:red_sandstone_wall"),
        _ => None,
    }
}

/// ¿Hay techo sobre `(x, z)` en el coliseo? (bajo un pabellón o el soportal).
pub fn covered(x: i32, z: i32) -> bool {
    (FLOOR_Y + 1..FLOOR_Y + ROOF_DY + 2).any(|y| {
        body(5, x, y, z).is_some_and(|b| b == "minecraft:cut_sandstone" || b == "minecraft:chiseled_sandstone")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coliseum_always_has_shelter_nearby() {
        // Desde cualquier punto del coliseo hay techo a menos de 17 bloques (unos 3 s corriendo).
        let shelters: Vec<(i32, i32)> = (-79..=79)
            .flat_map(|x| (-79..=79).map(move |z| (x, z)))
            .filter(|&(x, z)| (x + z) % 3 == 0 && covered(x, z))
            .collect();
        assert!(shelters.len() > 100, "pocos refugios: {}", shelters.len());
        for x in (-78..=78).step_by(6) {
            for z in (-78..=78).step_by(6) {
                let near = shelters.iter().any(|&(sx, sz)| (sx - x).pow(2) + (sz - z).pow(2) <= 17 * 17);
                assert!(near, "sin refugio cerca de ({x},{z})");
            }
        }
    }

    #[test]
    fn spawn_points_are_clear() {
        for day in 1..=5u8 {
            for [px, pz] in crate::wave::spawn_points(day) {
                let (px, pz) = (px.floor() as i32, pz.floor() as i32);
                for x in px - 2..=px + 2 {
                    for z in pz - 2..=pz + 2 {
                        for dy in 1..=6 {
                            let b = body(day, x, FLOOR_Y + dy, z);
                            let ok = b.is_none() || (day == 5 && b == Some("minecraft:bone_block") && dy < ROOF_DY);
                            assert!(ok || is_edge(day, x, z), "día {day} ({x},{dy},{z}) {b:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn pavilions_leave_room_for_the_boss() {
        let mut found = 0;
        for x in -79..=79 {
            for z in -79..=79 {
                if pavilion_at(x, z).is_some() {
                    found += 1;
                    for dy in 1..ROOF_DY {
                        let b = body(5, x, FLOOR_Y + dy, z);
                        assert!(b.is_none() || b == Some("minecraft:bone_block"), "({x},{dy},{z}) {b:?}");
                    }
                }
            }
        }
        assert!(found > 0);
    }
}
