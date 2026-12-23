//! Arenas de la Araña: bosque muerto, mina y nido de seda. Misma geometría por día que las
//! demás criaturas, con su propia ambientación. Funciones puras de `(día, x, y, z)`;
//! `arena::block_at` resuelve antes el exterior, el techo y el lecho de roca.
//!
//! - Día 1, Bosque amortajado: musgo pálido, troncos secos, telarañas gigantes y capullos.
//! - Día 2, Mina infestada: rejilla de pilares de madera con vigas y telarañas en lo alto.
//! - Día 3, Barranco de los capullos: toba y raíces, grandes capullos en pie.
//! - Día 4, Ciudadela de seda: pizarra profunda, torres envueltas y telarañas entre pilares.
//! - Día 5, Trono de la tejedora: ocho patas de piedra gigantes alrededor de un ruedo despejado.
//!
//! Las telarañas frenan al jugador y no a las arañas, así que a ras de suelo solo hay sueltas y
//! las estructuras dejan siempre paso por debajo.

use crate::arena::{is_edge, FLOOR_Y, WALL_HEIGHT};
use crate::decor::near_spawn;

const WEB: &str = "minecraft:cobweb";
const SILK: &str = "minecraft:white_wool";
const OLD_SILK: &str = "minecraft:light_gray_wool";
const LAMP: &str = "minecraft:soul_lantern";

/// Altura libre bajo las telarañas gigantes: pasan el jugador y las arañas.
const WEB_CLEARANCE: i32 = 4;

fn hash(day: u8, x: i32, z: i32, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (z as u32).wrapping_mul(0x85EB_CA6B)
        ^ u32::from(day + 80).wrapping_mul(0xC2B2_AE35)
        ^ salt.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

fn floor(day: u8, h: u32) -> &'static str {
    let r = h % 12;
    match day {
        1 => match r { 0..=5 => "minecraft:pale_moss_block", 6..=8 => "minecraft:coarse_dirt", 9..=10 => "minecraft:rooted_dirt", _ => OLD_SILK },
        2 => match r { 0..=5 => "minecraft:spruce_planks", 6..=8 => "minecraft:tuff", 9..=10 => "minecraft:gravel", _ => OLD_SILK },
        3 => match r { 0..=4 => "minecraft:tuff", 5..=7 => "minecraft:muddy_mangrove_roots", 8..=10 => "minecraft:moss_block", _ => SILK },
        4 => match r { 0..=5 => "minecraft:deepslate_tiles", 6..=8 => "minecraft:cracked_deepslate_tiles", 9..=10 => "minecraft:tuff_bricks", _ => SILK },
        _ => match r { 0..=5 => "minecraft:deepslate_tiles", 6..=8 => "minecraft:polished_tuff", 9..=10 => "minecraft:blackstone", _ => OLD_SILK },
    }
}

fn wall(day: u8, h: u32) -> &'static str {
    match (day, h % 6) {
        (_, 0) => SILK,
        (1, 1 | 2) => "minecraft:pale_oak_log",
        (1, _) => "minecraft:mossy_cobblestone",
        (2, 1 | 2) => "minecraft:spruce_log",
        (2, _) => "minecraft:tuff",
        (3, 1 | 2) => "minecraft:mossy_cobblestone",
        (3, _) => "minecraft:tuff_bricks",
        (_, 1) => "minecraft:chiseled_deepslate",
        (_, 2) => "minecraft:cracked_deepslate_tiles",
        _ => "minecraft:deepslate_tiles",
    }
}

/// Bloque en una columna dentro de la arena de la Araña (bajo el techo y sobre el lecho de roca).
pub fn body(day: u8, x: i32, y: i32, z: i32) -> Option<&'static str> {
    let h = hash(day, x, z, 0);
    if y < FLOOR_Y {
        return (y > FLOOR_Y - 4).then_some(if day <= 1 { "minecraft:dirt" } else { "minecraft:tuff" });
    }
    if y == FLOOR_Y {
        return Some(floor(day, h));
    }
    let dy = y - FLOOR_Y;
    if is_edge(day, x, z) {
        return (dy <= WALL_HEIGHT).then(|| wall(day, h.wrapping_add(y as u32)));
    }
    if x * x + z * z < 36 || near_spawn(day, x, z, 7.0) {
        return None; // llegada del jugador y puntos de aparición despejados
    }
    if let Some(b) = structures(day, x, dy, z) {
        return Some(b);
    }
    if reserved(day, x, z) {
        return None;
    }
    scatter(day, dy, h)
}

/// Capullos de seda en pie: `(centro x, centro z, radio, altura)`.
fn cocoons(day: u8) -> &'static [(i32, i32, i32, i32)] {
    match day {
        1 => &[(-13, 9, 1, 4), (14, 4, 2, 5), (5, 16, 1, 3)],
        2 => &[],
        3 => &[(-11, -2, 2, 7), (11, -2, 2, 6), (0, 13, 2, 7), (5, 22, 1, 4), (-19, -11, 1, 4), (19, -11, 1, 4), (-7, -11, 1, 5), (8, -10, 1, 4)],
        4 => &[(-24, 10, 3, 8), (24, -10, 3, 8), (-22, -26, 2, 6), (22, 26, 2, 6), (12, 30, 2, 5), (-12, -30, 2, 5)],
        _ => &[(-40, 8, 4, 11), (40, 8, 4, 11), (-24, 40, 3, 9), (24, 40, 3, 9), (-34, -34, 3, 8), (34, -34, 3, 8), (0, 62, 5, 14)],
    }
}

/// Telarañas gigantes entre dos postes: `(centro x, centro z, semiancho, a lo largo de x)`.
fn webs(day: u8) -> &'static [(i32, i32, i32, bool)] {
    match day {
        1 => &[(-9, -9, 5, true), (15, -7, 5, false), (-6, 15, 5, true)],
        2 => &[],
        3 => &[(-15, -7, 4, true), (15, -7, 4, true), (0, 19, 4, true)],
        4 => &[(-20, 0, 6, false), (20, 0, 6, false), (0, -20, 6, true), (0, 20, 6, true), (-32, 28, 6, true), (32, -28, 6, true)],
        _ => &[(-60, 40, 8, false), (60, 40, 8, false), (-60, -44, 8, false), (60, -44, 8, false), (-28, 66, 8, true), (28, 66, 8, true)],
    }
}

/// Torres de esquina de la ciudadela: `(centro x, centro z, semilado, altura)`.
fn towers(day: u8) -> &'static [(i32, i32, i32, i32)] {
    match day {
        4 => &[(-41, -41, 3, 13), (41, -41, 3, 13), (-41, 41, 3, 13), (41, 41, 3, 13)],
        _ => &[],
    }
}

/// ¿Ocupa `(x, z)` una estructura (para no sembrar decoración suelta encima)?
fn reserved(day: u8, x: i32, z: i32) -> bool {
    cocoons(day).iter().any(|c| (x - c.0).abs() <= c.2 + 1 && (z - c.1).abs() <= c.2 + 1)
        || webs(day).iter().any(|w| {
            let (along, across) = if w.3 { (x - w.0, z - w.1) } else { (z - w.1, x - w.0) };
            along.abs() <= w.2 + 1 && across.abs() <= 1
        })
        || towers(day).iter().any(|t| (x - t.0).abs() <= t.2 + 1 && (z - t.1).abs() <= t.2 + 1)
}

fn structures(day: u8, x: i32, dy: i32, z: i32) -> Option<&'static str> {
    for &(cx, cz, r, height) in cocoons(day) {
        if let Some(b) = cocoon(day, x - cx, dy, z - cz, r, height) {
            return Some(b);
        }
    }
    for &(cx, cz, half, along_x) in webs(day) {
        let (along, across) = if along_x { (x - cx, z - cz) } else { (z - cz, x - cx) };
        if let Some(b) = giant_web(day, along, dy, across, half) {
            return Some(b);
        }
    }
    for &(cx, cz, half, height) in towers(day) {
        if let Some(b) = tower(x - cx, dy, z - cz, half, height) {
            return Some(b);
        }
    }
    match day {
        2 => mine(x, dy, z),
        5 => leg(x, dy, z),
        _ => None,
    }
}

/// Capullo: huso de seda en pie con vetas viejas y un remate de telaraña.
fn cocoon(day: u8, lx: i32, dy: i32, lz: i32, r: i32, height: i32) -> Option<&'static str> {
    if lx.abs() > r || lz.abs() > r || !(1..=height + 1).contains(&dy) {
        return None;
    }
    if dy == height + 1 {
        return (lx == 0 && lz == 0).then_some(WEB);
    }
    // Radio de un elipsoide que se estrecha arriba y abajo.
    let t = (f64::from(dy) - f64::from(height + 1) / 2.0) / (f64::from(height) / 2.0 + 0.5);
    let radius = (f64::from(r) + 0.35) * (1.0 - t * t).max(0.0).sqrt();
    if f64::from(lx * lx + lz * lz).sqrt() > radius.max(0.4) {
        return None;
    }
    let stripe = (lx + lz * 2 + dy * 3).rem_euclid(7) == 0;
    Some(if stripe && day != 5 { OLD_SILK } else if stripe { "minecraft:purple_wool" } else { SILK })
}

/// Telaraña gigante en un plano: dos postes y, entre ellos, radios y anillos de telaraña.
fn giant_web(day: u8, along: i32, dy: i32, across: i32, half: i32) -> Option<&'static str> {
    let top = WEB_CLEARANCE + 2 * half;
    if across != 0 || along.abs() > half || dy > top {
        return None;
    }
    if along.abs() == half {
        if dy == top {
            return Some(LAMP);
        }
        return Some(match day {
            1 => "minecraft:pale_oak_log",
            3 => "minecraft:spruce_log",
            _ => "minecraft:polished_tuff",
        });
    }
    if dy < WEB_CLEARANCE {
        return None;
    }
    let v = dy - (WEB_CLEARANCE + half);
    let ring = along.abs().max(v.abs());
    (along == 0 || v == 0 || along.abs() == v.abs() || ring % 3 == 0).then_some(WEB)
}

/// Torre hueca de la ciudadela, con mechones de seda y almenas.
fn tower(lx: i32, dy: i32, lz: i32, half: i32, height: i32) -> Option<&'static str> {
    if lx.abs() > half || lz.abs() > half || dy < 1 || dy > height + 1 {
        return None;
    }
    let shell = lx.abs() == half || lz.abs() == half;
    if dy == height {
        return Some("minecraft:deepslate_tiles");
    }
    if dy == height + 1 {
        return (shell && (lx + lz) % 2 == 0).then_some(SILK);
    }
    if !shell || (dy <= 2 && (lx == 0 || lz == 0)) || (dy % 4 == 0 && (lx == 0 || lz == 0)) {
        return None;
    }
    // Seda que se enrosca en espiral por los muros.
    if (lx + lz + dy).rem_euclid(5) == 0 {
        return Some(SILK);
    }
    Some(if lx.abs() == half && lz.abs() == half { "minecraft:polished_tuff" } else { "minecraft:cracked_deepslate_tiles" })
}

/// Mina: pilares de troncos cada 9 bloques, vigas entre ellos y telarañas colgando bajo las vigas.
fn mine(x: i32, dy: i32, z: i32) -> Option<&'static str> {
    const CELL: i32 = 9;
    const BEAM: i32 = 6;
    let (lx, lz) = (x.rem_euclid(CELL), z.rem_euclid(CELL));
    let (px, pz) = (lx == 4, lz == 4);
    if !px && !pz {
        return None;
    }
    if px && pz {
        return match dy {
            1..=BEAM => Some("minecraft:spruce_log"),
            7 => Some(LAMP),
            _ => None,
        };
    }
    // Faltan algunas vigas: la mina está medio hundida.
    let h = hash(2, x.div_euclid(CELL), z.div_euclid(CELL), 5 + u32::from(px));
    if h % 4 == 0 {
        return None;
    }
    let from_pillar = (if px { lz } else { lx } - 4).abs();
    match dy {
        BEAM => Some("minecraft:dark_oak_planks"),
        5 if from_pillar == 1 => Some(WEB),
        5 if hash(2, x, z, 6) % 4 == 0 => Some(WEB),
        _ => None,
    }
}

/// Direcciones de las ocho patas, a 22,5° de los ejes para no tapar al jefe al aparecer.
const LEG_DIRS: [(f64, f64); 8] = {
    const C: f64 = 0.923_879_532_511_286_7;
    const S: f64 = 0.382_683_432_365_089_8;
    [(C, S), (S, C), (-S, C), (-C, S), (-C, -S), (-S, -C), (S, -C), (C, -S)]
};
/// Radio en el que la pata toca el suelo, el de su rodilla y el de la punta que cuelga.
const LEG_FOOT: f64 = 73.0;
const LEG_KNEE: f64 = 58.0;
const LEG_TIP: f64 = 38.0;
const LEG_TOP: f64 = 24.0;

/// Altura de una pata a la distancia `r` del centro.
fn leg_height(r: f64) -> f64 {
    if r > LEG_KNEE {
        LEG_TOP * (LEG_FOOT - r) / (LEG_FOOT - LEG_KNEE)
    } else {
        // Del codo hacia el centro baja despacio y queda en el aire, muy por encima del jefe.
        LEG_TOP - (LEG_KNEE - r) * 0.4
    }
}

/// Patas de araña de piedra que se arquean sobre el ruedo del día 5.
fn leg(x: i32, dy: i32, z: i32) -> Option<&'static str> {
    let (fx, fz) = (f64::from(x), f64::from(z));
    for (cx, cz) in LEG_DIRS {
        let r = fx * cx + fz * cz;
        if !(LEG_TIP..=LEG_FOOT).contains(&r) || (fx * cz - fz * cx).abs() > 1.6 {
            continue;
        }
        if (f64::from(dy) - leg_height(r)).abs() > 1.7 {
            continue;
        }
        let joint = (r - LEG_KNEE).abs() < 2.0;
        return Some(match hash(5, x, z, dy as u32) % 6 {
            _ if joint => "minecraft:purple_wool",
            0 => "minecraft:black_wool",
            1 => "minecraft:polished_blackstone_bricks",
            _ => "minecraft:blackstone",
        });
    }
    None
}

/// Decoración suelta: telarañas a ras de suelo, huevos, tocones y faroles.
fn scatter(day: u8, dy: i32, h: u32) -> Option<&'static str> {
    match (day, h % 1000, dy) {
        // Pocas telarañas en el suelo: molestan al jugador y no a las arañas.
        (1..=4, 0..=7, 1) | (5, 0..=2, 1) => Some(WEB),
        (_, 20..=25, 1) => Some(SILK),
        (_, 20..=21, 2) => Some(WEB),
        (_, 40..=52, 1) => Some(LAMP),
        (1, 60..=65, 1..=4) => Some("minecraft:pale_oak_log"),
        (1, 60..=62, 5) => Some(WEB),
        (3, 60..=66, 1) => Some("minecraft:mossy_cobblestone"),
        (4 | 5, 60..=63, 1..=3) => Some("minecraft:polished_tuff"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::inside;
    use std::collections::{HashSet, VecDeque};

    const R: i32 = 81;

    fn cells(day: u8) -> impl Iterator<Item = (i32, i32)> {
        (-R..=R).flat_map(|x| (-R..=R).map(move |z| (x, z))).filter(move |&(x, z)| inside(day, x, z))
    }

    #[test]
    fn spawn_points_are_clear() {
        for day in 1..=5u8 {
            for [px, pz] in crate::wave::spawn_points(day) {
                let (px, pz) = (px.floor() as i32, pz.floor() as i32);
                for x in px - 3..=px + 3 {
                    for z in pz - 3..=pz + 3 {
                        for dy in 1..=10 {
                            let b = body(day, x, FLOOR_Y + dy, z);
                            assert!(b.is_none() || is_edge(day, x, z), "día {day} ({x},{dy},{z}) {b:?}");
                        }
                    }
                }
            }
        }
    }

    /// Ninguna araña aparece dentro de un bloque: su cuerpo (1,4 de ancho; el jefe, el triple) cabe.
    #[test]
    fn every_spider_spawns_in_free_space() {
        for day in 1..=5u8 {
            let (half, spots) = if day == 5 { (2.1, 1..=1) } else { (0.7, 0..=24) };
            for point in crate::wave::spawn_points(day) {
                for index in spots.clone() {
                    let [px, pz] = crate::wave::spot(point, index, true);
                    for x in (px - half).floor() as i32..=(px + half).floor() as i32 {
                        for z in (pz - half).floor() as i32..=(pz + half).floor() as i32 {
                            for dy in 1..=3 {
                                let b = body(day, x, FLOOR_Y + dy, z);
                                assert!(b.is_none(), "día {day}, araña {index}: ({x},{dy},{z}) {b:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// Desde el centro se llega andando a cada punto de aparición sin cruzar telarañas.
    #[test]
    fn every_front_is_reachable_without_touching_webs() {
        for day in 1..=5u8 {
            let free = |x: i32, z: i32| inside(day, x, z) && (1..=2).all(|dy| body(day, x, FLOOR_Y + dy, z).is_none());
            let mut seen = HashSet::from([(0, 0)]);
            let mut queue = VecDeque::from([(0, 0)]);
            while let Some((x, z)) = queue.pop_front() {
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let next = (x + dx, z + dz);
                    if free(next.0, next.1) && seen.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
            for [px, pz] in crate::wave::spawn_points(day) {
                assert!(seen.contains(&(px.floor() as i32, pz.floor() as i32)), "día {day}: frente aislado");
            }
        }
    }

    #[test]
    fn few_webs_at_walking_height() {
        for day in 1..=5u8 {
            let total = cells(day).count();
            let webs = cells(day).filter(|&(x, z)| (1..=2).any(|dy| body(day, x, FLOOR_Y + dy, z) == Some(WEB))).count();
            assert!(webs * 100 <= total * 2, "día {day}: {webs} de {total}");
            let high = cells(day).any(|(x, z)| (3..=20).any(|dy| body(day, x, FLOOR_Y + dy, z) == Some(WEB)));
            assert!(high, "día {day} sin telarañas en lo alto");
        }
    }

    /// El ruedo del jefe: mide unos 4 bloques de ancho y salta, así que el centro va despejado.
    #[test]
    fn the_boss_has_an_open_ring() {
        for (x, z) in cells(5).filter(|(x, z)| x * x + z * z < 30 * 30) {
            for dy in 4..=30 {
                assert_eq!(body(5, x, FLOOR_Y + dy, z), None, "({x},{dy},{z})");
            }
        }
    }

    #[test]
    fn eight_legs_stand_on_the_ground() {
        for (cx, cz) in LEG_DIRS {
            let at = |r: f64| ((r * cx).round() as i32, (r * cz).round() as i32);
            let (x, z) = at(LEG_FOOT - 1.0);
            assert!((1..=4).any(|dy| leg(x, dy, z).is_some()), "pata sin pie en ({x},{z})");
            let (x, z) = at(LEG_KNEE);
            assert!((22..=26).any(|dy| leg(x, dy, z).is_some()), "pata sin rodilla en ({x},{z})");
        }
    }
}
