//! El «Inconsciente» (sección 2.1): registro silencioso de las últimas jornadas del jugador.
//!
//! Se guarda por días de juego en los datos persistentes del jugador, como texto, y se resume
//! al dormir para construir el sueño.
use std::collections::{BTreeMap, BTreeSet};

/// Ticks de una jornada y de una hora de Minecraft.
pub const DAY_TICKS: i64 = 24_000;
pub const HOUR_TICKS: i64 = 1_000;
/// Bloques minados a partir de los cuales aparecen zonas de ese material.
pub const MINED_THRESHOLD: u32 = 50;
/// Objetos perdidos que se recuerdan (para «La Lluvia de Ayer»).
pub const LOST_MAX: usize = 16;
/// Tope por contador, para que un día no crezca sin límite.
const COUNT_CAP: u32 = 1_000_000;
/// Tope de entradas distintas por mapa en un día (biomas, mobs, bloques).
const KINDS_CAP: usize = 64;

/// Lo registrado en una jornada.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DayLog {
    pub day: i64,
    pub mined: BTreeMap<String, u32>,
    pub biomes: BTreeMap<String, u32>,
    pub mobs_seen: BTreeMap<String, u32>,
    pub mobs_killed: BTreeMap<String, u32>,
    pub damage: f32,
    pub players: BTreeSet<String>,
}

/// Historial completo de un jugador.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    pub days: Vec<DayLog>,
    /// Tiempo de juego (`game_time`) de la última vez que durmió; `None` si nunca.
    pub last_sleep: Option<i64>,
    /// Objetos perdidos al morir, el más reciente al final.
    pub lost: Vec<String>,
}

/// Lo que el sueño usa del historial (sección 2.1, columna «Efecto en el sueño»).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// Bloques minados más de [`MINED_THRESHOLD`] veces, del más minado al menos.
    pub mined: Vec<(String, u32)>,
    /// Biomas visitados, del más frecuente al menos.
    pub biomes: Vec<String>,
    /// Mobs vistos o matados con su peso (matar pesa más), del más presente al menos.
    pub mobs: Vec<(String, u32)>,
    /// Daño recibido en total.
    pub damage: f32,
    /// Otros jugadores encontrados.
    pub players: Vec<String>,
    /// Horas de juego sin dormir.
    pub awake_hours: u32,
    /// Objetos perdidos que se recuerdan.
    pub lost: Vec<String>,
}

fn bump(map: &mut BTreeMap<String, u32>, key: &str, by: u32) {
    if let Some(v) = map.get_mut(key) {
        *v = v.saturating_add(by).min(COUNT_CAP);
    } else if map.len() < KINDS_CAP {
        map.insert(key.to_owned(), by.min(COUNT_CAP));
    }
}

/// Un nombre seguro para el formato de texto (ids de Minecraft y nombres de jugador).
fn clean(name: &str) -> Option<String> {
    let ok = !name.is_empty()
        && name.len() <= 96
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '/' | '-'));
    ok.then(|| name.to_owned())
}

impl History {
    /// La jornada `day`, creándola si no existe y olvidando las que quedan fuera de las `keep` últimas.
    pub fn day_mut(&mut self, day: i64, keep: usize) -> &mut DayLog {
        // Una jornada ya olvidada (el tiempo retrocedió con /time) se apunta en la más reciente.
        let newest = self.days.iter().map(|d| d.day).max().unwrap_or(day);
        let day = if day <= newest - keep.max(1) as i64 { newest } else { day };
        if !self.days.iter().any(|d| d.day == day) {
            self.days.push(DayLog { day, ..Default::default() });
            self.days.sort_by_key(|d| d.day);
        }
        self.prune(day, keep);
        let i = self.days.iter().position(|d| d.day == day).unwrap_or(0);
        &mut self.days[i]
    }

    /// Olvida las jornadas anteriores a las `keep` últimas (contando la de hoy).
    pub fn prune(&mut self, today: i64, keep: usize) {
        let keep = keep.max(1) as i64;
        // Contra la jornada más reciente que se conozca (un día anterior no borra los nuevos).
        let newest = self.days.iter().map(|d| d.day).max().unwrap_or(today).max(today);
        self.days.retain(|d| d.day > newest - keep);
    }

    pub fn record_mined(&mut self, day: i64, keep: usize, block: &str) {
        if let Some(b) = clean(block) {
            bump(&mut self.day_mut(day, keep).mined, &b, 1);
        }
    }

    pub fn record_biome(&mut self, day: i64, keep: usize, biome: &str) {
        if let Some(b) = clean(biome) {
            bump(&mut self.day_mut(day, keep).biomes, &b, 1);
        }
    }

    pub fn record_seen(&mut self, day: i64, keep: usize, kind: &str) {
        if let Some(k) = clean(kind) {
            bump(&mut self.day_mut(day, keep).mobs_seen, &k, 1);
        }
    }

    pub fn record_kill(&mut self, day: i64, keep: usize, kind: &str) {
        if let Some(k) = clean(kind) {
            bump(&mut self.day_mut(day, keep).mobs_killed, &k, 1);
        }
    }

    pub fn record_damage(&mut self, day: i64, keep: usize, amount: f32) {
        if amount.is_finite() && amount > 0.0 {
            let d = self.day_mut(day, keep);
            d.damage = (d.damage + amount).min(1.0e6);
        }
    }

    pub fn record_player(&mut self, day: i64, keep: usize, name: &str) {
        if let Some(n) = clean(name) {
            let d = self.day_mut(day, keep);
            if d.players.len() < KINDS_CAP {
                d.players.insert(n);
            }
        }
    }

    /// Objetos perdidos (al morir): se recuerdan los últimos [`LOST_MAX`] distintos.
    pub fn record_lost<'a>(&mut self, items: impl IntoIterator<Item = &'a str>) {
        for item in items {
            let Some(i) = clean(item) else { continue };
            self.lost.retain(|x| *x != i);
            self.lost.push(i);
        }
        let extra = self.lost.len().saturating_sub(LOST_MAX);
        self.lost.drain(..extra);
    }

    pub fn mark_slept(&mut self, game_time: i64) {
        self.last_sleep = Some(game_time);
    }

    /// Resumen de las `keep` últimas jornadas hasta `today`, con `game_time` para las horas sin dormir.
    pub fn summary(&self, today: i64, keep: usize, game_time: i64) -> Summary {
        let keep = keep.max(1) as i64;
        let days: Vec<&DayLog> = self.days.iter().filter(|d| d.day > today - keep && d.day <= today).collect();
        let mut mined: BTreeMap<String, u32> = BTreeMap::new();
        let mut biomes: BTreeMap<String, u32> = BTreeMap::new();
        let mut mobs: BTreeMap<String, u32> = BTreeMap::new();
        let mut players = BTreeSet::new();
        let mut damage = 0.0;
        for d in &days {
            for (k, v) in &d.mined {
                *mined.entry(k.clone()).or_default() += v;
            }
            for (k, v) in &d.biomes {
                *biomes.entry(k.clone()).or_default() += v;
            }
            for (k, v) in &d.mobs_seen {
                *mobs.entry(k.clone()).or_default() += v;
            }
            for (k, v) in &d.mobs_killed {
                *mobs.entry(k.clone()).or_default() += v.saturating_mul(3);
            }
            players.extend(d.players.iter().cloned());
            damage += d.damage;
        }
        let sorted = |m: BTreeMap<String, u32>| {
            let mut v: Vec<(String, u32)> = m.into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            v
        };
        let awake_hours = match self.last_sleep {
            Some(t) => ((game_time - t).max(0) / HOUR_TICKS) as u32,
            // Nunca ha dormido: cuenta desde la jornada más antigua que se recuerda.
            None => days.first().map_or(0, |d| ((today - d.day + 1).max(0) * 24) as u32),
        };
        Summary {
            mined: sorted(mined).into_iter().filter(|(_, n)| *n > MINED_THRESHOLD).collect(),
            biomes: sorted(biomes).into_iter().map(|(b, _)| b).collect(),
            mobs: sorted(mobs),
            damage,
            players: players.into_iter().collect(),
            awake_hours,
            lost: self.lost.clone(),
        }
    }

    /// Texto que se guarda en los datos del jugador.
    pub fn encode(&self) -> String {
        let mut out = String::from("v1\n");
        if let Some(t) = self.last_sleep {
            out.push_str(&format!("L{t}\n"));
        }
        if !self.lost.is_empty() {
            out.push_str(&format!("X{}\n", self.lost.join(",")));
        }
        let map = |m: &BTreeMap<String, u32>| m.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",");
        for d in &self.days {
            out.push_str(&format!(
                "D{}|m:{}|b:{}|s:{}|k:{}|h:{}|p:{}\n",
                d.day,
                map(&d.mined),
                map(&d.biomes),
                map(&d.mobs_seen),
                map(&d.mobs_killed),
                d.damage,
                d.players.iter().cloned().collect::<Vec<_>>().join(","),
            ));
        }
        out
    }

    /// Lee lo que escribe [`encode`](Self::encode); lo que no entienda lo ignora.
    pub fn decode(text: &str) -> History {
        let mut h = History::default();
        for line in text.lines() {
            if let Some(t) = line.strip_prefix('L') {
                h.last_sleep = t.trim().parse().ok();
            } else if let Some(items) = line.strip_prefix('X') {
                h.lost = items.split(',').filter_map(clean).collect();
            } else if let Some(rest) = line.strip_prefix('D') {
                let mut parts = rest.split('|');
                let Some(day) = parts.next().and_then(|d| d.parse().ok()) else { continue };
                let mut log = DayLog { day, ..Default::default() };
                for part in parts {
                    let Some((tag, body)) = part.split_once(':') else { continue };
                    let read_map = |m: &mut BTreeMap<String, u32>| {
                        for entry in body.split(',') {
                            if let Some((k, v)) = entry.rsplit_once('=') {
                                if let (Some(k), Ok(v)) = (clean(k), v.parse::<u32>()) {
                                    m.insert(k, v.min(COUNT_CAP));
                                }
                            }
                        }
                    };
                    match tag {
                        "m" => read_map(&mut log.mined),
                        "b" => read_map(&mut log.biomes),
                        "s" => read_map(&mut log.mobs_seen),
                        "k" => read_map(&mut log.mobs_killed),
                        "h" => log.damage = body.parse::<f32>().ok().filter(|d| d.is_finite()).unwrap_or(0.0),
                        "p" => log.players = body.split(',').filter_map(clean).collect(),
                        _ => {}
                    }
                }
                h.days.retain(|d| d.day != day);
                h.days.push(log);
            }
        }
        h.days.sort_by_key(|d| d.day);
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_last_days() {
        let mut h = History::default();
        for day in 0..10 {
            h.record_mined(day, 3, "minecraft:stone");
        }
        let days: Vec<i64> = h.days.iter().map(|d| d.day).collect();
        assert_eq!(days, vec![7, 8, 9]);
    }

    #[test]
    fn summary_filters_mined_and_orders() {
        let mut h = History::default();
        for _ in 0..60 {
            h.record_mined(5, 3, "minecraft:stone");
        }
        for _ in 0..10 {
            h.record_mined(5, 3, "minecraft:dirt");
        }
        for _ in 0..80 {
            h.record_mined(4, 3, "minecraft:deepslate");
        }
        h.record_seen(5, 3, "minecraft:cow");
        h.record_kill(5, 3, "minecraft:zombie");
        h.record_biome(5, 3, "minecraft:plains");
        h.record_biome(5, 3, "minecraft:plains");
        h.record_biome(5, 3, "minecraft:desert");
        h.record_damage(5, 3, 7.5);
        h.record_player(5, 3, "Alex");
        let s = h.summary(5, 3, 5 * DAY_TICKS);
        assert_eq!(s.mined, vec![("minecraft:deepslate".to_owned(), 80), ("minecraft:stone".to_owned(), 60)]);
        assert_eq!(s.biomes, vec!["minecraft:plains", "minecraft:desert"]);
        assert_eq!(s.mobs[0].0, "minecraft:zombie");
        assert_eq!(s.damage, 7.5);
        assert_eq!(s.players, vec!["Alex"]);
    }

    #[test]
    fn awake_hours_from_last_sleep() {
        let mut h = History::default();
        h.mark_slept(10_000);
        let s = h.summary(0, 3, 10_000 + 30 * HOUR_TICKS);
        assert_eq!(s.awake_hours, 30);
    }

    #[test]
    fn lost_items_are_unique_and_capped() {
        let mut h = History::default();
        h.record_lost(["minecraft:diamond", "minecraft:stick", "minecraft:diamond"]);
        assert_eq!(h.lost, vec!["minecraft:stick", "minecraft:diamond"]);
        let many: Vec<String> = (0..40).map(|i| format!("minecraft:item_{i}")).collect();
        h.record_lost(many.iter().map(String::as_str));
        assert_eq!(h.lost.len(), LOST_MAX);
        assert_eq!(h.lost.last().map(String::as_str), Some("minecraft:item_39"));
    }

    #[test]
    fn rejects_unsafe_names() {
        let mut h = History::default();
        h.record_player(1, 3, "bad|name");
        h.record_mined(1, 3, "a,b");
        assert!(h.days.iter().all(|d| d.players.is_empty() && d.mined.is_empty()));
    }

    #[test]
    fn encode_roundtrip() {
        let mut h = History::default();
        h.mark_slept(1234);
        h.record_lost(["minecraft:iron_sword"]);
        h.record_mined(2, 3, "minecraft:stone");
        h.record_kill(2, 3, "minecraft:skeleton");
        h.record_seen(3, 3, "minecraft:pig");
        h.record_biome(3, 3, "minecraft:forest");
        h.record_damage(3, 3, 4.25);
        h.record_player(3, 3, "Steve");
        let back = History::decode(&h.encode());
        assert_eq!(back, h);
        assert_eq!(History::decode("basura\nD|x"), History::default());
    }
}
