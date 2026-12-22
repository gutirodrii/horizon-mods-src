//! Lógica pura del Waila: nada aquí habla con el juego, así que se prueba con `cargo test`.

/// Fondo de la caja: el de los tooltips de vanilla (`0xF0100010`).
pub const BACKGROUND: u32 = 0xF010_0010;
/// Borde degradado de los tooltips de vanilla: violeta arriba, más oscuro abajo.
pub const BORDER_TOP: u32 = 0x5050_00FF;
pub const BORDER_BOTTOM: u32 = 0x5028_007F;
/// Colores del texto.
pub const NAME_COLOR: u32 = 0xFFFF_FFFF;
pub const INFO_COLOR: u32 = 0xFFAA_AAAA;
pub const MOD_COLOR: u32 = 0xFF55_55FF;
pub const GOOD_COLOR: u32 = 0xFF55_FF55;
pub const BAD_COLOR: u32 = 0xFFFF_5555;

/// Medidas en píxeles de GUI.
pub const PADDING: f32 = 4.0;
pub const ICON: f32 = 16.0;
pub const ICON_GAP: f32 = 4.0;
pub const LINE: f32 = 10.0;
pub const HEART: f32 = 9.0;
pub const HEART_STEP: f32 = 8.0;
pub const HEARTS_PER_ROW: usize = 10;
/// Con más de esta vida máxima los corazones no caben: se muestra como texto.
pub const MAX_HEART_HEALTH: f32 = 40.0;
pub const ITEM_SLOT: f32 = 18.0;
pub const ITEMS_PER_ROW: usize = 9;
pub const MAX_ITEM_ROWS: usize = 2;
pub const BAR_HEIGHT: f32 = 4.0;
pub const MARGIN_TOP: f32 = 4.0;
pub const MARGIN_SIDE: f32 = 4.0;

/// Dónde se dibuja la caja (opción `position` de los ajustes, en ese orden).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    TopCenter,
    TopLeft,
    TopRight,
}

impl Placement {
    pub const KEYS: [&'static str; 3] = ["top_center", "top_left", "top_right"];

    pub fn from_index(i: u32) -> Self {
        match i {
            1 => Self::TopLeft,
            2 => Self::TopRight,
            _ => Self::TopCenter,
        }
    }

    /// Esquina superior izquierda de una caja `[w, h]` en una pantalla `[sw, sh]`.
    pub fn origin(self, size: [f32; 2], screen: [f32; 2]) -> [f32; 2] {
        let x = match self {
            Self::TopCenter => ((screen[0] - size[0]) / 2.0).floor(),
            Self::TopLeft => MARGIN_SIDE,
            Self::TopRight => screen[0] - size[0] - MARGIN_SIDE,
        };
        [x.max(0.0), MARGIN_TOP]
    }
}

/// `minecraft:oak_log` → (`minecraft`, `oak_log`). Sin `:` el espacio es `minecraft`.
pub fn split_id(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("minecraft", id))
}

/// Clave de traducción de vanilla: `block.minecraft.oak_log`, `entity.minecraft.villager`.
/// Las `/` de la ruta pasan a `.`, como hace `Util.makeDescriptionId`.
pub fn translation_key(kind: &str, id: &str) -> String {
    let (ns, path) = split_id(id);
    format!("{kind}.{ns}.{}", path.replace('/', "."))
}

/// Nombre legible cuando no hay traducción: `oak_log` → `Oak Log`.
pub fn pretty_path(id: &str) -> String {
    let (_, path) = split_id(id);
    let last = path.rsplit('/').next().unwrap_or(path);
    last.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().chain(c).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Nombre del mod dueño del espacio de nombres `ns`: el de la lista de mods si lo tiene,
/// `Minecraft` para vanilla, y si no el propio espacio con mayúscula.
pub fn mod_name(ns: &str, known: &[(String, String)]) -> String {
    if ns == "minecraft" {
        return "Minecraft".to_owned();
    }
    known
        .iter()
        .find(|(space, name)| space == ns && !name.is_empty())
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| pretty_path(ns))
}

/// Cómo se dibuja un corazón.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heart {
    Full,
    Half,
    Empty,
}

/// Corazones de `health` sobre `max_health` (2 de vida por corazón, medio corazón redondeando
/// hacia arriba como vanilla). None si no caben (vida máxima > 40): entonces va como texto.
pub fn hearts(health: f32, max_health: f32) -> Option<Vec<Heart>> {
    if !(max_health > 0.0) || max_health > MAX_HEART_HEALTH || !health.is_finite() {
        return None;
    }
    let total = (max_health / 2.0).ceil() as usize;
    let halves = (health.max(0.0).min(max_health)).ceil() as usize;
    Some(
        (0..total)
            .map(|i| match halves.saturating_sub(i * 2) {
                0 => Heart::Empty,
                1 => Heart::Half,
                _ => Heart::Full,
            })
            .collect(),
    )
}

/// Vida como texto: `15.5 / 20`. Sin decimales cuando son enteros.
pub fn health_text(health: f32, max_health: f32) -> String {
    format!("{} / {}", short_number(health), short_number(max_health))
}

fn short_number(v: f32) -> String {
    let v = (v * 10.0).round() / 10.0;
    if (v - v.round()).abs() < 0.05 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    }
}

/// `431 / 10000 FE`, con separador de miles para que se lea bien.
pub fn energy_text(amount: i64, capacity: i64) -> String {
    format!("{} / {} FE", thousands(amount), thousands(capacity))
}

/// `1000 / 4000 mB`.
pub fn fluid_amount_text(amount: i64, capacity: i64) -> String {
    if capacity > 0 {
        format!("{} / {} mB", thousands(amount), thousands(capacity))
    } else {
        format!("{} mB", thousands(amount))
    }
}

pub fn thousands(v: i64) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    if v < 0 { format!("-{out}") } else { out }
}

/// Cantidad de un objeto como la dibuja vanilla en una casilla: `64`, `1.2k`.
pub fn stack_count(count: i64) -> String {
    if count >= 10_000 {
        format!("{}k", count / 1000)
    } else if count >= 1000 {
        format!("{:.1}k", count as f64 / 1000.0)
    } else {
        count.to_string()
    }
}

/// Fracción `0..=1` como porcentaje entero.
pub fn percent(fraction: f32) -> u32 {
    (fraction.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Herramientas que reconoce el Waila: (tag de bloque `mineable/*`, tipo de herramienta).
pub const TOOLS: [(&str, &str); 4] = [
    ("minecraft:mineable/pickaxe", "pickaxe"),
    ("minecraft:mineable/axe", "axe"),
    ("minecraft:mineable/shovel", "shovel"),
    ("minecraft:mineable/hoe", "hoe"),
];

/// Material mínimo según los tags `needs_*_tool` del bloque (sin tag, basta la de madera).
pub const TIERS: [(&str, &str); 3] = [
    ("minecraft:needs_diamond_tool", "diamond"),
    ("minecraft:needs_iron_tool", "iron"),
    ("minecraft:needs_stone_tool", "stone"),
];

/// El objeto que se dibuja como icono: la herramienta más floja que sirve
/// (`minecraft:iron_pickaxe`, `minecraft:wooden_axe`...).
pub fn tool_item(tool: &str, tier: Option<&str>) -> String {
    format!("minecraft:{}_{tool}", tier.unwrap_or("wooden"))
}

/// Si `point` está a `range` bloques o menos de `eye`.
pub fn within_distance(eye: [f64; 3], point: [f64; 3], range: f64) -> bool {
    let d2: f64 = (0..3).map(|i| (eye[i] - point[i]).powi(2)).sum();
    d2 <= range * range
}

/// Mezcla las entradas repetidas sumando cantidades y conserva el orden de aparición.
pub fn merge_counts(entries: impl IntoIterator<Item = (String, i64)>) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = Vec::new();
    for (id, n) in entries {
        if n <= 0 {
            continue;
        }
        match out.iter_mut().find(|(o, _)| *o == id) {
            Some((_, total)) => *total = total.saturating_add(n),
            None => out.push((id, n)),
        }
    }
    out
}

/// Filas que ocupan `n` objetos en la rejilla (con el tope de filas).
pub fn item_rows(n: usize) -> usize {
    n.div_ceil(ITEMS_PER_ROW).min(MAX_ITEM_ROWS)
}

/// Cuántos objetos caben en la rejilla.
pub const MAX_ITEMS: usize = ITEMS_PER_ROW * MAX_ITEM_ROWS;

/// Tamaño de la caja: `text_width` es el ancho de la línea de texto más larga, `rows_height` la
/// altura de todo lo que va debajo del icono (líneas, corazones, barras, rejilla), y
/// `extra_width` el ancho de lo que no es texto (corazones, rejilla de objetos).
pub fn box_size(text_width: f32, extra_width: f32, rows_height: f32, has_icon: bool) -> [f32; 2] {
    let icon = if has_icon { ICON + ICON_GAP } else { 0.0 };
    let w = icon + text_width.max(extra_width) + 2.0 * PADDING;
    let h = rows_height.max(if has_icon { ICON } else { 0.0 }) + 2.0 * PADDING;
    [w.ceil(), h.ceil()]
}

/// Si hay que volver a pedir datos al servidor: otro bloque o han pasado `every` ticks.
pub fn should_request(last: Option<([i32; 3], u64)>, pos: [i32; 3], now: u64, every: u64) -> bool {
    match last {
        Some((p, t)) => p != pos || now.saturating_sub(t) >= every,
        None => true,
    }
}

/// Si una posición está al alcance de la vista para que el servidor conteste: a menos de
/// `range` bloques de los ojos del jugador. Evita que un cliente lea inventarios lejanos.
pub fn within_range(eye: [f64; 3], pos: [i32; 3], range: f64) -> bool {
    let c = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
    let d2: f64 = (0..3).map(|i| (eye[i] - c[i]).powi(2)).sum();
    d2 <= range * range
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_icons_and_distance() {
        assert_eq!(tool_item("pickaxe", Some("iron")), "minecraft:iron_pickaxe");
        assert_eq!(tool_item("axe", None), "minecraft:wooden_axe");
        assert!(within_distance([0.0, 0.0, 0.0], [3.0, 4.0, 0.0], 5.0));
        assert!(!within_distance([0.0, 0.0, 0.0], [3.0, 4.0, 0.1], 5.0));
    }

    #[test]
    fn ids_and_keys() {
        assert_eq!(split_id("minecraft:stone"), ("minecraft", "stone"));
        assert_eq!(split_id("stone"), ("minecraft", "stone"));
        assert_eq!(translation_key("block", "minecraft:oak_log"), "block.minecraft.oak_log");
        assert_eq!(translation_key("entity", "mymod:a/b"), "entity.mymod.a.b");
        assert_eq!(pretty_path("minecraft:oak_log"), "Oak Log");
        assert_eq!(pretty_path("forestry:engine/clockwork"), "Clockwork");
    }

    #[test]
    fn mod_names() {
        let known = vec![
            ("forestry".to_owned(), "Forestry".to_owned()),
            ("blank".to_owned(), String::new()),
        ];
        assert_eq!(mod_name("minecraft", &known), "Minecraft");
        assert_eq!(mod_name("forestry", &known), "Forestry");
        assert_eq!(mod_name("blank", &known), "Blank");
        assert_eq!(mod_name("my_mod", &known), "My Mod");
    }

    #[test]
    fn heart_rows() {
        let h = hearts(20.0, 20.0).unwrap();
        assert_eq!(h.len(), 10);
        assert!(h.iter().all(|h| *h == Heart::Full));

        let h = hearts(5.0, 20.0).unwrap();
        assert_eq!(&h[..4], &[Heart::Full, Heart::Full, Heart::Half, Heart::Empty]);

        // Medio punto redondea hacia arriba, como vanilla.
        let h = hearts(0.4, 20.0).unwrap();
        assert_eq!(h[0], Heart::Half);

        // Vida máxima impar: 7 → 4 corazones.
        assert_eq!(hearts(7.0, 7.0).unwrap().len(), 4);
        assert!(hearts(100.0, 200.0).is_none());
        assert!(hearts(1.0, 0.0).is_none());
        assert!(hearts(f32::NAN, 20.0).is_none());
    }

    #[test]
    fn texts() {
        assert_eq!(health_text(15.5, 20.0), "15.5 / 20");
        assert_eq!(health_text(200.0, 200.0), "200 / 200");
        assert_eq!(energy_text(431, 10000), "431 / 10.000 FE");
        assert_eq!(fluid_amount_text(1000, 4000), "1.000 / 4.000 mB");
        assert_eq!(fluid_amount_text(250, 0), "250 mB");
        assert_eq!(thousands(-1234567), "-1.234.567");
        assert_eq!(stack_count(64), "64");
        assert_eq!(stack_count(1234), "1.2k");
        assert_eq!(stack_count(12345), "12k");
        assert_eq!(percent(0.456), 46);
        assert_eq!(percent(2.0), 100);
    }

    #[test]
    fn merging() {
        let m = merge_counts([
            ("a".to_owned(), 3),
            ("b".to_owned(), 1),
            ("a".to_owned(), 5),
            ("c".to_owned(), 0),
        ]);
        assert_eq!(m, vec![("a".to_owned(), 8), ("b".to_owned(), 1)]);
        assert_eq!(item_rows(0), 0);
        assert_eq!(item_rows(9), 1);
        assert_eq!(item_rows(10), 2);
        assert_eq!(item_rows(100), 2);
    }

    #[test]
    fn layout() {
        assert_eq!(box_size(50.0, 0.0, 30.0, true), [50.0 + 20.0 + 8.0, 38.0]);
        assert_eq!(box_size(10.0, 80.0, 5.0, false), [88.0, 13.0]);
        assert_eq!(Placement::TopCenter.origin([100.0, 20.0], [400.0, 300.0]), [150.0, MARGIN_TOP]);
        assert_eq!(Placement::TopRight.origin([100.0, 20.0], [400.0, 300.0]), [296.0, MARGIN_TOP]);
        assert_eq!(Placement::from_index(9), Placement::TopCenter);
    }

    #[test]
    fn requests_and_range() {
        assert!(should_request(None, [0, 0, 0], 5, 10));
        assert!(!should_request(Some(([0, 0, 0], 0)), [0, 0, 0], 5, 10));
        assert!(should_request(Some(([0, 0, 0], 0)), [0, 0, 0], 10, 10));
        assert!(should_request(Some(([0, 0, 0], 9)), [1, 0, 0], 10, 10));
        assert!(within_range([0.5, 1.5, 0.5], [0, 5, 0], 8.0));
        assert!(!within_range([0.5, 1.5, 0.5], [0, 50, 0], 8.0));
    }
}
