//! Las 17 Shulker Box (sin teñir + 16 tintes): su id, su clave de traducción y su color.

/// Un tinte de Minecraft: el nombre que lleva en el id y el color con que se pinta la caja.
pub struct Dye {
    pub name: &'static str,
    /// `0xRRGGBB`, el `textureDiffuseColor` de vanilla.
    pub rgb: u32,
}

pub const DYES: [Dye; 16] = [
    Dye { name: "white", rgb: 0xF9FFFE },
    Dye { name: "orange", rgb: 0xF9801D },
    Dye { name: "magenta", rgb: 0xC74EBD },
    Dye { name: "light_blue", rgb: 0x3AB3DA },
    Dye { name: "yellow", rgb: 0xFED83D },
    Dye { name: "lime", rgb: 0x80C71F },
    Dye { name: "pink", rgb: 0xF38BAA },
    Dye { name: "gray", rgb: 0x474F52 },
    Dye { name: "light_gray", rgb: 0x9D9D97 },
    Dye { name: "cyan", rgb: 0x169C9C },
    Dye { name: "purple", rgb: 0x8932B8 },
    Dye { name: "blue", rgb: 0x3C44AA },
    Dye { name: "brown", rgb: 0x835432 },
    Dye { name: "green", rgb: 0x5E7C16 },
    Dye { name: "red", rgb: 0xB02E26 },
    Dye { name: "black", rgb: 0x1D1D21 },
];

/// El violeta de la Shulker Box sin teñir.
pub const UNDYED_RGB: u32 = 0x946794;

/// Una Shulker Box concreta: `dye` es `None` para la sin teñir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shulker {
    pub dye: Option<usize>,
}

impl Shulker {
    /// Las 17 cajas: primero la sin teñir y luego los 16 tintes en orden.
    pub fn all() -> impl Iterator<Item = Shulker> {
        std::iter::once(Shulker { dye: None }).chain((0..DYES.len()).map(|i| Shulker { dye: Some(i) }))
    }

    /// Id del objeto: `minecraft:shulker_box` o `minecraft:<tinte>_shulker_box`.
    pub fn item_id(self) -> String {
        match self.dye {
            None => "minecraft:shulker_box".to_owned(),
            Some(i) => format!("minecraft:{}_shulker_box", DYES[i].name),
        }
    }

    /// Clave de traducción del nombre por defecto (`block.minecraft.red_shulker_box`).
    pub fn name_key(self) -> String {
        match self.dye {
            None => "block.minecraft.shulker_box".to_owned(),
            Some(i) => format!("block.minecraft.{}_shulker_box", DYES[i].name),
        }
    }

    /// El color de la caja, `0xRRGGBB`.
    pub fn rgb(self) -> u32 {
        self.dye.map_or(UNDYED_RGB, |i| DYES[i].rgb)
    }

    /// El color de la caja aclarado para que el texto se lea sobre el fondo oscuro del tooltip.
    pub fn text_rgb(self) -> u32 {
        lighten(self.rgb(), 0.55)
    }
}

/// Mezcla `rgb` con blanco: `amount` 0 lo deja igual y 1 lo vuelve blanco.
pub fn lighten(rgb: u32, amount: f32) -> u32 {
    let amount = amount.clamp(0.0, 1.0);
    let channel = |shift: u32| {
        let value = ((rgb >> shift) & 0xFF) as f32;
        (value + (255.0 - value) * amount).round().clamp(0.0, 255.0) as u32
    };
    channel(16) << 16 | channel(8) << 8 | channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn hay_diecisiete_cajas_con_ids_distintos() {
        let ids: Vec<String> = Shulker::all().map(Shulker::item_id).collect();
        assert_eq!(ids.len(), 17);
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 17);
        assert_eq!(ids[0], "minecraft:shulker_box");
        assert!(ids.contains(&"minecraft:light_blue_shulker_box".to_owned()));
        assert!(ids.contains(&"minecraft:black_shulker_box".to_owned()));
    }

    #[test]
    fn las_claves_de_nombre_siguen_a_vanilla() {
        assert_eq!(Shulker { dye: None }.name_key(), "block.minecraft.shulker_box");
        let red = Shulker { dye: DYES.iter().position(|d| d.name == "red") };
        assert_eq!(red.name_key(), "block.minecraft.red_shulker_box");
    }

    #[test]
    fn aclarar_no_se_sale_de_rango() {
        assert_eq!(lighten(0x000000, 0.0), 0x000000);
        assert_eq!(lighten(0x000000, 1.0), 0xFFFFFF);
        assert_eq!(lighten(0x123456, 0.0), 0x123456);
        assert_eq!(lighten(0xFFFFFF, 0.5), 0xFFFFFF);
        // Valores fuera de rango se recortan.
        assert_eq!(lighten(0x808080, 9.0), 0xFFFFFF);
        assert_eq!(lighten(0x808080, -3.0), 0x808080);
    }

    #[test]
    fn el_texto_de_la_caja_negra_es_legible() {
        let black = Shulker { dye: DYES.iter().position(|d| d.name == "black") };
        let text = black.text_rgb();
        let luma = |c: u32| ((c >> 16) & 0xFF) + ((c >> 8) & 0xFF) + (c & 0xFF);
        assert!(luma(text) > luma(black.rgb()) + 300);
    }
}
