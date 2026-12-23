//! Textos en el idioma del jugador. Se leen del juego una vez y se guardan aquí hasta que se vuelve a
//! abrir el mapa o se recargan los recursos.
use crate::colors;
use mod_api::ClientHost;
use std::cell::RefCell;
use std::collections::HashMap;

const PREFIX: &str = "world_map_waypoints.";

#[derive(Default)]
pub struct Lang {
    cache: RefCell<HashMap<String, Option<String>>>,
}

impl Lang {
    /// Olvida lo leído (cambió el idioma).
    pub fn refresh(&mut self) {
        self.cache.borrow_mut().clear();
    }

    /// Un texto por su clave completa; `None` si no hay traducción.
    fn raw(&self, host: &dyn ClientHost, key: &str) -> Option<String> {
        if let Some(t) = self.cache.borrow().get(key) {
            return t.clone();
        }
        let t = host.translate(key).filter(|t| !t.is_empty() && t != key);
        self.cache.borrow_mut().insert(key.to_owned(), t.clone());
        t
    }

    /// Un texto del mod.
    pub fn get(&self, host: &dyn ClientHost, key: &str) -> String {
        self.raw(host, &format!("{PREFIX}{key}")).unwrap_or_else(|| key.to_owned())
    }

    /// Un texto del mod con su `%s`.
    pub fn with(&self, host: &dyn ClientHost, key: &str, value: &str) -> String {
        self.get(host, key).replacen("%s", value, 1)
    }

    pub fn dimension(&self, host: &dyn ClientHost, id: &str) -> String {
        let own = id.strip_prefix("minecraft:").and_then(|p| self.raw(host, &format!("{PREFIX}dimension.{p}")));
        own.or_else(|| self.raw(host, &format!("dimension.{}", id.replace(':', ".")))).unwrap_or_else(|| colors::biome_name(id))
    }

    pub fn biome(&self, host: &dyn ClientHost, id: &str) -> String {
        self.raw(host, &format!("biome.{}", id.replace(':', ".").replace('/', "."))).unwrap_or_else(|| colors::biome_name(id))
    }

    pub fn structure(&self, host: &dyn ClientHost, id: &str) -> String {
        structure_key(id).and_then(|k| self.raw(host, &format!("{PREFIX}structure.{k}"))).unwrap_or_else(|| colors::biome_name(id))
    }
}

/// Las variantes de vanilla comparten nombre: `village_plains` → `village`.
pub fn structure_key(id: &str) -> Option<&str> {
    let p = id.strip_prefix("minecraft:")?;
    let family = ["village", "ruined_portal", "mineshaft", "shipwreck", "ocean_ruin"];
    Some(family.into_iter().find(|f| p.starts_with(f)).unwrap_or(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(json: &str) -> Vec<(&str, &str)> {
        json.lines()
            .filter_map(|l| {
                let (k, v) = l.trim().trim_end_matches(',').split_once("\": \"")?;
                Some((k.trim_start_matches('"'), v.trim_end_matches('"')))
            })
            .collect()
    }

    #[test]
    fn both_languages_have_every_text() {
        let es = keys(include_str!("../assets/world_map_waypoints/lang/es_es.json"));
        let en = keys(include_str!("../assets/world_map_waypoints/lang/en_us.json"));
        assert!(es.len() > 100);
        for (a, b) in es.iter().zip(&en) {
            assert_eq!(a.0, b.0);
            assert_eq!(a.1.matches("%s").count(), b.1.matches("%s").count(), "{}", a.0);
        }
        assert_eq!(es.len(), en.len());
        let has = |k: &str| es.iter().any(|e| e.0 == format!("{PREFIX}{k}"));
        // Todo lo que pide el código existe.
        for src in [include_str!("ui.rs"), include_str!("client.rs"), include_str!("hud.rs"), include_str!("lib.rs")] {
            for call in ["t(\"", "tip(\"", "lang.get(host, \"", "lang.with(host, \"", "Err(\"", "tf(\""] {
                for part in src.split(call).skip(1) {
                    let k = part.split('"').next().unwrap_or("");
                    if !k.is_empty() && k.chars().all(|c| c.is_ascii_lowercase() || c == '.' || c == '_') {
                        assert!(has(k), "falta «{k}»");
                    }
                }
            }
        }
        for i in crate::waypoints::ICONS {
            assert!(has(&format!("icon.{i}")));
        }
    }

    #[test]
    fn structure_variants_share_a_name() {
        assert_eq!(structure_key("minecraft:village_snowy"), Some("village"));
        assert_eq!(structure_key("minecraft:end_city"), Some("end_city"));
        assert_eq!(structure_key("mod:village"), None);
    }
}
