//! El Diario de Sueños (sección 6): lo que se apunta de cada noche y los Títulos.
use crate::anomaly::Id;
use crate::lucidity;

/// Noches que recuerda el diario (las más antiguas se olvidan).
pub const MAX_ENTRIES: usize = 20;

/// Cómo terminó la noche.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Se agotó el tiempo: amaneció.
    Amanecer,
    /// Murió dentro del sueño.
    Muerte,
    /// El sueño se cortó (salir del juego, comando...).
    Interrumpido,
}

impl Ending {
    fn code(self) -> char {
        match self {
            Ending::Amanecer => 'a',
            Ending::Muerte => 'm',
            Ending::Interrumpido => 'i',
        }
    }

    fn from_code(c: &str) -> Ending {
        match c {
            "a" => Ending::Amanecer,
            "m" => Ending::Muerte,
            _ => Ending::Interrumpido,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Ending::Amanecer => "Amaneció.",
            Ending::Muerte => "Morí en el sueño.",
            Ending::Interrumpido => "El sueño se cortó.",
        }
    }
}

/// Una noche del diario.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub night: u32,
    pub day: i64,
    pub lucidity: u8,
    pub ending: Ending,
    /// Especies detectadas esa noche.
    pub detected: Vec<Id>,
    /// Anomalías que tenía el sueño.
    pub goal: u32,
    /// Mapa del sueño (filas de caracteres), con las anomalías detectadas marcadas `X`.
    pub map: Vec<String>,
}

impl Entry {
    pub fn encode(&self) -> String {
        let codes = self.detected.iter().map(|k| k.to_string()).collect::<Vec<_>>().join(".");
        format!("{}|{}|{}|{}|{}|{}|{}", self.night, self.day, self.lucidity, self.ending.code(), codes, self.map.join("/"), self.goal)
    }

    pub fn decode(text: &str) -> Option<Entry> {
        let mut p = text.split('|');
        let night = p.next()?.parse().ok()?;
        let day = p.next()?.parse().ok()?;
        let lucidity = p.next()?.parse::<u8>().ok()?.min(lucidity::MAX_LEVEL);
        let ending = Ending::from_code(p.next()?);
        // Las noches de versiones anteriores guardaban letras: se quedan sin lista.
        let detected: Vec<Id> = p.next()?.split('.').filter_map(|c| c.parse().ok()).collect();
        let map = p.next().map(|m| m.split('/').filter(|r| !r.is_empty()).map(str::to_owned).collect()).unwrap_or_default();
        let goal = p.next().and_then(|g| g.parse().ok()).unwrap_or(detected.len() as u32);
        Some(Entry { night, day, lucidity, ending, detected, goal, map })
    }
}

/// Lo que cuenta para los Títulos.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub nights: u32,
    pub total_detected: u32,
    pub best_lucidity: u8,
    /// Noches en las que se encontraron todas las anomalías.
    pub perfect: u32,
    /// Especies distintas en el Registro.
    pub species: u32,
    pub creatures: u32,
    pub structures: u32,
}

/// Títulos que se desbloquean completando capítulos del diario: nombre y meta.
pub const TITLES: [(&str, &str); 8] = [
    ("Despertado", "Sueña 3 noches."),
    ("Vigía de Anomalías", "Detecta 25 anomalías."),
    ("Amanecido", "Alcanza la Lucidez 5 en una noche."),
    ("Noche Perfecta", "Encuentra todas las anomalías de un sueño."),
    ("Coleccionista", "Registra 25 especies distintas."),
    ("Archivista", "Registra 75 especies distintas."),
    ("Naturalista Onírico", "Registra 20 criaturas."),
    ("Arquitecto de Nubes", "Registra 15 estructuras."),
];

/// Avance hacia cada título: lo conseguido y la meta.
pub fn title_progress(s: &Stats) -> [(u32, u32); 8] {
    [
        (s.nights, 3),
        (s.total_detected, 25),
        (u32::from(s.best_lucidity), u32::from(lucidity::MAX_LEVEL)),
        (s.perfect, 1),
        (s.species, 25),
        (s.species, 75),
        (s.creatures, 20),
        (s.structures, 15),
    ]
}

/// Títulos ganados (un bit por título de [`TITLES`]).
pub fn earned_titles(s: &Stats) -> u16 {
    title_progress(s).iter().enumerate().filter(|(_, (have, goal))| have >= goal).fold(0, |bits, (i, _)| bits | (1 << i))
}

/// Nombres de los títulos de `bits`.
pub fn title_names(bits: u16) -> Vec<&'static str> {
    TITLES.iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).map(|(_, t)| t.0).collect()
}

/// Marca con `X` las celdas de las anomalías detectadas en el mapa base.
pub fn mark_map(map: &[String], cells: &[(usize, usize)]) -> Vec<String> {
    map.iter()
        .enumerate()
        .map(|(row, line)| {
            line.chars()
                .enumerate()
                .map(|(col, c)| if c != 'H' && cells.contains(&(col, row)) { 'X' } else { c })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Entry {
        Entry { night: 2, day: 14, lucidity: 3, ending: Ending::Muerte, detected: vec![3, 2004], goal: 6, map: vec!["_#H".into(), "~^X".into()] }
    }

    #[test]
    fn entry_roundtrip() {
        let e = entry();
        assert_eq!(Entry::decode(&e.encode()), Some(e));
        assert_eq!(Entry::decode("roto"), None);
    }

    #[test]
    fn old_entries_still_load() {
        // Formato anterior: letras por anomalía y sin meta.
        let e = Entry::decode("4|9|2|a|pare|_#H/~^X").expect("se lee");
        assert_eq!((e.night, e.lucidity, e.ending), (4, 2, Ending::Amanecer));
        assert!(e.detected.is_empty());
        assert_eq!(e.map.len(), 2);
    }

    #[test]
    fn titles() {
        assert_eq!(earned_titles(&Stats::default()), 0);
        assert_eq!(earned_titles(&Stats { nights: 3, ..Default::default() }), 1);
        let all = Stats { nights: 3, total_detected: 25, best_lucidity: 5, perfect: 1, species: 75, creatures: 20, structures: 15 };
        assert_eq!(earned_titles(&all), 0xFF);
        assert_eq!(title_names(0b101), vec!["Despertado", "Amanecido"]);
    }

    #[test]
    fn marks_anomalies_but_not_the_bed() {
        let map = vec!["H#".to_owned(), "##".to_owned()];
        assert_eq!(mark_map(&map, &[(0, 0), (1, 1)]), vec!["H#".to_owned(), "#X".to_owned()]);
    }
}
