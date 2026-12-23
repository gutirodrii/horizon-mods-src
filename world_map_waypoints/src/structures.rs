//! Estructuras conocidas: cada una es una caja que crece con lo que se va viendo, así una aldea entera
//! es un solo icono. Puro.

/// Una estructura vista: su id y la caja (x, z) y altura de lo que se conoce de ella.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Structure {
    pub id: String,
    pub lo: [i32; 3],
    pub hi: [i32; 3],
}

/// Dos trozos de la misma estructura a esta distancia o menos son la misma.
const NEAR: i32 = 48;

impl Structure {
    pub fn at(id: &str, pos: [i32; 3]) -> Structure {
        Structure { id: id.to_owned(), lo: pos, hi: pos }
    }

    pub fn center(&self) -> [i32; 3] {
        std::array::from_fn(|i| self.lo[i] + (self.hi[i] - self.lo[i]) / 2)
    }

    fn touches(&self, o: &Structure) -> bool {
        self.id == o.id && [0, 2].iter().all(|&i| self.lo[i] - NEAR <= o.hi[i] && o.lo[i] - NEAR <= self.hi[i])
    }

    fn grow(&mut self, o: &Structure) {
        for i in 0..3 {
            self.lo[i] = self.lo[i].min(o.lo[i]);
            self.hi[i] = self.hi[i].max(o.hi[i]);
        }
    }
}

/// Suma lo visto. `false` si no aporta nada.
pub fn add(list: &mut Vec<Structure>, seen: Structure) -> bool {
    let Some(first) = list.iter().position(|s| s.touches(&seen)) else {
        list.push(seen);
        return true;
    };
    let mut joined = list.remove(first);
    let before = joined.clone();
    joined.grow(&seen);
    let changed = joined != before;
    // Al crecer puede unir trozos que parecían distintos.
    while let Some(i) = list.iter().position(|s| s.touches(&joined)) {
        joined.grow(&list.remove(i));
    }
    list.insert(first.min(list.len()), joined);
    changed
}

pub fn encode(list: &[Structure]) -> String {
    list.iter()
        .map(|s| format!("{} {} {} {} {} {} {}\n", s.id, s.lo[0], s.lo[1], s.lo[2], s.hi[0], s.hi[1], s.hi[2]))
        .collect()
}

pub fn decode(text: &str) -> Vec<Structure> {
    text.lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            let id = p.next()?.to_owned();
            let n: Vec<i32> = p.map_while(|v| v.parse().ok()).collect();
            let [a, b, c, d, e, f] = n[..] else { return None };
            Some(Structure { id, lo: [a, b, c], hi: [d, e, f] })
        })
        .collect()
}

/// Icono de marcador que le va a una estructura (posición en `waypoints::ICONS`).
pub fn icon(id: &str) -> u8 {
    let p = id.rsplit(':').next().unwrap_or(id);
    let has = |words: &[&str]| words.iter().any(|w| p.contains(w));
    if has(&["village", "igloo"]) {
        2
    } else if has(&["portal"]) {
        3
    } else if has(&["mineshaft"]) {
        1
    } else if has(&["ship", "ocean", "monument"]) {
        12
    } else if has(&["treasure"]) {
        9
    } else if has(&["outpost", "bastion", "ancient_city", "trial", "swamp_hut"]) {
        13
    } else if has(&["fortress", "stronghold", "mansion", "end_city", "pyramid", "castle"]) {
        4
    } else {
        7
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_village_is_one_icon() {
        let mut v = Vec::new();
        assert!(add(&mut v, Structure::at("minecraft:village_plains", [0, 70, 0])));
        assert!(!add(&mut v, Structure::at("minecraft:village_plains", [0, 70, 0])));
        assert!(add(&mut v, Structure::at("minecraft:village_plains", [90, 72, 0])), "lejos: otra, de momento");
        assert_eq!(v.len(), 2);
        assert!(add(&mut v, Structure::at("minecraft:village_plains", [45, 71, 10])));
        assert_eq!(v.len(), 1, "el trozo del medio las une");
        assert_eq!(v[0].center(), [45, 71, 5]);
        assert!(add(&mut v, Structure::at("minecraft:ruined_portal", [50, 71, 10])));
        assert!(add(&mut v, Structure::at("minecraft:village_plains", [900, 71, 10])));
        assert_eq!(v.len(), 3);
        assert_eq!(decode(&encode(&v)), v);
        assert_eq!(decode("basura\nx 1 2\n"), vec![]);
    }

    #[test]
    fn icons_fit() {
        assert_eq!(icon("minecraft:village_desert"), 2);
        assert_eq!(icon("minecraft:ruined_portal_ocean"), 3);
        assert_eq!(icon("minecraft:ocean_ruin_cold"), 12);
        assert_eq!(icon("mod:cosa"), 7);
    }
}
