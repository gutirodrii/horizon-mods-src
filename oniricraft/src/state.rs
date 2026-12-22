//! Lo que se guarda de cada jugador entre noches (en sus datos persistentes, como texto): el
//! Registro de anomalías, la experiencia de soñador, el diario y el Peso.
use std::collections::BTreeMap;

use crate::anomaly::{self, Category, Id};
use crate::journal::{self, Entry, Stats};
use crate::level;
use crate::peso::Peso;

/// Un sueño en curso, por si el juego se cierra con el jugador dentro.
#[derive(Clone, Debug, PartialEq)]
pub struct Active {
    /// Id del nivel del sueño.
    pub level: String,
    /// Dimensión y posición a las que vuelve al despertar.
    pub dim: String,
    pub pos: [f64; 3],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerState {
    /// Fragmentos de lucidez conservados por la Máscara para la próxima noche.
    pub carry: u32,
    pub peso: Peso,
    /// Tiempo de juego en el que caduca el Peso.
    pub peso_until: i64,
    pub nights: u32,
    pub total_detected: u32,
    pub best_lucidity: u8,
    /// Títulos ganados (bits de [`journal::TITLES`]).
    pub titles: u16,
    /// Experiencia de soñador.
    pub xp: u32,
    /// Noches en las que se encontraron todas las anomalías.
    pub perfect: u32,
    /// El Registro: veces que se ha detectado cada especie.
    pub registry: BTreeMap<Id, u32>,
    /// Mobs del último sueño (las Sombras del Peso los imitan).
    pub dream_mobs: Vec<String>,
    pub journal: Vec<Entry>,
    pub active: Option<Active>,
}

/// Lo que cambió al apuntar una noche.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NightResult {
    pub xp: u32,
    pub level_before: u32,
    pub level_after: u32,
    pub new_species: Vec<Id>,
    pub new_titles: Vec<&'static str>,
}

fn clean_id(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '/' | '-'))
}

impl PlayerState {
    /// Líneas de texto del estado. `with_active`: incluye el sueño en curso (no hace falta en el cliente).
    pub fn lines(&self, with_active: bool) -> Vec<String> {
        let mut out = vec!["v2".to_owned()];
        out.push(format!("c{}", self.carry));
        out.push(format!("w{},{}", self.peso.index(), self.peso_until));
        out.push(format!("n{},{},{},{}", self.nights, self.total_detected, self.best_lucidity, self.titles));
        out.push(format!("x{},{}", self.xp, self.perfect));
        // El Registro, en trozos cortos (cada línea viaja en un paquete de texto limitado).
        let entries: Vec<String> = self.registry.iter().map(|(id, n)| format!("{id}:{n}")).collect();
        for chunk in entries.chunks(64) {
            out.push(format!("r{}", chunk.join(",")));
        }
        if !self.dream_mobs.is_empty() {
            out.push(format!("m{}", self.dream_mobs.join(",")));
        }
        if let (Some(a), true) = (&self.active, with_active) {
            out.push(format!("a{}|{}|{},{},{}", a.level, a.dim, a.pos[0], a.pos[1], a.pos[2]));
        }
        for e in &self.journal {
            out.push(format!("j{}", e.encode()));
        }
        out
    }

    pub fn encode(&self) -> String {
        let mut out = self.lines(true).join("\n");
        out.push('\n');
        out
    }

    pub fn decode(text: &str) -> PlayerState {
        Self::from_lines(text.lines())
    }

    pub fn from_lines<'a>(lines: impl Iterator<Item = &'a str>) -> PlayerState {
        let mut s = PlayerState::default();
        for line in lines {
            let (tag, body) = line.split_at(line.char_indices().nth(1).map_or(line.len(), |(i, _)| i));
            let nums = |b: &str| b.split(',').map(|v| v.trim().parse::<i64>().unwrap_or(0)).collect::<Vec<_>>();
            match tag {
                "c" => s.carry = body.parse().unwrap_or(0),
                "w" => {
                    let v = nums(body);
                    s.peso = Peso::from_index(v.first().copied().unwrap_or(0).clamp(0, 4) as u8);
                    s.peso_until = v.get(1).copied().unwrap_or(0);
                }
                "n" => {
                    let v = nums(body);
                    let at = |i: usize| v.get(i).copied().unwrap_or(0).max(0);
                    s.nights = at(0) as u32;
                    s.total_detected = at(1) as u32;
                    s.best_lucidity = at(2).min(5) as u8;
                    s.titles = at(3).min(i64::from(u16::MAX)) as u16;
                }
                "x" => {
                    let v = nums(body);
                    s.xp = v.first().copied().unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32;
                    s.perfect = v.get(1).copied().unwrap_or(0).max(0) as u32;
                }
                "r" => {
                    for pair in body.split(',') {
                        let Some((id, n)) = pair.split_once(':') else { continue };
                        let (Ok(id), Ok(n)) = (id.parse::<Id>(), n.parse::<u32>()) else { continue };
                        if n > 0 && anomaly::species(id).is_some() {
                            s.registry.insert(id, n);
                        }
                    }
                }
                "m" => s.dream_mobs = body.split(',').filter(|m| clean_id(m)).map(str::to_owned).collect(),
                "a" => {
                    let mut p = body.split('|');
                    let (Some(level), Some(dim), Some(pos)) = (p.next(), p.next(), p.next()) else { continue };
                    let v: Vec<f64> = pos.split(',').filter_map(|x| x.parse().ok()).collect();
                    if clean_id(level) && clean_id(dim) && v.len() == 3 && v.iter().all(|x| x.is_finite()) {
                        s.active = Some(Active { level: level.to_owned(), dim: dim.to_owned(), pos: [v[0], v[1], v[2]] });
                    }
                }
                "j" => {
                    if let Some(e) = Entry::decode(body) {
                        s.journal.push(e);
                    }
                }
                _ => {}
            }
        }
        let extra = s.journal.len().saturating_sub(journal::MAX_ENTRIES);
        s.journal.drain(..extra);
        s
    }

    pub fn level(&self) -> u32 {
        level::level(self.xp)
    }

    /// Especies registradas de una categoría.
    pub fn found_in(&self, category: Category) -> u32 {
        self.registry.keys().filter(|id| anomaly::species(**id).is_some_and(|s| s.category == category)).count() as u32
    }

    pub fn stats(&self) -> Stats {
        Stats {
            nights: self.nights,
            total_detected: self.total_detected,
            best_lucidity: self.best_lucidity,
            perfect: self.perfect,
            species: self.registry.len() as u32,
            creatures: self.found_in(Category::Criatura),
            structures: self.found_in(Category::Estructura),
        }
    }

    /// Apunta una noche: el diario, el Registro, la experiencia y los títulos.
    pub fn record_night(&mut self, entry: Entry) -> NightResult {
        let mut result = NightResult { level_before: self.level(), xp: level::NIGHT_XP, ..Default::default() };
        for id in &entry.detected {
            let Some(species) = anomaly::species(*id) else { continue };
            let seen = self.registry.entry(*id).or_insert(0);
            let factor = if *seen == 0 { level::NEW_SPECIES_FACTOR } else { 1 };
            if *seen == 0 {
                result.new_species.push(*id);
            }
            *seen += 1;
            result.xp += species.rarity.xp() * factor;
        }
        if entry.goal > 0 && entry.detected.len() as u32 >= entry.goal {
            self.perfect += 1;
            result.xp += level::PERFECT_XP;
        }
        self.xp = self.xp.saturating_add(result.xp);
        self.nights += 1;
        self.total_detected += entry.detected.len() as u32;
        self.best_lucidity = self.best_lucidity.max(entry.lucidity);
        self.journal.push(entry);
        let extra = self.journal.len().saturating_sub(journal::MAX_ENTRIES);
        self.journal.drain(..extra);
        let earned = journal::earned_titles(&self.stats());
        result.new_titles = journal::title_names(earned & !self.titles);
        self.titles |= earned;
        result.level_after = self.level();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Ending;

    /// Las primeras `n` especies del catálogo.
    fn ids(n: usize) -> Vec<Id> {
        anomaly::catalog().iter().take(n).map(|s| s.id).collect()
    }

    fn entry(n: u32, detected: Vec<Id>, lucidity: u8, goal: u32) -> Entry {
        Entry { night: n, day: 1, lucidity, ending: Ending::Amanecer, detected, goal, map: vec![] }
    }

    #[test]
    fn roundtrip() {
        let mut s = PlayerState {
            carry: 2,
            peso: Peso::Sombras,
            peso_until: 48_000,
            dream_mobs: vec!["minecraft:zombie".into()],
            active: Some(Active { level: "oniricraft:sueno/abc_1".into(), dim: "minecraft:overworld".into(), pos: [1.5, 64.0, -3.25] }),
            ..Default::default()
        };
        s.record_night(entry(1, ids(3), 2, 6));
        assert_eq!(PlayerState::decode(&s.encode()), s);
        assert_eq!(PlayerState::decode(""), PlayerState::default());
        // Lo que viaja al cliente no lleva el sueño en curso.
        let client = PlayerState::from_lines(s.lines(false).iter().map(String::as_str));
        assert_eq!(client.active, None);
        assert_eq!(client.registry, s.registry);
    }

    #[test]
    fn old_saves_keep_their_counters() {
        let s = PlayerState::decode("v1\nc1\nw0,0\nn4,9,2,1\nj4|9|2|a|pare|_#H\n");
        assert_eq!((s.carry, s.nights, s.total_detected, s.best_lucidity, s.titles), (1, 4, 9, 2, 1));
        assert_eq!(s.journal.len(), 1);
        assert_eq!(s.xp, 0);
    }

    #[test]
    fn lines_fit_in_a_packet() {
        let mut s = PlayerState::default();
        for sp in anomaly::catalog() {
            s.registry.insert(sp.id, 123);
        }
        assert!(s.lines(false).iter().all(|l| l.len() < 2000));
        assert_eq!(PlayerState::decode(&s.encode()).registry.len(), anomaly::catalog().len());
    }

    #[test]
    fn new_species_are_worth_double() {
        let mut s = PlayerState::default();
        let first = s.record_night(entry(1, ids(2), 1, 6));
        assert_eq!(first.new_species.len(), 2);
        let again = s.record_night(entry(2, ids(2), 1, 6));
        assert!(again.new_species.is_empty());
        assert_eq!(first.xp - level::NIGHT_XP, (again.xp - level::NIGHT_XP) * level::NEW_SPECIES_FACTOR);
        assert_eq!(s.registry[&ids(1)[0]], 2);
        assert_eq!(s.total_detected, 4);
    }

    #[test]
    fn finding_everything_is_a_perfect_night() {
        let mut s = PlayerState::default();
        let r = s.record_night(entry(1, ids(4), 1, 4));
        assert_eq!(s.perfect, 1);
        assert!(r.new_titles.contains(&"Noche Perfecta"));
        assert!(r.level_after >= r.level_before);
        assert_eq!(s.level(), level::level(s.xp));
    }

    #[test]
    fn nights_unlock_titles_once() {
        let mut s = PlayerState::default();
        assert!(s.record_night(entry(1, vec![], 0, 5)).new_titles.is_empty());
        assert!(s.record_night(entry(2, vec![], 0, 5)).new_titles.is_empty());
        assert_eq!(s.record_night(entry(3, vec![], 0, 5)).new_titles, vec!["Despertado"]);
        assert!(s.record_night(entry(4, vec![], 0, 5)).new_titles.is_empty());
        let r = s.record_night(entry(5, ids(30), 5, 40));
        assert_eq!(r.new_titles, vec!["Vigía de Anomalías", "Amanecido", "Coleccionista", "Naturalista Onírico"]);
    }

    #[test]
    fn journal_is_capped() {
        let mut s = PlayerState::default();
        for n in 0..30 {
            s.record_night(entry(n, vec![], 0, 5));
        }
        assert_eq!(s.journal.len(), journal::MAX_ENTRIES);
        assert_eq!(s.journal[0].night, 10);
    }
}
