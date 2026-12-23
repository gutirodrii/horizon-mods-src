//! Colores del mapa: mezclas, el sombreado del relieve, el agua por profundidad, los colores por
//! categoría de bioma. Todo puro (sin llamadas al juego).

/// Pergamino: lo que se ve donde aún no se ha explorado.
pub const PARCHMENT: u32 = 0xFF_CDBB_8F;
/// Columna explorada sin bloques (el vacío del End).
pub const VOID: u32 = 0xFF_16_11_20;

pub fn argb(rgb: u32) -> u32 {
    0xFF00_0000 | (rgb & 0x00FF_FFFF)
}

fn channels(c: u32) -> [f32; 3] {
    [((c >> 16) & 0xFF) as f32, ((c >> 8) & 0xFF) as f32, (c & 0xFF) as f32]
}

fn pack(ch: [f32; 3]) -> u32 {
    let c = |v: f32| v.round().clamp(0.0, 255.0) as u32;
    0xFF00_0000 | (c(ch[0]) << 16) | (c(ch[1]) << 8) | c(ch[2])
}

/// Multiplica el brillo de un color (1.0 lo deja igual).
pub fn shade(c: u32, factor: f32) -> u32 {
    let [r, g, b] = channels(c);
    pack([r * factor, g * factor, b * factor])
}

/// Mezcla lineal: `t = 0` es `a`, `t = 1` es `b`.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let (x, y) = (channels(a), channels(b));
    pack([x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t])
}

/// Media de varios colores sin contar los transparentes (lo que no está explorado). 0 si no hay.
pub fn average(colors: impl IntoIterator<Item = u32>) -> u32 {
    let (mut s, mut n) = ([0u32; 3], 0u32);
    for c in colors {
        if c >> 24 != 0 {
            s[0] += c >> 16 & 0xFF;
            s[1] += c >> 8 & 0xFF;
            s[2] += c & 0xFF;
            n += 1;
        }
    }
    if n == 0 { 0 } else { 0xFF00_0000 | (s[0] / n) << 16 | (s[1] / n) << 8 | s[2] / n }
}

/// Producto de dos colores RGB, canal a canal: lo que hace el tinte de bioma con una textura gris.
pub fn multiply(a: u32, b: u32) -> u32 {
    let m = |s: u32| ((a >> s & 0xFF) * (b >> s & 0xFF) + 127) / 255 << s;
    m(16) | m(8) | m(0)
}

/// Color del agua: el fondo se transparenta en la orilla y desaparece en lo hondo.
pub fn water(floor: u32, water: u32, depth: u8) -> u32 {
    let d = f32::from(depth);
    let seen = mix(argb(floor), argb(water), 0.52 + (d * 0.05).min(0.48));
    shade(seen, 1.06 - (d * 0.012).min(0.30)) & 0x00FF_FFFF
}

/// Sombreado del relieve, con luz del noroeste: `slope` es lo que sube la columna respecto a sus
/// vecinas del norte y del oeste, sumado. Devuelve el factor de brillo.
pub fn hillshade(slope: i32) -> f32 {
    let s = slope as f32;
    // Un escalón ya se nota; los cortados no se queman ni se quedan en negro.
    1.0 + 0.30 * (s * 0.42).tanh()
}

// ---------------------------------------------------------------------------------------------
// Biomas.

/// Categoría de un bioma, para el modo «Biomas» y para el nombre que se enseña.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiomeKind {
    Ocean,
    DeepOcean,
    FrozenOcean,
    River,
    Beach,
    Plains,
    Forest,
    DarkForest,
    Taiga,
    Jungle,
    Swamp,
    Savanna,
    Desert,
    Badlands,
    Mountain,
    Snowy,
    Mushroom,
    Cave,
    Nether,
    End,
    Other,
}

/// Clasifica un bioma por su id (`minecraft:dark_forest`). Los biomas de mods se reconocen por las
/// palabras de su nombre; los que no encajan quedan en `Other` y toman un color propio por hash.
pub fn biome_kind(id: &str) -> BiomeKind {
    let path = id.rsplit(':').next().unwrap_or(id);
    let has = |w: &str| path.contains(w);
    if has("nether") || has("crimson") || has("warped") || has("soul_sand") || has("basalt") {
        return BiomeKind::Nether;
    }
    if has("end_") || path == "the_end" || has("void") {
        return BiomeKind::End;
    }
    if has("frozen_ocean") || has("frozen_river") {
        return BiomeKind::FrozenOcean;
    }
    if has("deep") && has("ocean") {
        return BiomeKind::DeepOcean;
    }
    if has("ocean") {
        return BiomeKind::Ocean;
    }
    if has("river") {
        return BiomeKind::River;
    }
    if has("stony") {
        return BiomeKind::Mountain;
    }
    if has("beach") || has("shore") {
        return BiomeKind::Beach;
    }
    if has("mushroom") {
        return BiomeKind::Mushroom;
    }
    if has("cave") || has("deep_dark") {
        return BiomeKind::Cave;
    }
    if has("badlands") || has("mesa") {
        return BiomeKind::Badlands;
    }
    if has("desert") {
        return BiomeKind::Desert;
    }
    if has("peak") || has("slope") || has("hills") || has("mountain") || has("stony") || has("windswept") {
        return BiomeKind::Mountain;
    }
    if has("snow") || has("ice") || has("frozen") || has("grove") {
        return BiomeKind::Snowy;
    }
    if has("jungle") || has("bamboo") {
        return BiomeKind::Jungle;
    }
    if has("swamp") || has("mangrove") || has("marsh") {
        return BiomeKind::Swamp;
    }
    if has("savanna") {
        return BiomeKind::Savanna;
    }
    if has("taiga") {
        return BiomeKind::Taiga;
    }
    if has("dark_forest") || has("pale_garden") {
        return BiomeKind::DarkForest;
    }
    if has("forest") || has("birch") || has("cherry") || has("wood") {
        return BiomeKind::Forest;
    }
    if has("plains") || has("meadow") || has("sunflower") || has("field") {
        return BiomeKind::Plains;
    }
    BiomeKind::Other
}

impl BiomeKind {
    /// Color del modo «Biomas»: tonos de atlas, distintos entre categorías vecinas.
    pub fn color(self) -> u32 {
        match self {
            Self::Ocean => 0xFF_3A_6E_C8,
            Self::DeepOcean => 0xFF_22_44_96,
            Self::FrozenOcean => 0xFF_8C_B4_E6,
            Self::River => 0xFF_4C_8C_E6,
            Self::Beach => 0xFF_EA_DC_9A,
            Self::Plains => 0xFF_8C_C0_5A,
            Self::Forest => 0xFF_3C_8A_32,
            Self::DarkForest => 0xFF_24_5A_1E,
            Self::Taiga => 0xFF_3E_6E_50,
            Self::Jungle => 0xFF_2A_A0_28,
            Self::Swamp => 0xFF_4A_64_3A,
            Self::Savanna => 0xFF_BC_B0_5A,
            Self::Desert => 0xFF_F0_DC_8C,
            Self::Badlands => 0xFF_C8_6E_3A,
            Self::Mountain => 0xFF_8E_8E_8A,
            Self::Snowy => 0xFF_EE_F4_FA,
            Self::Mushroom => 0xFF_A0_78_AA,
            Self::Cave => 0xFF_5A_5A_64,
            Self::Nether => 0xFF_8A_24_1E,
            Self::End => 0xFF_D8_D6_9C,
            Self::Other => 0xFF_9A_9A_9A,
        }
    }
}

/// Color de un bioma en el modo «Biomas». Los de categoría desconocida toman un tono estable
/// derivado de su id, para que dos biomas de mods distintos no se confundan.
pub fn biome_color(id: &str) -> u32 {
    match biome_kind(id) {
        BiomeKind::Other => {
            let h = id.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
            let hue = (h % 360) as f32;
            hsv(hue, 0.45, 0.75)
        }
        k => k.color(),
    }
}

fn hsv(h: f32, s: f32, v: f32) -> u32 {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    pack([(r + m) * 255.0, (g + m) * 255.0, (b + m) * 255.0])
}

/// Nombre legible de un bioma: `minecraft:dark_forest` → «Dark Forest».
pub fn biome_name(id: &str) -> String {
    let path = id.rsplit(':').next().unwrap_or(id);
    path.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_mix_multiply_and_average() {
        assert_eq!(shade(0xFF_80_80_80, 1.0), 0xFF_80_80_80);
        assert_eq!(shade(0xFF_FF_FF_FF, 2.0), 0xFF_FF_FF_FF);
        assert_eq!(mix(0xFF_00_00_00, 0xFF_FF_FF_FF, 0.5), 0xFF_80_80_80);
        assert_eq!(multiply(0xFFFFFF, 0x12_34_56), 0x12_34_56);
        assert_eq!(average([0xFF_00_00_00, 0xFF_FF_FF_FF, 0]), 0xFF_7F_7F_7F, "lo transparente no cuenta");
        assert_eq!(average([0, 0]), 0);
    }

    #[test]
    fn relief_and_depth_can_be_told_apart() {
        assert!(hillshade(1) > 1.08 && hillshade(-1) < 0.92);
        assert!(hillshade(200) <= 1.31 && hillshade(-200) >= 0.69);
        let lum = |c: u32| (c & 0xFF) + (c >> 8 & 0xFF) + (c >> 16 & 0xFF);
        let (sand, blue) = (0xDB_CF_A3, 0x3F_76_E4);
        assert!(lum(water(sand, blue, 1)) > lum(water(sand, blue, 6)));
        assert!(lum(water(sand, blue, 6)) > lum(water(sand, blue, 25)));
    }

    #[test]
    fn biomes_are_classified() {
        assert_eq!(biome_kind("minecraft:deep_cold_ocean"), BiomeKind::DeepOcean);
        assert_eq!(biome_kind("minecraft:frozen_ocean"), BiomeKind::FrozenOcean);
        assert_eq!(biome_kind("minecraft:dark_forest"), BiomeKind::DarkForest);
        assert_eq!(biome_kind("minecraft:birch_forest"), BiomeKind::Forest);
        assert_eq!(biome_kind("minecraft:desert"), BiomeKind::Desert);
        assert_eq!(biome_kind("minecraft:jagged_peaks"), BiomeKind::Mountain);
        assert_eq!(biome_kind("minecraft:snowy_plains"), BiomeKind::Snowy);
        assert_eq!(biome_kind("minecraft:crimson_forest"), BiomeKind::Nether);
        assert_eq!(biome_kind("minecraft:end_highlands"), BiomeKind::End);
        assert_eq!(biome_kind("minecraft:stony_shore"), BiomeKind::Mountain);
        assert_eq!(biome_kind("minecraft:old_growth_spruce_taiga"), BiomeKind::Taiga);
        assert_eq!(biome_kind("othermod:glimmer"), BiomeKind::Other);
        assert_eq!(biome_color("othermod:glimmer"), biome_color("othermod:glimmer"));
        assert_ne!(biome_color("othermod:glimmer"), biome_color("othermod:mire_x"));
    }

    #[test]
    fn biome_names_are_readable() {
        assert_eq!(biome_name("minecraft:dark_forest"), "Dark Forest");
        assert_eq!(biome_name("plains"), "Plains");
    }
}
