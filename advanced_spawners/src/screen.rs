//! Interfaz propia del spawner (solo cliente): disposición, clics y dibujo.
//!
//! La disposición y los clics son funciones puras (con tests). El dibujo recibe un
//! [`Model`] ya preparado y un `DrawContext`, sin tocar el estado del juego.
use crate::rules::{self, SpawnerConfig, Upgrade, MATERIALS};
use mod_api::{DrawContext, ItemKey, ItemStack, Text};

pub const PANEL_W: f32 = 324.0;
pub const PANEL_H: f32 = 206.0;
const ROW_H: f32 = 28.0;
const LEFT_W: f32 = 108.0;

/// Filas de mejoras, en orden de pantalla. La de radio tiene dos botones (− y +).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Radius,
    Speed,
    Capacity,
    Freeze,
    Peaceful,
    ChunkLoad,
}

impl Row {
    pub const ALL: [Row; 6] = [Row::Radius, Row::Speed, Row::Capacity, Row::Freeze, Row::Peaceful, Row::ChunkLoad];

    pub fn title(self) -> &'static str {
        match self {
            Row::Radius => "Radio",
            Row::Speed => "Velocidad",
            Row::Capacity => "Capacidad",
            Row::Freeze => "Congelación",
            Row::Peaceful => "Pacífico",
            Row::ChunkLoad => "Carga de chunks",
        }
    }

    /// La mejora del botón principal (+) de la fila.
    pub fn upgrade(self) -> Upgrade {
        match self {
            Row::Radius => Upgrade::RadiusUp,
            Row::Speed => Upgrade::Speed,
            Row::Capacity => Upgrade::Capacity,
            Row::Freeze => Upgrade::Freeze,
            Row::Peaceful => Upgrade::Peaceful,
            Row::ChunkLoad => Upgrade::ChunkLoad,
        }
    }

    /// Objeto que hace de icono de la fila.
    pub fn icon(self) -> &'static str {
        match self {
            Row::Radius => "minecraft:spyglass",
            Row::Speed => "minecraft:clock",
            Row::Capacity => "minecraft:chest",
            Row::Freeze => "minecraft:blue_ice",
            Row::Peaceful => "minecraft:poppy",
            Row::ChunkLoad => "minecraft:lodestone",
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Row::Radius => "Zona donde aparecen y se cuentan las criaturas.",
            Row::Speed => "Reduce el tiempo entre generaciones.",
            Row::Capacity => "Más criaturas a la vez alrededor del spawner.",
            Row::Freeze => "Las criaturas aparecen quietas, sin IA.",
            Row::Peaceful => "Las criaturas no atacan a los jugadores.",
            Row::ChunkLoad => "Mantiene cargado el chunk del spawner.",
        }
    }

    /// Valor actual en palabras.
    pub fn value(self, c: &SpawnerConfig) -> String {
        match self {
            Row::Radius => format!("{} bloques", c.radius),
            Row::Speed => format!("Cada {} s", c.interval_secs()),
            Row::Capacity => format!("Máx. {} criaturas", c.max_entities()),
            Row::Freeze | Row::Peaceful | Row::ChunkLoad => {
                if c.level(self.upgrade()).0 > 0 { "Instalado".into() } else { "No instalado".into() }
            }
        }
    }

    /// Qué cambia con la siguiente mejora, si la hay.
    pub fn next_effect(self, c: &SpawnerConfig) -> Option<String> {
        let mut n = c.clone();
        n.apply_upgrade(self.upgrade(), &|_| u32::MAX).ok()?;
        Some(match self {
            Row::Radius => format!("Siguiente: {} bloques", n.radius),
            Row::Speed => format!("Nivel {}: cada {} s", n.speed_level, n.interval_secs()),
            Row::Capacity => format!("Nivel {}: máx. {} criaturas", n.cap_level, n.max_entities()),
            _ => "Se instala una sola vez".into(),
        })
    }
}

/// Qué hay bajo el ratón.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    None,
    Close,
    Toggle,
    /// Botón de una mejora.
    Button(Upgrade),
    /// Fila (para el texto de ayuda), sin botón.
    Row(Row),
    Preview,
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub panel: [f32; 4],
    pub close: [f32; 4],
    pub preview: [f32; 4],
    pub timer: [f32; 4],
    pub mobs: [f32; 4],
    pub toggle: [f32; 4],
    pub rows: [[f32; 4]; 6],
}

pub fn layout(size: [f32; 2]) -> Layout {
    let x = ((size[0] - PANEL_W) / 2.0).floor().max(0.0);
    let y = ((size[1] - PANEL_H) / 2.0).floor().max(0.0);
    let lx = x + 8.0;
    let rx = x + 8.0 + LEFT_W + 8.0;
    let rw = PANEL_W - LEFT_W - 24.0;
    let mut rows = [[0.0; 4]; 6];
    for (i, r) in rows.iter_mut().enumerate() {
        *r = [rx, y + 24.0 + i as f32 * (ROW_H + 1.0), rw, ROW_H];
    }
    Layout {
        panel: [x, y, PANEL_W, PANEL_H],
        close: [x + PANEL_W - 17.0, y + 5.0, 12.0, 12.0],
        preview: [lx, y + 24.0, LEFT_W, 92.0],
        timer: [lx, y + 136.0, LEFT_W, 6.0],
        mobs: [lx, y + 158.0, LEFT_W, 6.0],
        toggle: [lx, y + 172.0, LEFT_W, 20.0],
        rows,
    }
}

/// Botones de una fila: (rect, mejora). La de radio tiene − a la izquierda del +.
pub fn row_buttons(row: Row, r: [f32; 4]) -> Vec<([f32; 4], Upgrade)> {
    let plus = [r[0] + r[2] - 22.0, r[1] + 5.0, 18.0, 18.0];
    match row {
        Row::Radius => vec![([plus[0] - 44.0, plus[1], 18.0, 18.0], Upgrade::RadiusDown), (plus, Upgrade::RadiusUp)],
        _ => vec![(plus, row.upgrade())],
    }
}

pub fn contains(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

pub fn hit(l: &Layout, mouse: [f32; 2]) -> Hit {
    if contains(l.close, mouse) {
        return Hit::Close;
    }
    if contains(l.toggle, mouse) {
        return Hit::Toggle;
    }
    if contains(l.preview, mouse) {
        return Hit::Preview;
    }
    for (row, r) in Row::ALL.iter().zip(l.rows) {
        if !contains(r, mouse) {
            continue;
        }
        for (b, u) in row_buttons(*row, r) {
            if contains(b, mouse) {
                return Hit::Button(u);
            }
        }
        return Hit::Row(*row);
    }
    Hit::None
}

/// Lo que el servidor ha contado y lo que el cliente necesita para dibujar.
pub struct Model<'a> {
    pub cfg: &'a SpawnerConfig,
    /// Nombre de la criatura ya traducido.
    pub mob_name: &'a str,
    /// Unidades de cada `MATERIALS` en el inventario del jugador.
    pub have: [u32; MATERIALS.len()],
    pub creative: bool,
    pub nearby: u32,
    /// Progreso hacia la próxima generación, 0..1.
    pub progress: f32,
    /// Aviso del último intento (texto, éxito) y cuánto le queda (1 → 0).
    pub message: Option<(&'a str, bool, f32)>,
    pub keys: &'a ClientKeys,
    /// Criatura y variante para la vista previa.
    pub entity: Option<&'a mod_api::GuiEntity>,
    pub egg: Option<ItemKey>,
    /// Ticks de reloj, para animaciones.
    pub clock: f32,
    /// Nombre traducido de un material (`MATERIALS[i]`).
    pub material_name: &'a dyn Fn(usize) -> String,
}

/// Claves resueltas al registrar (iconos de filas, materiales, spawner).
#[derive(Clone, Copy)]
pub struct ClientKeys {
    pub spawner: ItemKey,
    pub materials: [ItemKey; MATERIALS.len()],
    pub icons: [ItemKey; 6],
    pub eggs: [ItemKey; 4],
}

impl Model<'_> {
    fn have(&self, id: &str) -> u32 {
        if self.creative {
            return u32::MAX;
        }
        MATERIALS.iter().position(|m| *m == id).map_or(0, |i| self.have[i])
    }

    fn affordable(&self, u: Upgrade) -> bool {
        self.cfg.is_configured() && u.cost(self.cfg).is_some_and(|c| c.iter().all(|(id, n)| self.have(id) >= *n))
    }
}

// Paleta: pizarra oscura con acentos de alma (cian) y amatista.
const INK: u32 = 0xFF_E8_EE_F5;
const MUTED: u32 = 0xFF_8C_9A_AE;
const GOLD: u32 = 0xFF_F2_C9_4C;
const GOOD: u32 = 0xFF_6F_E3_A8;
const BAD: u32 = 0xFF_FF_6B_6B;
const SOUL: u32 = 0xFF_4F_D8_E8;

pub fn sprite(name: &str) -> String {
    format!("advanced_spawners:gui/sprites/{name}")
}

pub fn render(d: &mut dyn DrawContext, size: [f32; 2], mouse: [f32; 2], m: &Model<'_>) {
    let l = layout(size);
    let [px, py, pw, ph] = l.panel;
    d.fill([0.0, 0.0, size[0], size[1]], 0x90_05_06_0A);
    if !d.sprite(&sprite("panel"), [0.0, 0.0, 648.0, 412.0], l.panel, None) {
        // Sin textura: marco dibujado.
        d.fill([px - 1.0, py - 1.0, pw + 2.0, ph + 2.0], 0xFF_3A_2D_5C);
        d.fill_gradient(l.panel, 0xF2_1B_1F_2B, 0xF2_10_12_1A);
    }
    // Cabecera.
    d.item(m.keys.spawner, [px + 7.0, py + 4.0], 14.0);
    let title = if m.cfg.is_configured() { format!("Spawner de {}", m.mob_name) } else { "Spawner vacío".to_owned() };
    d.text(&title, [px + 25.0, py + 7.0], INK, true);
    let hover_close = contains(l.close, mouse);
    d.text("✕", [l.close[0] + 3.0, l.close[1] + 2.0], if hover_close { BAD } else { MUTED }, true);

    draw_preview(d, &l, mouse, m);
    draw_status(d, &l, mouse, m);
    let mut tip: Option<Vec<Text>> = None;
    for (row, r) in Row::ALL.iter().zip(l.rows) {
        if let Some(t) = draw_row(d, *row, r, mouse, m) {
            tip = Some(t);
        }
    }
    if let Some((text, ok, left)) = m.message {
        let a = ((left * 4.0).min(1.0) * 255.0) as u32;
        let w = d.text_width(text);
        let at = [(px + (pw - w) / 2.0).floor(), py + ph + 4.0];
        d.fill([at[0] - 4.0, at[1] - 3.0, w + 8.0, 14.0], (a * 3 / 4) << 24 | 0x00_0B_0D_14);
        let c = if ok { GOOD } else { BAD };
        d.text(text, at, (a.max(5)) << 24 | (c & 0x00FF_FFFF), true);
    }
    if let Some(t) = tip {
        let _ = d.gui_tooltip(&t, mouse);
    }
}

fn draw_preview(d: &mut dyn DrawContext, l: &Layout, mouse: [f32; 2], m: &Model<'_>) {
    let p = l.preview;
    if !d.sprite(&sprite("preview"), [0.0, 0.0, 216.0, 184.0], p, None) {
        d.fill_gradient(p, 0xFF_0E_1A_24, 0xFF_1C_10_2A);
    }
    let Some(entity) = m.entity.filter(|_| m.cfg.is_configured()) else {
        // Vacío: huevos que se van alternando y una pista.
        let egg = m.keys.eggs[((m.clock / 20.0) as usize) % m.keys.eggs.len()];
        let bob = (m.clock / 8.0).sin() * 2.0;
        d.item(egg, [p[0] + p[2] / 2.0 - 16.0, p[1] + 22.0 + bob], 32.0);
        centered(d, "Usa un", [p[0], p[1] + 62.0, p[2], 9.0], MUTED);
        centered(d, "Spawner Egg", [p[0], p[1] + 73.0, p[2], 9.0], GOLD);
        return;
    };
    let scale = mob_scale(m.cfg.mob.as_deref().unwrap_or(""));
    let look = if contains(p, mouse) {
        mod_api::GuiEntityLook::At(mouse)
    } else {
        mod_api::GuiEntityLook::Turned { yaw: m.clock * 2.0 % 360.0, pitch: 0.0 }
    };
    let view = mod_api::GuiEntityView::new([p[0] + 2.0, p[1] + 2.0, p[0] + p[2] - 2.0, p[1] + p[3] - 2.0], scale, 0.0, look);
    if d.entity(entity, view).is_err() {
        if let Some(egg) = m.egg {
            d.item(egg, [p[0] + p[2] / 2.0 - 16.0, p[1] + p[3] / 2.0 - 16.0], 32.0);
        }
    }
    if m.cfg.freeze {
        d.text("❄", [p[0] + 4.0, p[1] + 4.0], SOUL, true);
    }
    if m.cfg.peaceful {
        d.text("❤", [p[0] + p[2] - 11.0, p[1] + 4.0], 0xFF_FF_8F_B8, true);
    }
}

/// Bloques por píxel según el tamaño de la criatura, para que quepa en la vista previa.
pub fn mob_scale(mob: &str) -> f32 {
    let path = mob.rsplit(':').next().unwrap_or(mob);
    match path {
        "ghast" | "happy_ghast" | "ender_dragon" => 9.0,
        "wither" | "ravager" | "iron_golem" | "hoglin" | "zoglin" | "sniffer" | "camel" | "warden" | "elder_guardian" => 20.0,
        "enderman" | "giant" => 22.0,
        "chicken" | "bat" | "bee" | "silverfish" | "endermite" | "parrot" | "rabbit" | "frog" | "tadpole" | "allay" | "vex" | "cod"
        | "salmon" | "tropical_fish" | "pufferfish" | "armadillo" => 44.0,
        _ => 30.0,
    }
}

fn draw_status(d: &mut dyn DrawContext, l: &Layout, mouse: [f32; 2], m: &Model<'_>) {
    let c = m.cfg;
    let full = m.nearby >= c.max_entities();
    let (label, color) = if !c.is_configured() {
        ("Sin criatura", MUTED)
    } else if !c.active {
        ("En pausa", MUTED)
    } else if full {
        ("Al límite", GOLD)
    } else {
        ("Activo", GOOD)
    };
    let y = l.preview[1] + l.preview[3] + 4.0;
    let dot = [l.preview[0], y + 1.0, 6.0, 6.0];
    d.fill(dot, color);
    d.text(label, [l.preview[0] + 10.0, y], color, true);

    // Temporizador.
    let t = l.timer;
    let secs = if c.is_configured() { ((1.0 - m.progress) * c.interval_secs() as f32).ceil() as u32 } else { 0 };
    d.text("Próxima", [t[0], t[1] - 10.0], MUTED, false);
    let s = format!("{secs} s");
    let w = d.text_width(&s);
    d.text(&s, [t[0] + t[2] - w, t[1] - 10.0], INK, false);
    bar(d, t, if c.active && !full { m.progress } else { 0.0 }, SOUL);

    // Criaturas.
    let b = l.mobs;
    d.text("Criaturas", [b[0], b[1] - 10.0], MUTED, false);
    let s = format!("{}/{}", m.nearby, c.max_entities());
    let w = d.text_width(&s);
    d.text(&s, [b[0] + b[2] - w, b[1] - 10.0], if full { GOLD } else { INK }, false);
    bar(d, b, m.nearby as f32 / c.max_entities().max(1) as f32, if full { GOLD } else { GOOD });

    let label = if c.active { "Pausar" } else { "Reanudar" };
    let hover = contains(l.toggle, mouse);
    let _ = d.widget_button(l.toggle, &Text::literal(label), c.is_configured(), hover);
}

fn bar(d: &mut dyn DrawContext, r: [f32; 4], f: f32, color: u32) {
    d.fill([r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], 0xFF_05_06_0A);
    d.fill(r, 0xFF_23_27_33);
    let w = (r[2] * f.clamp(0.0, 1.0)).floor();
    if w > 0.0 {
        d.fill_gradient([r[0], r[1], w, r[3]], color, shade(color));
    }
}

fn shade(c: u32) -> u32 {
    let ch = |s: u32| ((c >> s & 0xFF) * 3 / 5) << s;
    0xFF00_0000 | ch(16) | ch(8) | ch(0)
}

fn centered(d: &mut dyn DrawContext, text: &str, r: [f32; 4], color: u32) {
    let w = d.text_width(text);
    d.text(text, [(r[0] + (r[2] - w) / 2.0).floor(), r[1]], color, true);
}

/// Dibuja una fila; devuelve su ayuda si el ratón está encima.
fn draw_row(d: &mut dyn DrawContext, row: Row, r: [f32; 4], mouse: [f32; 2], m: &Model<'_>) -> Option<Vec<Text>> {
    let c = m.cfg;
    let hover = contains(r, mouse);
    let bg = if hover { "row_hover" } else { "row" };
    if !d.sprite(&sprite(bg), [0.0, 0.0, 392.0, 56.0], r, None) {
        d.fill(r, if hover { 0xC0_2A_30_44 } else { 0xA0_1A_1E_2A });
    }
    let icon_i = Row::ALL.iter().position(|x| *x == row).unwrap_or(0);
    d.item(m.keys.icons[icon_i], [r[0] + 5.0, r[1] + 6.0], 16.0);
    let tx = r[0] + 26.0;
    d.text(row.title(), [tx, r[1] + 5.0], if c.is_configured() { INK } else { MUTED }, true);
    d.text(&row.value(c), [tx, r[1] + 16.0], MUTED, false);

    // Marcas de nivel junto al título.
    let (lvl, max) = c.level(row.upgrade());
    if matches!(row, Row::Speed | Row::Capacity) {
        let start = tx + d.text_width(row.title()) + 5.0;
        for i in 0..max {
            let on = i < lvl;
            d.fill([start + i as f32 * 5.0, r[1] + 7.0, 4.0, 4.0], if on { SOUL } else { 0xFF_3A_40_52 });
        }
    }

    // Coste y botones (derecha).
    let buttons = row_buttons(row, r);
    let mut tip = None;
    for (b, u) in &buttons {
        let cost = u.cost(c);
        let can = m.affordable(*u);
        let hb = contains(*b, mouse);
        let label = if *u == Upgrade::RadiusDown { "-" } else { "+" };
        match cost {
            Some(cost) if c.is_configured() => {
                // Materiales a la izquierda del botón.
                let mut x = b[0] - 2.0;
                for (id, n) in cost.iter().rev() {
                    x -= 18.0;
                    let i = MATERIALS.iter().position(|q| q == id).unwrap_or(0);
                    let enough = m.have(id) >= *n;
                    if !enough {
                        d.fill([x - 1.0, b[1] - 1.0, 18.0, 18.0], 0x70_FF_30_30);
                    }
                    let count = n.to_string();
                    match ItemStack::new(m.keys.materials[i], *n) {
                        Some(stack) => d.gui_draw_item_with(&stack, [x, b[1]], if *n > 1 { Some(count.as_str()) } else { None }),
                        None => {
                            d.item(m.keys.materials[i], [x, b[1]], 16.0);
                        }
                    }
                }
                let _ = d.widget_button(*b, &Text::literal(label), can, hb);
            }
            _ if !c.is_configured() => {
                let _ = d.widget_button(*b, &Text::literal(label), false, false);
            }
            _ => {
                // Al máximo o instalada.
                let done = if max == 1 { "✔" } else { "MÁX" };
                let w = d.text_width(done);
                d.text(done, [b[0] + b[2] - w - 2.0, b[1] + 5.0], if max == 1 { GOOD } else { GOLD }, true);
            }
        }
        if hb && hover {
            tip = Some(tooltip(row, *u, m));
        }
    }
    if hover && tip.is_none() {
        tip = Some(tooltip(row, row.upgrade(), m));
    }
    tip
}

fn tooltip(row: Row, u: Upgrade, m: &Model<'_>) -> Vec<Text> {
    let c = m.cfg;
    let mut lines = vec![Text::literal(row.title()), Text::literal(format!("§7{}", row.describe()))];
    if !c.is_configured() {
        lines.push(Text::literal("§cPrimero pon un Spawner Egg en el spawner."));
        return lines;
    }
    lines.push(Text::literal(format!("§fAhora: {}", row.value(c))));
    let mut next = c.clone();
    match u.cost(c) {
        None => lines.push(Text::literal("§6Ya está al máximo.")),
        Some(cost) => {
            if next.apply_upgrade(u, &|_| u32::MAX).is_ok() {
                let effect = match u {
                    Upgrade::RadiusDown => format!("Bajar a {} bloques", next.radius),
                    _ => row.next_effect(c).unwrap_or_default(),
                };
                lines.push(Text::literal(format!("§b{effect}")));
            }
            lines.push(Text::literal("§7Necesitas:"));
            for (id, n) in cost {
                let i = MATERIALS.iter().position(|q| q == id).unwrap_or(0);
                let have = m.have(id);
                let color = if have >= *n { "§a" } else { "§c" };
                let have_txt = if m.creative { "∞".to_owned() } else { have.to_string() };
                lines.push(Text::literal(format!("{color} {n}× {} §8(tienes {have_txt})", (m.material_name)(i))));
            }
            lines.push(Text::literal("§8También puedes usar el material sobre el bloque."));
        }
    }
    lines
}

/// Texto de una mejora aplicada, para el aviso.
pub fn applied_text(u: Upgrade, c: &SpawnerConfig) -> String {
    match u {
        Upgrade::RadiusUp | Upgrade::RadiusDown => format!("Radio: {} bloques", c.radius),
        Upgrade::Speed => format!("Velocidad {}: cada {} s", c.speed_level, c.interval_secs()),
        Upgrade::Capacity => format!("Capacidad {}: máx. {} criaturas", c.cap_level, c.max_entities()),
        Upgrade::Freeze => "Congelación instalada".into(),
        Upgrade::Peaceful => "Modo pacífico instalado".into(),
        Upgrade::ChunkLoad => "Carga de chunks instalada".into(),
    }
}

pub fn refusal_text(r: &rules::Refusal, name: &dyn Fn(&str) -> String) -> String {
    use rules::Refusal::*;
    let need = |need: &[(&str, u32)]| need.iter().map(|(i, n)| format!("{n} {}", name(i))).collect::<Vec<_>>().join(" + ");
    match r {
        EmptySpawner => "El spawner está vacío: usa primero un Spawner Egg".into(),
        AlreadyConfigured => "Este spawner ya tiene criatura".into(),
        RadiusAtMax => "El radio ya está al máximo (12)".into(),
        RadiusAtMin => "El radio ya está al mínimo (4)".into(),
        AlreadyInstalled => "Esa mejora ya está instalada".into(),
        MaxLevel => "Ya está en el último nivel".into(),
        WrongMaterial { need: n } => format!("Ahora toca: {}", need(n)),
        Missing { need: n } => format!("Faltan materiales: {}", need(n)),
        NotAMaterial => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_fits_common_gui_sizes() {
        for size in [[427.0, 240.0], [480.0, 270.0], [640.0, 360.0], [960.0, 540.0]] {
            let l = layout(size);
            let p = l.panel;
            assert!(p[0] >= 0.0 && p[1] >= 0.0 && p[0] + p[2] <= size[0] && p[1] + p[3] <= size[1], "{size:?}");
            let last = l.rows[5];
            assert!(last[1] + last[3] <= p[1] + p[3], "las filas caben en el panel");
            assert!(l.toggle[1] + l.toggle[3] <= p[1] + p[3]);
        }
    }

    #[test]
    fn clicks_find_buttons_rows_and_close() {
        let l = layout([640.0, 360.0]);
        let center = |r: [f32; 4]| [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0];
        assert_eq!(hit(&l, center(l.close)), Hit::Close);
        assert_eq!(hit(&l, center(l.toggle)), Hit::Toggle);
        for (row, r) in Row::ALL.iter().zip(l.rows) {
            for (b, u) in row_buttons(*row, r) {
                assert_eq!(hit(&l, center(b)), Hit::Button(u));
            }
            assert_eq!(hit(&l, [r[0] + 4.0, r[1] + 4.0]), Hit::Row(*row));
        }
        assert_eq!(hit(&l, [1.0, 1.0]), Hit::None);
    }

    #[test]
    fn radius_row_has_minus_and_plus() {
        let b = row_buttons(Row::Radius, [0.0, 0.0, 200.0, 28.0]);
        assert_eq!(b.iter().map(|x| x.1).collect::<Vec<_>>(), vec![Upgrade::RadiusDown, Upgrade::RadiusUp]);
        // Los costes (hasta dos iconos) caben entre el − y el +.
        assert!(b[1].0[0] - (b[0].0[0] + b[0].0[2]) >= 20.0);
    }

    #[test]
    fn next_effect_describes_the_next_level() {
        let mut c = SpawnerConfig::default();
        c.set_mob("minecraft:cow", "").unwrap();
        assert_eq!(Row::Speed.next_effect(&c).as_deref(), Some("Nivel 1: cada 18 s"));
        c.speed_level = 7;
        assert_eq!(Row::Speed.next_effect(&c), None);
    }

    #[test]
    fn big_and_small_mobs_are_scaled() {
        assert!(mob_scale("minecraft:ghast") < mob_scale("minecraft:zombie"));
        assert!(mob_scale("minecraft:chicken") > mob_scale("minecraft:zombie"));
    }
}
