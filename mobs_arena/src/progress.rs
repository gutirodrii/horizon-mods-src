//! Progreso por mundo y criatura (sección 9). Serialización a texto simple, sin dependencias.

use crate::config::{DAYS, ORDER};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreatureProgress {
    /// Días completados (0..=5).
    pub days_completed: u8,
    pub boss_defeated: bool,
}

/// Progreso de un jugador en un mundo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    creatures: BTreeMap<String, CreatureProgress>,
}

impl Default for Progress {
    fn default() -> Self {
        Self::empty()
    }
}

impl Progress {
    pub const fn empty() -> Self {
        Self { creatures: BTreeMap::new() }
    }

    pub fn creature(&self, id: &str) -> CreatureProgress {
        self.creatures.get(id).cloned().unwrap_or_default()
    }

    /// La primera criatura siempre está desbloqueada; las demás cuando se derrota a la anterior.
    pub fn is_unlocked(&self, id: &str) -> bool {
        match ORDER.iter().position(|c| *c == id) {
            Some(0) => true,
            Some(i) => self.creature(ORDER[i - 1]).boss_defeated,
            None => false,
        }
    }

    pub fn is_completed(&self, id: &str) -> bool {
        self.creature(id).boss_defeated
    }

    /// Próximo día jugable (1..=5), o `None` si la criatura ya está completada.
    pub fn next_day(&self, id: &str) -> Option<u8> {
        let c = self.creature(id);
        (!c.boss_defeated).then(|| (c.days_completed + 1).min(DAYS))
    }

    /// ¿Puede jugarse ese día? Solo el siguiente al último completado, o uno ya completado.
    pub fn can_play(&self, id: &str, day: u8) -> bool {
        self.is_unlocked(id) && (1..=DAYS).contains(&day) && day <= self.creature(id).days_completed + 1
    }

    /// Marca un día como superado. Devuelve `true` si con ello se completa la criatura
    /// (jefe del día 5): entonces queda desbloqueada la siguiente.
    pub fn complete_day(&mut self, id: &str, day: u8) -> bool {
        if !self.can_play(id, day) {
            return false;
        }
        let c = self.creatures.entry(id.to_owned()).or_default();
        c.days_completed = c.days_completed.max(day);
        if day == DAYS && !c.boss_defeated {
            c.boss_defeated = true;
            return true;
        }
        false
    }

    /// Fija directamente los días completados de una criatura (comando de pruebas).
    pub fn set_days_completed(&mut self, id: &str, days: u8) {
        let c = self.creatures.entry(id.to_owned()).or_default();
        c.days_completed = days.min(DAYS - 1);
        c.boss_defeated = false;
    }

    /// Marca una criatura como completada del todo (comando de pruebas: desbloquea la siguiente).
    pub fn set_completed(&mut self, id: &str) {
        let c = self.creatures.entry(id.to_owned()).or_default();
        c.days_completed = DAYS;
        c.boss_defeated = true;
    }

    pub fn next_creature(id: &str) -> Option<&'static str> {
        ORDER.iter().position(|c| *c == id).and_then(|i| ORDER.get(i + 1)).copied()
    }

    /// `creatura:dias:jefe;...`
    pub fn encode(&self) -> String {
        self.creatures
            .iter()
            .map(|(id, c)| format!("{id}:{}:{}", c.days_completed, u8::from(c.boss_defeated)))
            .collect::<Vec<_>>()
            .join(";")
    }

    pub fn decode(text: &str) -> Self {
        let mut p = Self::default();
        for entry in text.split(';').filter(|e| !e.is_empty()) {
            let mut it = entry.split(':');
            if let (Some(id), Some(d), Some(b)) = (it.next(), it.next(), it.next()) {
                if let Ok(d) = d.parse::<u8>() {
                    p.creatures.insert(id.to_owned(), CreatureProgress { days_completed: d.min(DAYS), boss_defeated: b == "1" });
                }
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_sequential_and_persistent() {
        let mut p = Progress::default();
        assert!(p.is_unlocked("zombie") && !p.is_unlocked("skeleton"));
        assert!(!p.can_play("zombie", 2));
        assert!(!p.complete_day("zombie", 2));
        for d in 1..=4 {
            assert!(!p.complete_day("zombie", d));
        }
        assert_eq!(p.next_day("zombie"), Some(5));
        assert!(p.can_play("zombie", 1), "los días completados pueden rejugarse");
        assert!(p.complete_day("zombie", 5));
        assert!(p.is_completed("zombie") && p.is_unlocked("skeleton"));
        assert_eq!(p.next_day("zombie"), None);
    }

    #[test]
    fn spider_waits_for_the_skeleton_boss() {
        // Una partida guardada antes de existir la Araña, con el Esqueleto ya vencido.
        assert!(Progress::decode("skeleton:5:1;zombie:5:1").can_play("spider", 1));
        assert!(!Progress::decode("skeleton:4:0;zombie:5:1").is_unlocked("spider"));
        assert_eq!(Progress::next_creature("skeleton"), Some("spider"));
        assert_eq!(Progress::next_creature("spider"), None);
    }

    #[test]
    fn debug_jump_lets_you_play_that_day() {
        let mut p = Progress::default();
        p.set_days_completed("zombie", 3);
        assert!(p.can_play("zombie", 4));
        assert_eq!(p.next_day("zombie"), Some(4));
        assert!(!p.is_completed("zombie"));
    }

    #[test]
    fn roundtrip() {
        let mut p = Progress::default();
        for d in 1..=5 {
            p.complete_day("zombie", d);
        }
        assert_eq!(Progress::decode(&p.encode()), p);
        assert_eq!(Progress::decode("basura;zombie:x:1"), Progress::default());
    }
}
