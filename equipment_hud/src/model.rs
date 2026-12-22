//! Lógica pura del HUD (sin el juego): desgaste y colores, qué se enseña de cada pieza, la
//! disposición de las celdas y dónde queda el conjunto en pantalla. Todo con tests.

/// Lado del icono de un objeto, en píxeles de GUI a escala 100 %.
pub const ICON: f32 = 16.0;
/// Margen entre el borde de una celda y su contenido (no hay fondo: solo separa las piezas).
pub const PAD: f32 = 1.0;
/// Hueco entre el icono y su información (orientación vertical) o entre barra y texto.
pub const GAP: f32 = 3.0;
/// Alto del texto de Minecraft.
pub const TEXT_H: f32 = 8.0;
/// Alto de la barra de durabilidad: 1 px de borde por cada lado y 2 px de relleno.
pub const BAR_H: f32 = 4.0;
/// Ancho de la barra con la orientación vertical (a la derecha del icono).
pub const BAR_W_VERTICAL: f32 = 26.0;
/// Ancho de la barra con la orientación horizontal (debajo del icono).
pub const BAR_W_HORIZONTAL: f32 = 18.0;
/// Margen respecto al borde de la pantalla.
pub const MARGIN: f32 = 4.0;

/// Esquina de la pantalla donde se coloca el HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CornerPos {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl CornerPos {
    /// Índice de la opción elegida en Opciones > Mods (el orden de `Config::CORNER_OPTIONS`).
    pub fn from_index(index: u32) -> Self {
        match index {
            1 => Self::TopRight,
            2 => Self::BottomLeft,
            3 => Self::BottomRight,
            _ => Self::TopLeft,
        }
    }

    pub fn is_right(self) -> bool {
        matches!(self, Self::TopRight | Self::BottomRight)
    }

    pub fn is_bottom(self) -> bool {
        matches!(self, Self::BottomLeft | Self::BottomRight)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Vertical,
    Horizontal,
}

impl Orientation {
    pub fn from_index(index: u32) -> Self {
        if index == 1 { Self::Horizontal } else { Self::Vertical }
    }
}

/// Cómo se representa la durabilidad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    Bar,
    Percent,
    Numbers,
}

impl DisplayMode {
    pub fn from_index(index: u32) -> Self {
        match index {
            1 => Self::Percent,
            2 => Self::Numbers,
            _ => Self::Bar,
        }
    }
}

/// Todos los ajustes del jugador, ya leídos.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub enabled: bool,
    pub corner: CornerPos,
    pub orientation: Orientation,
    pub mode: DisplayMode,
    /// Con el modo Barra, añade el porcentaje junto a la barra.
    pub show_percent: bool,
    pub show_empty: bool,
    pub show_counts: bool,
    /// 0,5 a 2,0.
    pub scale: f32,
    /// 0,1 a 1,0.
    pub opacity: f32,
    /// Píxeles entre celdas (a escala 100 %).
    pub spacing: f32,
    pub hide_in_inventory: bool,
    pub hide_in_menus: bool,
    pub hide_in_chat: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            corner: CornerPos::TopLeft,
            orientation: Orientation::Vertical,
            mode: DisplayMode::Bar,
            show_percent: false,
            show_empty: false,
            show_counts: true,
            scale: 0.75,
            opacity: 0.9,
            spacing: 1.0,
            hide_in_inventory: true,
            hide_in_menus: true,
            hide_in_chat: false,
        }
    }
}

// --------------------------------------------------------------------------
// Pantallas que ocultan el HUD
// --------------------------------------------------------------------------

/// Si el HUD se oculta con la pantalla `screen` abierta (`None`: se está jugando).
///
/// - Inventario: el inventario, el creativo y todo contenedor (cofres, hornos, mesas...: el juego
///   los reporta como `inventory`).
/// - Chat: la pantalla del chat.
/// - Menús: cualquier otra pantalla (pausa, opciones, logros, libros...).
pub fn hidden_by_screen(config: &Config, screen: Option<&str>) -> bool {
    let Some(id) = screen else { return false };
    match id {
        "inventory" | "creative" => config.hide_in_inventory,
        id if id == "chat" || id.starts_with("chat_") => config.hide_in_chat,
        _ => config.hide_in_menus,
    }
}

// --------------------------------------------------------------------------
// Desgaste
// --------------------------------------------------------------------------

/// Estado de un objeto según lo que le queda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wear {
    /// Buen estado (verde).
    Good,
    /// Desgaste moderado (amarillo).
    Moderate,
    /// Desgaste elevado (naranja).
    High,
    /// Estado crítico (rojo).
    Critical,
}

pub const GREEN: u32 = 0xFF55_FF55;
pub const YELLOW: u32 = 0xFFFF_FF55;
pub const ORANGE: u32 = 0xFFFF_AA00;
pub const RED: u32 = 0xFFFF_5555;
pub const WHITE: u32 = 0xFFFF_FFFF;

/// Durabilidad de una pieza: lo que le queda y el máximo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Durability {
    pub remaining: u32,
    pub max: u32,
}

impl Durability {
    /// A partir del máximo del objeto y el daño que lleva. `None` si no tiene durabilidad.
    pub fn new(max: u32, damage: u32) -> Option<Self> {
        (max > 0).then(|| Self { remaining: max.saturating_sub(damage), max })
    }

    /// Lo que queda, de 0 a 1.
    pub fn ratio(self) -> f32 {
        (self.remaining as f32 / self.max as f32).clamp(0.0, 1.0)
    }

    /// Porcentaje entero: nunca 0 mientras quede algo (como la barra de vanilla, que no se vacía
    /// hasta que el objeto se rompe).
    pub fn percent(self) -> u32 {
        if self.remaining == 0 {
            return 0;
        }
        ((self.ratio() * 100.0).round() as u32).clamp(1, 100)
    }

    /// Más del 50 %: bueno; más del 25 %: moderado; más del 10 %: elevado; el resto, crítico.
    pub fn wear(self) -> Wear {
        let ratio = self.ratio();
        if ratio > 0.5 {
            Wear::Good
        } else if ratio > 0.25 {
            Wear::Moderate
        } else if ratio > 0.10 {
            Wear::High
        } else {
            Wear::Critical
        }
    }

    pub fn color(self) -> u32 {
        wear_color(self.wear())
    }
}

pub fn wear_color(wear: Wear) -> u32 {
    match wear {
        Wear::Good => GREEN,
        Wear::Moderate => YELLOW,
        Wear::High => ORANGE,
        Wear::Critical => RED,
    }
}

// --------------------------------------------------------------------------
// Qué se enseña de cada pieza
// --------------------------------------------------------------------------

/// Lo que va junto al icono: una barra, un texto, o las dos cosas.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    /// Fracción que llena la barra y su color.
    pub bar: Option<(f32, u32)>,
    /// Texto y su color.
    pub text: Option<(String, u32)>,
}

impl Info {
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.bar.is_none() && self.text.is_none()
    }
}

/// La información de una pieza con durabilidad `durability` (si la tiene) y `count` unidades.
pub fn build_info(config: &Config, durability: Option<Durability>, count: u32) -> Info {
    let Some(dur) = durability else {
        // Sin durabilidad: solo la cantidad, si hay más de una y se quiere ver.
        let text = (config.show_counts && count > 1).then(|| (count.to_string(), WHITE));
        return Info { bar: None, text };
    };
    let color = dur.color();
    match config.mode {
        DisplayMode::Bar => Info {
            bar: Some((dur.ratio(), color)),
            text: config.show_percent.then(|| (format!("{}%", dur.percent()), color)),
        },
        DisplayMode::Percent => Info { bar: None, text: Some((format!("{}%", dur.percent()), color)) },
        DisplayMode::Numbers => {
            Info { bar: None, text: Some((format!("{}/{}", dur.remaining, dur.max), color)) }
        }
    }
}

// --------------------------------------------------------------------------
// Disposición
// --------------------------------------------------------------------------

fn bar_width(orientation: Orientation) -> f32 {
    match orientation {
        Orientation::Vertical => BAR_W_VERTICAL,
        Orientation::Horizontal => BAR_W_HORIZONTAL,
    }
}

/// Tamaño `[ancho, alto]` de la celda de una pieza, a escala 100 %. `text_w` es lo que mide su texto.
pub fn cell_size(orientation: Orientation, info: &Info, text_w: f32) -> [f32; 2] {
    let bar_w = if info.bar.is_some() { bar_width(orientation) } else { 0.0 };
    let text_w = if info.text.is_some() { text_w } else { 0.0 };
    match orientation {
        Orientation::Vertical => {
            let mut info_w = bar_w + text_w;
            if bar_w > 0.0 && text_w > 0.0 {
                info_w += GAP;
            }
            let gap = if info_w > 0.0 { GAP } else { 0.0 };
            [PAD * 2.0 + ICON + gap + info_w, PAD * 2.0 + ICON]
        }
        Orientation::Horizontal => {
            let mut info_h = 0.0;
            if info.bar.is_some() {
                info_h += BAR_H;
            }
            if info.text.is_some() {
                if info_h > 0.0 {
                    info_h += 1.0;
                }
                info_h += TEXT_H;
            }
            let gap = if info_h > 0.0 { 1.0 } else { 0.0 };
            [PAD * 2.0 + ICON.max(bar_w).max(text_w), PAD * 2.0 + ICON + gap + info_h]
        }
    }
}

/// Coloca las celdas una tras otra con `spacing` entre ellas. Devuelve el rectángulo
/// `[x, y, ancho, alto]` de cada una respecto a la esquina del conjunto y el tamaño total.
///
/// Con la orientación vertical todas miden lo mismo de ancho, y con la horizontal lo mismo de
/// alto, para que los fondos queden alineados.
pub fn arrange(
    orientation: Orientation,
    sizes: &[[f32; 2]],
    spacing: f32,
) -> (Vec<[f32; 4]>, [f32; 2]) {
    if sizes.is_empty() {
        return (Vec::new(), [0.0, 0.0]);
    }
    let max_w = sizes.iter().map(|s| s[0]).fold(0.0, f32::max);
    let max_h = sizes.iter().map(|s| s[1]).fold(0.0, f32::max);
    let mut rects = Vec::with_capacity(sizes.len());
    let mut cursor = 0.0;
    for size in sizes {
        match orientation {
            Orientation::Vertical => {
                rects.push([0.0, cursor, max_w, size[1]]);
                cursor += size[1] + spacing;
            }
            Orientation::Horizontal => {
                rects.push([cursor, 0.0, size[0], max_h]);
                cursor += size[0] + spacing;
            }
        }
    }
    let total = cursor - spacing;
    let total = match orientation {
        Orientation::Vertical => [max_w, total],
        Orientation::Horizontal => [total, max_h],
    };
    (rects, total)
}

/// Esquina superior izquierda del conjunto de tamaño `total` (ya escalado) en una pantalla de
/// tamaño `screen`, pegado a `corner` con `margin` de separación.
pub fn anchor(screen: [f32; 2], total: [f32; 2], corner: CornerPos, margin: f32) -> [f32; 2] {
    let x = if corner.is_right() { screen[0] - total[0] - margin } else { margin };
    let y = if corner.is_bottom() { screen[1] - total[1] - margin } else { margin };
    [x.max(0.0), y.max(0.0)]
}

/// Dónde cae cada parte de una celda.
#[derive(Clone, Debug, PartialEq)]
pub struct CellLayout {
    /// Esquina superior izquierda del icono.
    pub icon: [f32; 2],
    /// Rectángulo de la barra entera (borde incluido).
    pub bar: Option<[f32; 4]>,
    /// Rectángulo del relleno de la barra (ya en proporción a lo que queda).
    pub fill: Option<[f32; 4]>,
    /// Esquina superior izquierda del texto.
    pub text: Option<[f32; 2]>,
}

/// Coloca las partes de una pieza dentro de su celda `rect` (`[x, y, ancho, alto]`).
pub fn layout_cell(orientation: Orientation, rect: [f32; 4], info: &Info, text_w: f32) -> CellLayout {
    let [x, y, w, _] = rect;
    let bar_w = bar_width(orientation);
    let fill_for = |bar: [f32; 4], ratio: f32| {
        let inner = bar[2] - 2.0;
        // Un relleno nunca desaparece mientras quede algo.
        let filled = if ratio > 0.0 { (inner * ratio).round().max(1.0) } else { 0.0 };
        [bar[0] + 1.0, bar[1] + 1.0, filled, BAR_H - 2.0]
    };
    match orientation {
        Orientation::Vertical => {
            let icon = [x + PAD, y + PAD];
            let info_x = icon[0] + ICON + GAP;
            let bar = info.bar.map(|_| [info_x, icon[1] + ((ICON - BAR_H) / 2.0).floor(), bar_w, BAR_H]);
            let text_x = if bar.is_some() { info_x + bar_w + GAP } else { info_x };
            let text = info.text.as_ref().map(|_| [text_x, icon[1] + ((ICON - TEXT_H) / 2.0).floor()]);
            let fill = bar.zip(info.bar).map(|(bar, (ratio, _))| fill_for(bar, ratio));
            CellLayout { icon, bar, fill, text }
        }
        Orientation::Horizontal => {
            let icon = [x + ((w - ICON) / 2.0).floor(), y + PAD];
            let mut cursor = icon[1] + ICON + 1.0;
            let bar = info.bar.map(|_| {
                let rect = [x + ((w - bar_w) / 2.0).floor(), cursor, bar_w, BAR_H];
                cursor += BAR_H + 1.0;
                rect
            });
            let text = info.text.as_ref().map(|_| [x + ((w - text_w) / 2.0).floor(), cursor]);
            let fill = bar.zip(info.bar).map(|(bar, (ratio, _))| fill_for(bar, ratio));
            CellLayout { icon, bar, fill, text }
        }
    }
}

/// `argb` con su alfa multiplicado por `opacity` (0 a 1). El juego trata un alfa casi nulo como
/// opaco, así que nunca baja de 5.
pub fn fade(argb: u32, opacity: f32) -> u32 {
    let alpha = ((argb >> 24) as f32 * opacity.clamp(0.0, 1.0)).round().max(5.0) as u32;
    (alpha << 24) | (argb & 0x00FF_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dur(remaining: u32, max: u32) -> Durability {
        Durability::new(max, max - remaining).unwrap()
    }

    #[test]
    fn durability_needs_a_maximum() {
        assert_eq!(Durability::new(0, 0), None);
        assert_eq!(Durability::new(250, 0), Some(Durability { remaining: 250, max: 250 }));
        // Más daño que máximo no da números negativos.
        assert_eq!(Durability::new(10, 99), Some(Durability { remaining: 0, max: 10 }));
    }

    #[test]
    fn wear_changes_color_at_each_threshold() {
        assert_eq!(dur(250, 250).wear(), Wear::Good);
        assert_eq!(dur(126, 250).wear(), Wear::Good);
        assert_eq!(dur(125, 250).wear(), Wear::Moderate, "el 50 % justo ya es desgaste moderado");
        assert_eq!(dur(63, 250).wear(), Wear::Moderate);
        assert_eq!(dur(62, 250).wear(), Wear::High);
        assert_eq!(dur(26, 250).wear(), Wear::High);
        assert_eq!(dur(25, 250).wear(), Wear::Critical);
        assert_eq!(dur(1, 250).wear(), Wear::Critical);
        assert_eq!(dur(0, 250).wear(), Wear::Critical);
    }

    #[test]
    fn wear_colors_are_green_yellow_orange_red() {
        assert_eq!(wear_color(Wear::Good), GREEN);
        assert_eq!(wear_color(Wear::Moderate), YELLOW);
        assert_eq!(wear_color(Wear::High), ORANGE);
        assert_eq!(wear_color(Wear::Critical), RED);
    }

    #[test]
    fn percent_is_whole_and_never_zero_while_something_remains() {
        assert_eq!(dur(250, 250).percent(), 100);
        assert_eq!(dur(125, 250).percent(), 50);
        assert_eq!(dur(1, 1561).percent(), 1);
        assert_eq!(dur(0, 1561).percent(), 0);
        // Redondea al entero más cercano: un punto de desgaste en 1561 sigue siendo 100 %.
        assert_eq!(dur(1560, 1561).percent(), 100);
    }

    #[test]
    fn bar_mode_shows_a_bar_and_percent_only_when_asked() {
        let mut config = Config::default();
        let info = build_info(&config, Some(dur(125, 250)), 1);
        assert_eq!(info, Info { bar: Some((0.5, YELLOW)), text: None });
        config.show_percent = true;
        let info = build_info(&config, Some(dur(125, 250)), 1);
        assert_eq!(info.text, Some(("50%".to_string(), YELLOW)));
        assert!(info.bar.is_some());
    }

    #[test]
    fn percent_and_numbers_modes_ignore_the_percent_switch() {
        let mut config = Config { mode: DisplayMode::Percent, ..Config::default() };
        let info = build_info(&config, Some(dur(25, 250)), 1);
        assert_eq!(info, Info { bar: None, text: Some(("10%".to_string(), RED)) });
        config.mode = DisplayMode::Numbers;
        config.show_percent = true;
        let info = build_info(&config, Some(dur(231, 250)), 1);
        assert_eq!(info, Info { bar: None, text: Some(("231/250".to_string(), GREEN)) });
    }

    #[test]
    fn items_without_durability_show_only_their_count() {
        let mut config = Config::default();
        assert_eq!(build_info(&config, None, 1), Info { bar: None, text: None });
        assert_eq!(build_info(&config, None, 64).text, Some(("64".to_string(), WHITE)));
        config.show_counts = false;
        assert!(build_info(&config, None, 64).is_empty());
    }

    #[test]
    fn corner_and_option_indices_match_the_settings_order() {
        assert_eq!(CornerPos::from_index(0), CornerPos::TopLeft);
        assert_eq!(CornerPos::from_index(1), CornerPos::TopRight);
        assert_eq!(CornerPos::from_index(2), CornerPos::BottomLeft);
        assert_eq!(CornerPos::from_index(3), CornerPos::BottomRight);
        assert_eq!(CornerPos::from_index(99), CornerPos::TopLeft);
        assert_eq!(Orientation::from_index(0), Orientation::Vertical);
        assert_eq!(Orientation::from_index(1), Orientation::Horizontal);
        assert_eq!(DisplayMode::from_index(0), DisplayMode::Bar);
        assert_eq!(DisplayMode::from_index(1), DisplayMode::Percent);
        assert_eq!(DisplayMode::from_index(2), DisplayMode::Numbers);
    }

    #[test]
    fn screens_hide_the_hud_by_group() {
        let mut config = Config::default();
        assert!(!hidden_by_screen(&config, None), "jugando se ve siempre");
        assert!(hidden_by_screen(&config, Some("inventory")));
        assert!(hidden_by_screen(&config, Some("creative")));
        assert!(hidden_by_screen(&config, Some("paused")));
        assert!(hidden_by_screen(&config, Some("options")));
        assert!(!hidden_by_screen(&config, Some("chat")), "el chat no oculta por defecto");
        config.hide_in_chat = true;
        assert!(hidden_by_screen(&config, Some("chat")));
        config.hide_in_inventory = false;
        config.hide_in_menus = false;
        assert!(!hidden_by_screen(&config, Some("inventory")));
        assert!(!hidden_by_screen(&config, Some("paused")));
    }

    #[test]
    fn vertical_cell_grows_with_its_info() {
        let none = Info { bar: None, text: None };
        let bar = Info { bar: Some((1.0, GREEN)), text: None };
        let both = Info { bar: Some((1.0, GREEN)), text: Some(("50%".into(), GREEN)) };
        let text = Info { bar: None, text: Some(("50%".into(), GREEN)) };
        let base = PAD * 2.0 + ICON;
        assert_eq!(cell_size(Orientation::Vertical, &none, 0.0), [base, base]);
        assert_eq!(cell_size(Orientation::Vertical, &bar, 0.0), [base + GAP + BAR_W_VERTICAL, base]);
        assert_eq!(cell_size(Orientation::Vertical, &text, 18.0), [base + GAP + 18.0, base]);
        assert_eq!(
            cell_size(Orientation::Vertical, &both, 18.0),
            [base + GAP + BAR_W_VERTICAL + GAP + 18.0, base]
        );
    }

    #[test]
    fn horizontal_cell_stacks_bar_and_text_below_the_icon() {
        let none = Info { bar: None, text: None };
        let bar = Info { bar: Some((1.0, GREEN)), text: None };
        let both = Info { bar: Some((1.0, GREEN)), text: Some(("231/250".into(), GREEN)) };
        let base = PAD * 2.0 + ICON;
        assert_eq!(cell_size(Orientation::Horizontal, &none, 0.0), [base, base]);
        assert_eq!(
            cell_size(Orientation::Horizontal, &bar, 0.0),
            [PAD * 2.0 + BAR_W_HORIZONTAL, base + 1.0 + BAR_H]
        );
        // Un texto ancho ensancha la celda.
        let size = cell_size(Orientation::Horizontal, &both, 40.0);
        assert_eq!(size, [PAD * 2.0 + 40.0, base + 1.0 + BAR_H + 1.0 + TEXT_H]);
    }

    #[test]
    fn arrange_stacks_vertically_with_equal_widths() {
        let sizes = [[40.0, 20.0], [60.0, 20.0], [20.0, 20.0]];
        let (rects, total) = arrange(Orientation::Vertical, &sizes, 2.0);
        assert_eq!(rects[0], [0.0, 0.0, 60.0, 20.0]);
        assert_eq!(rects[1], [0.0, 22.0, 60.0, 20.0]);
        assert_eq!(rects[2], [0.0, 44.0, 60.0, 20.0]);
        assert_eq!(total, [60.0, 64.0]);
    }

    #[test]
    fn arrange_lines_up_horizontally_with_equal_heights() {
        let sizes = [[20.0, 20.0], [44.0, 30.0]];
        let (rects, total) = arrange(Orientation::Horizontal, &sizes, 3.0);
        assert_eq!(rects[0], [0.0, 0.0, 20.0, 30.0]);
        assert_eq!(rects[1], [23.0, 0.0, 44.0, 30.0]);
        assert_eq!(total, [67.0, 30.0]);
    }

    #[test]
    fn arrange_of_nothing_is_empty() {
        let (rects, total) = arrange(Orientation::Vertical, &[], 2.0);
        assert!(rects.is_empty());
        assert_eq!(total, [0.0, 0.0]);
    }

    #[test]
    fn anchor_sticks_to_each_corner() {
        let screen = [320.0, 180.0];
        let total = [50.0, 30.0];
        assert_eq!(anchor(screen, total, CornerPos::TopLeft, 4.0), [4.0, 4.0]);
        assert_eq!(anchor(screen, total, CornerPos::TopRight, 4.0), [266.0, 4.0]);
        assert_eq!(anchor(screen, total, CornerPos::BottomLeft, 4.0), [4.0, 146.0]);
        assert_eq!(anchor(screen, total, CornerPos::BottomRight, 4.0), [266.0, 146.0]);
    }

    #[test]
    fn anchor_never_leaves_the_screen_on_the_near_side() {
        // Un conjunto más grande que la pantalla se queda pegado al borde izquierdo/superior.
        assert_eq!(anchor([100.0, 100.0], [300.0, 300.0], CornerPos::BottomRight, 4.0), [0.0, 0.0]);
    }

    #[test]
    fn vertical_layout_puts_bar_then_text_beside_the_icon() {
        let info = Info { bar: Some((0.5, YELLOW)), text: Some(("50%".into(), YELLOW)) };
        let rect = [10.0, 20.0, 80.0, 20.0];
        let layout = layout_cell(Orientation::Vertical, rect, &info, 18.0);
        assert_eq!(layout.icon, [10.0 + PAD, 20.0 + PAD]);
        let bar = layout.bar.unwrap();
        assert_eq!(bar, [10.0 + PAD + ICON + GAP, 20.0 + PAD + 6.0, BAR_W_VERTICAL, BAR_H]);
        // La mitad de una barra de 26 px con borde: 12 px de relleno.
        assert_eq!(layout.fill.unwrap(), [bar[0] + 1.0, bar[1] + 1.0, 12.0, 2.0]);
        assert_eq!(layout.text.unwrap(), [bar[0] + BAR_W_VERTICAL + GAP, 20.0 + PAD + 4.0]);
    }

    #[test]
    fn vertical_layout_with_only_text_has_no_bar() {
        let info = Info { bar: None, text: Some(("64".into(), WHITE)) };
        let layout = layout_cell(Orientation::Vertical, [0.0, 0.0, 60.0, 20.0], &info, 12.0);
        assert!(layout.bar.is_none() && layout.fill.is_none());
        assert_eq!(layout.text.unwrap(), [PAD + ICON + GAP, PAD + 4.0]);
    }

    #[test]
    fn horizontal_layout_centres_icon_bar_and_text() {
        let info = Info { bar: Some((1.0, GREEN)), text: Some(("231/250".into(), GREEN)) };
        let layout = layout_cell(Orientation::Horizontal, [0.0, 0.0, 44.0, 36.0], &info, 40.0);
        assert_eq!(layout.icon, [14.0, PAD]);
        let bar = layout.bar.unwrap();
        assert_eq!(bar, [13.0, PAD + ICON + 1.0, BAR_W_HORIZONTAL, BAR_H]);
        assert_eq!(layout.fill.unwrap()[2], BAR_W_HORIZONTAL - 2.0, "barra llena");
        assert_eq!(layout.text.unwrap(), [2.0, bar[1] + BAR_H + 1.0]);
    }

    #[test]
    fn a_nearly_empty_bar_still_shows_one_pixel() {
        let info = Info { bar: Some((0.001, RED)), text: None };
        let layout = layout_cell(Orientation::Horizontal, [0.0, 0.0, 22.0, 25.0], &info, 0.0);
        assert_eq!(layout.fill.unwrap()[2], 1.0);
        let empty = Info { bar: Some((0.0, RED)), text: None };
        let layout = layout_cell(Orientation::Horizontal, [0.0, 0.0, 22.0, 25.0], &empty, 0.0);
        assert_eq!(layout.fill.unwrap()[2], 0.0);
    }

    #[test]
    fn fade_scales_alpha_but_never_reaches_zero() {
        assert_eq!(fade(0xFF10_2030, 1.0), 0xFF10_2030);
        assert_eq!(fade(0xFF10_2030, 0.5), 0x8010_2030);
        assert_eq!(fade(0xFF10_2030, 0.0), 0x0510_2030);
        assert_eq!(fade(0x8000_0000, 2.0), 0x8000_0000, "la opacidad se limita a 1");
    }
}
