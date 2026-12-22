//! Dónde colocar el ataúd. Lógica pura sobre un `Probe` (el mundo), para probarla sin el juego.
//!
//! Prioridad, como pide el encargo: 1) la posición exacta de la muerte; 2) una posición cercana
//! al mismo nivel; 3) una posición segura algo desplazada; 4) una alternativa dentro de un radio
//! razonable. En cada etapa se prefiere un hueco con suelo firme debajo (que no flote), luego
//! uno sin suelo y, solo como último recurso, uno con fluido.

/// Lo que el colocador necesita saber del mundo.
pub trait Probe {
    /// Alturas válidas, ambas incluidas (`min..=max`).
    fn y_range(&self) -> (i32, i32);
    /// El bloque es aire o algo reemplazable (hierba alta, nieve fina...) y está cargado.
    fn is_free(&self, pos: [i32; 3]) -> bool;
    /// Hay un fluido en ese hueco.
    fn has_fluid(&self, pos: [i32; 3]) -> bool;
    /// La cara superior del bloque de debajo es firme.
    fn has_support(&self, pos: [i32; 3]) -> bool;
}

/// Cuánto bajar, como máximo, desde la muerte buscando el suelo (caída al vacío o al aire).
pub const MAX_FALL: i32 = 64;
/// Radio horizontal y vertical máximos de la búsqueda alrededor de la muerte.
pub const MAX_RADIUS: i32 = 8;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Candidate {
    tier: u8,
    dist2: i32,
    pos: [i32; 3],
}

fn tier_of(dx: i32, dy: i32, dz: i32) -> Option<u8> {
    let h = dx.abs().max(dz.abs());
    if dx == 0 && dy == 0 && dz == 0 {
        return Some(0);
    }
    // Mismo nivel y muy cerca, o la columna de la muerte hacia abajo (donde caería).
    if (dy == 0 && h <= 2) || (h == 0 && dy < 0 && dy >= -MAX_FALL) {
        return Some(1);
    }
    if h <= 2 && dy.abs() <= 3 {
        return Some(2);
    }
    if h <= 5 && dy.abs() <= 5 {
        return Some(3);
    }
    if h <= MAX_RADIUS && dy.abs() <= MAX_RADIUS {
        return Some(4);
    }
    None
}

fn candidates(origin: [i32; 3], (min_y, max_y): (i32, i32)) -> Vec<Candidate> {
    let mut out = Vec::new();
    let r = MAX_RADIUS;
    for dy in -MAX_FALL..=r {
        let y = origin[1] + dy;
        if y < min_y || y > max_y {
            continue;
        }
        // Fuera de la columna de la muerte solo se mira dentro del radio.
        let reach = if dy.abs() <= r { r } else { 0 };
        for dx in -reach..=reach {
            for dz in -reach..=reach {
                if let Some(tier) = tier_of(dx, dy, dz) {
                    out.push(Candidate { tier, dist2: dx * dx + dy * dy + dz * dz, pos: [origin[0] + dx, y, origin[2] + dz] });
                }
            }
        }
    }
    out.sort();
    out
}

/// La mejor posición para el ataúd de una muerte en `death`, o `None` si no hay ninguna válida
/// (entonces se conservan los drops de vanilla).
pub fn find_spot(probe: &dyn Probe, death: [i32; 3]) -> Option<[i32; 3]> {
    let (min_y, max_y) = probe.y_range();
    if min_y > max_y {
        return None;
    }
    let origin = [death[0], death[1].clamp(min_y, max_y), death[2]];
    let mut unsupported = None;
    let mut in_fluid = None;
    for c in candidates(origin, (min_y, max_y)) {
        if !probe.is_free(c.pos) {
            continue;
        }
        if probe.has_fluid(c.pos) {
            in_fluid.get_or_insert(c.pos);
            continue;
        }
        if probe.has_support(c.pos) {
            return Some(c.pos);
        }
        unsupported.get_or_insert(c.pos);
    }
    unsupported.or(in_fluid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Mundo de prueba: bloques sólidos y fluidos en un conjunto de posiciones.
    #[derive(Default)]
    struct Grid {
        solid: HashSet<[i32; 3]>,
        fluid: HashSet<[i32; 3]>,
        range: (i32, i32),
    }

    impl Grid {
        fn new() -> Self {
            Self { range: (-64, 319), ..Default::default() }
        }
        /// Suelo sólido plano en `y` para un cuadrado de lado `2 * half + 1` centrado en el origen.
        fn floor(&mut self, y: i32, half: i32) {
            for x in -half..=half {
                for z in -half..=half {
                    self.solid.insert([x, y, z]);
                }
            }
        }
    }

    impl Probe for Grid {
        fn y_range(&self) -> (i32, i32) {
            self.range
        }
        fn is_free(&self, p: [i32; 3]) -> bool {
            !self.solid.contains(&p)
        }
        fn has_fluid(&self, p: [i32; 3]) -> bool {
            self.fluid.contains(&p)
        }
        fn has_support(&self, p: [i32; 3]) -> bool {
            self.solid.contains(&[p[0], p[1] - 1, p[2]])
        }
    }

    #[test]
    fn exact_spot_wins_when_it_is_free_and_supported() {
        let mut w = Grid::new();
        w.floor(63, 20);
        assert_eq!(find_spot(&w, [3, 64, -2]), Some([3, 64, -2]));
    }

    #[test]
    fn occupied_spot_moves_to_a_close_one_at_the_same_level() {
        let mut w = Grid::new();
        w.floor(63, 20);
        w.solid.insert([0, 64, 0]);
        let spot = find_spot(&w, [0, 64, 0]).unwrap();
        assert_eq!(spot[1], 64);
        assert!(spot[0].abs() <= 1 && spot[2].abs() <= 1, "{spot:?}");
    }

    #[test]
    fn death_in_the_air_lands_on_the_ground_below() {
        let mut w = Grid::new();
        w.floor(63, 20);
        assert_eq!(find_spot(&w, [4, 80, 4]), Some([4, 64, 4]));
    }

    #[test]
    fn never_buried_inside_solid_blocks() {
        let mut w = Grid::new();
        // Una masa de roca sólida con un hueco pequeño dos bloques más arriba.
        for x in -6..=6 {
            for y in 50..=70 {
                for z in -6..=6 {
                    w.solid.insert([x, y, z]);
                }
            }
        }
        w.solid.remove(&[0, 66, 0]);
        let spot = find_spot(&w, [0, 60, 0]).unwrap();
        assert!(!w.solid.contains(&spot), "dentro de roca: {spot:?}");
    }

    #[test]
    fn a_supported_spot_beats_a_closer_floating_one() {
        let mut w = Grid::new();
        // Una repisa en y=63 solo a 2 bloques; el resto es vacío.
        for x in 2..=4 {
            for z in -1..=1 {
                w.solid.insert([x, 63, z]);
            }
        }
        let spot = find_spot(&w, [0, 64, 0]).unwrap();
        assert!(w.has_support(spot), "flota: {spot:?}");
    }

    #[test]
    fn floats_only_as_a_last_resort() {
        let w = Grid::new();
        // Todo vacío: no hay suelo en ninguna parte, pero no se pierde nada.
        assert_eq!(find_spot(&w, [0, 64, 0]), Some([0, 64, 0]));
    }

    #[test]
    fn fluid_is_the_very_last_choice() {
        let mut w = Grid::new();
        w.floor(63, 20);
        // El hueco exacto y sus vecinos más cercanos tienen agua; un hueco seco aparece más lejos.
        for x in -2..=2 {
            for z in -2..=2 {
                w.fluid.insert([x, 64, z]);
            }
        }
        let spot = find_spot(&w, [0, 64, 0]).unwrap();
        assert!(!w.has_fluid(spot), "{spot:?}");
    }

    #[test]
    fn everywhere_in_water_still_places_in_water_rather_than_nothing() {
        let mut w = Grid::new();
        for x in -10..=10 {
            for y in 50..=80 {
                for z in -10..=10 {
                    w.fluid.insert([x, y, z]);
                }
            }
        }
        w.floor(49, 10);
        assert_eq!(find_spot(&w, [0, 60, 0]).is_some(), true);
    }

    #[test]
    fn void_death_clamps_to_the_world_bottom_instead_of_losing_items() {
        let w = Grid::new();
        let spot = find_spot(&w, [0, -200, 0]).unwrap();
        assert!(spot[1] >= -64);
    }

    #[test]
    fn above_the_build_limit_comes_back_down() {
        let mut w = Grid::new();
        w.floor(63, 20);
        let spot = find_spot(&w, [0, 1000, 0]);
        // Fuera del alcance de la caída: sin suelo cerca, queda en el techo del mundo.
        assert!(spot.is_some_and(|s| s[1] <= 319));
    }

    #[test]
    fn nothing_free_means_no_spot() {
        let mut w = Grid::new();
        for x in -10..=10 {
            for y in -64..=319 {
                for z in -10..=10 {
                    w.solid.insert([x, y, z]);
                }
            }
        }
        assert_eq!(find_spot(&w, [0, 64, 0]), None);
    }

    #[test]
    fn empty_height_range_means_no_spot() {
        let mut w = Grid::new();
        w.range = (10, 5);
        assert_eq!(find_spot(&w, [0, 7, 0]), None);
    }

    #[test]
    fn search_is_deterministic() {
        let mut w = Grid::new();
        w.floor(63, 20);
        w.solid.insert([0, 64, 0]);
        assert_eq!(find_spot(&w, [0, 64, 0]), find_spot(&w, [0, 64, 0]));
    }
}
