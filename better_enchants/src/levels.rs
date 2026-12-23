//! Los números de cada encantamiento (puro): los que `data` pone en el juego y los que enseñan las
//! descripciones.

/// Un encantamiento que el mod sube: su nombre en `minecraft:` y sus niveles máximos.
pub struct Raised {
    pub name: &'static str,
    pub vanilla: u32,
    pub max: u32,
}

const fn raised(name: &'static str, vanilla: u32, max: u32) -> Raised {
    Raised { name, vanilla, max }
}

pub const RAISED: &[Raised] = &[
    raised("sharpness", 5, 10),
    raised("smite", 5, 10),
    raised("bane_of_arthropods", 5, 10),
    raised("impaling", 5, 10),
    raised("power", 5, 10),
    raised("density", 5, 10),
    raised("breach", 4, 6),
    raised("fire_aspect", 2, 4),
    raised("knockback", 2, 3),
    raised("punch", 2, 4),
    raised("sweeping_edge", 3, 5),
    raised("piercing", 4, 6),
    raised("quick_charge", 3, 4),
    raised("looting", 3, 5),
    raised("protection", 4, 8),
    raised("fire_protection", 4, 8),
    raised("blast_protection", 4, 8),
    raised("projectile_protection", 4, 8),
    raised("feather_falling", 4, 8),
    raised("thorns", 3, 5),
    raised("respiration", 3, 5),
    raised("unbreaking", 3, 6),
    raised("efficiency", 5, 8),
    raised("fortune", 3, 5),
    raised("luck_of_the_sea", 3, 5),
];

/// Lo que sube el mod de `id` (`minecraft:sharpness`).
pub fn raised_by(id: &str) -> Option<&'static Raised> {
    let name = id.strip_prefix("minecraft:")?;
    RAISED.iter().find(|r| r.name == name)
}

/// Si `level` de `id` pasa del máximo vanilla.
pub fn above_vanilla(id: &str, level: u32) -> bool {
    raised_by(id).is_some_and(|r| level > r.vanilla)
}

/// El recargo del yunque por los trabajos anteriores de `stack`.
pub fn repair_cost(stack: &mod_api::ItemStack) -> i32 {
    match stack.components().and_then(|c| c.as_nbt().get(&"minecraft:repair_cost".into()).cloned()) {
        Some(mod_api::Tag::Int(cost)) => cost,
        _ => 0,
    }
}

/// `minecraft:linear`.
fn linear(base: f64, per_level: f64, level: u32) -> f64 {
    base + per_level * (f64::from(level) - 1.0)
}

/// El daño del primer nivel y lo que suma cada uno de los siguientes, en los que el mod cambia.
/// El de Densidad es por bloque caído.
pub fn damage_steps(name: &str) -> Option<(f64, f64)> {
    Some(match name {
        "sharpness" => (1.0, 1.0),
        "smite" | "bane_of_arthropods" | "impaling" => (3.0, 3.0),
        "power" => (1.0, 0.75),
        "density" => (0.75, 0.75),
        _ => return None,
    })
}

/// Lo que suma al daño del golpe (o de la flecha, para Poder) cada encantamiento de daño.
pub fn damage(name: &str, level: u32) -> Option<f64> {
    if level == 0 || name == "density" {
        return None;
    }
    damage_steps(name).map(|(base, step)| linear(base, step, level))
}

/// Una flecha a plena carga sin crítico: daño base 2 por su velocidad, 3, redondeado hacia arriba.
pub fn full_draw_arrow(power: u32) -> f64 {
    ((2.0 + damage("power", power).unwrap_or(0.0)) * 3.0).ceil()
}

/// Puntos de protección por nivel (cada punto es un 4 % menos de daño).
pub const PROTECTIONS: [(&str, u32); 5] = [
    ("protection", 1),
    ("fire_protection", 2),
    ("blast_protection", 2),
    ("projectile_protection", 2),
    ("feather_falling", 3),
];

/// Los puntos en los que vanilla deja de contar.
pub const VANILLA_CAP: u32 = 20;

/// El daño que sigue pasando con `points` de protección. Hasta 20 puntos es la fórmula vanilla
/// (20 % en el tope); a partir de ahí cada punto sigue contando, sin llegar nunca a 0.
pub fn damage_left(points: u32) -> f64 {
    if points <= VANILLA_CAP {
        1.0 - f64::from(points) / 25.0
    } else {
        4.0 / f64::from(points)
    }
}

/// Por cuánto se multiplica un daño al que vanilla ya aplicó su protección con tope.
pub fn beyond_cap(points: u32) -> f32 {
    f32::from(u16::try_from(VANILLA_CAP).unwrap_or(20)) / points.max(VANILLA_CAP) as f32
}

/// Un número como los del juego: hasta dos decimales, sin ceros de sobra.
pub fn number(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// La clave de traducción y el número que explican lo que hace `level` de `name`, si tiene uno.
pub fn effect(name: &str, level: u32) -> Option<(&'static str, String)> {
    if level == 0 {
        return None;
    }
    if let Some(value) = damage(name, level) {
        let key = match name {
            "smite" => "better_enchants.effect.undead",
            "bane_of_arthropods" => "better_enchants.effect.arthropods",
            "impaling" => "better_enchants.effect.aquatic",
            "power" => return Some(("better_enchants.effect.arrow", number(value * 3.0))),
            _ => "better_enchants.effect.damage",
        };
        return Some((key, number(value)));
    }
    if let Some((_, points)) = PROTECTIONS.iter().find(|(id, _)| *id == name) {
        let key = match name {
            "fire_protection" => "better_enchants.effect.fire",
            "blast_protection" => "better_enchants.effect.blast",
            "projectile_protection" => "better_enchants.effect.projectile",
            "feather_falling" => "better_enchants.effect.fall",
            _ => "better_enchants.effect.protection",
        };
        return Some((key, number(100.0 * (1.0 - damage_left(points * level)))));
    }
    let n = f64::from(level);
    Some(match name {
        "density" => ("better_enchants.effect.density", number(0.75 * n)),
        "breach" => ("better_enchants.effect.breach", number((15.0 * n).min(100.0))),
        "fire_aspect" => ("better_enchants.effect.burn", number(4.0 * n)),
        "sweeping_edge" => ("better_enchants.effect.sweep", number((100.0 * n / (n + 1.0)).round())),
        "looting" => ("better_enchants.effect.looting", number(n)),
        "fortune" => (
            // Media de minerales: 1/(n+2) + (n+1)/2.
            "better_enchants.effect.fortune",
            number(1.0 / (n + 2.0) + (n + 1.0) / 2.0),
        ),
        "thorns" => ("better_enchants.effect.thorns", number((15.0 * n).min(100.0))),
        "efficiency" => ("better_enchants.effect.speed", number(n * n + 1.0)),
        "respiration" => ("better_enchants.effect.breath", number(15.0 * n)),
        "quick_charge" => ("better_enchants.effect.charge", number((1.25 - 0.25 * n).max(0.0))),
        "piercing" => ("better_enchants.effect.pierce", number(n)),
        _ => return None,
    })
}

/// Cuántas veces más dura con Irrompibilidad: las armaduras se protegen menos que las herramientas.
pub fn durability(level: u32, armor: bool) -> f64 {
    let n = f64::from(level);
    if armor { 1.0 / (1.0 - 2.0 * n / (5.0 * n + 5.0)) } else { n + 1.0 }
}

/// Una línea de atributo (« 8 Daño de ataque», «Урон: 8») partida alrededor de su número.
#[derive(Debug, PartialEq)]
pub struct AttributeLine<'a> {
    before: &'a str,
    pub value: f64,
    after: &'a str,
}

impl<'a> AttributeLine<'a> {
    /// `name` es el nombre del atributo; `None` si la línea no es la suya.
    pub fn parse(line: &'a str, name: &str) -> Option<Self> {
        if name.is_empty() {
            return None;
        }
        let at = line.find(name)?;
        let end = at + name.len();
        let digit = |c: char| c.is_ascii_digit();
        // El número va antes o después del nombre, nunca dentro.
        let start = match line[..at].find(digit) {
            Some(i) => i,
            None => end + line[end..].find(digit)?,
        };
        let len = line[start..].find(|c: char| !digit(c) && c != '.').unwrap_or(line.len() - start);
        let text = line[start..start + len].trim_end_matches('.');
        Some(Self {
            before: &line[..start],
            value: text.parse().ok()?,
            after: &line[start + text.len()..],
        })
    }
    /// La misma línea con otro número.
    pub fn with(&self, value: f64) -> String {
        format!("{}{}{}", self.before, number(value), self.after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protection_keeps_counting_past_the_vanilla_cap() {
        assert_eq!(damage_left(16), 1.0 - 16.0 / 25.0);
        assert!((damage_left(20) - 0.2).abs() < 1e-9);
        assert_eq!(damage_left(32), 0.125);
        // Lo que deja vanilla en el tope por el ajuste es lo que se enseña.
        for points in 20..80 {
            assert!((0.2 * f64::from(beyond_cap(points)) - damage_left(points)).abs() < 1e-6);
            assert!(damage_left(points + 1) < damage_left(points));
        }
        assert_eq!(beyond_cap(0), 1.0);
    }

    #[test]
    fn attribute_lines_take_the_enchantment() {
        let add_to_line = |line: &str, name: &str, add: f64| {
            AttributeLine::parse(line, name).map(|l| l.with(l.value + add))
        };
        let es = "Daño de ataque";
        assert_eq!(add_to_line(" 8 Daño de ataque", es, 10.0).as_deref(), Some(" 18 Daño de ataque"));
        assert_eq!(add_to_line(" 5.5 Daño de ataque", es, 1.0).as_deref(), Some(" 6.5 Daño de ataque"));
        assert_eq!(add_to_line(" Урон: 8", "Урон", 2.0).as_deref(), Some(" Урон: 10"));
        assert_eq!(add_to_line(" 1.6 Velocidad de ataque", es, 1.0), None);
        assert_eq!(add_to_line("Daño de ataque", es, 1.0), None);
    }

    #[test]
    fn effects_are_the_games_numbers() {
        assert_eq!(effect("sharpness", 10), Some(("better_enchants.effect.damage", "10".into())));
        assert_eq!(effect("protection", 8).unwrap().1, "32");
        assert_eq!(effect("feather_falling", 8).unwrap().1, "83.33");
        assert_eq!(effect("mending", 1), None);
        assert_eq!(full_draw_arrow(0), 6.0);
        assert_eq!(full_draw_arrow(10), 30.0);
        assert_eq!(durability(3, false), 4.0);
        assert!((durability(3, true) - 1.0 / 0.7).abs() < 1e-9);
        assert!(above_vanilla("minecraft:sharpness", 6) && !above_vanilla("minecraft:sharpness", 5));
    }
}
