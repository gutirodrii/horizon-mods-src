//! Libro de las Arenas: interfaz propia dibujada con arte del mod (libro abierto, pestañas de piedra,
//! ilustraciones por día). La geometría y los textos son puros; solo `render` toca el dibujo.

use crate::config::{Creature, DAYS};
use crate::progress::Progress;

/// Relación de aspecto del libro (ancho / alto) de `fondo.png`.
const BOOK_RATIO: f32 = 880.0 / 540.0;
/// Escala del texto: las páginas son pequeñas, así que se dibuja más fino que el de la interfaz.
pub(crate) const TS: f32 = 0.67;
/// Alto de línea del texto escalado.
pub(crate) const LH: f32 = 7.5;
const TAB_W: f32 = 38.0;
const TAB_H: f32 = 30.0;

pub(crate) const INK: u32 = 0xFF_2e_21_13;
pub(crate) const INK_DIM: u32 = 0xFF_6b_5a_40;
pub(crate) const TITLE: u32 = 0xFF_7a_1f_1f;
pub(crate) const GOOD: u32 = 0xFF_2f_5a_1f;
pub(crate) const WHITE: u32 = 0xFF_FF_FF_FF;
pub(crate) const BTN_TEXT: u32 = 0xFF_e8_f0_d8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Inicio,
    Creature(Creature),
    Guia,
}

pub const TABS: [Tab; 5] = [
    Tab::Inicio,
    Tab::Creature(Creature::Zombie),
    Tab::Creature(Creature::Skeleton),
    Tab::Creature(Creature::Spider),
    Tab::Guia,
];

impl Tab {
    pub fn title(self) -> &'static str {
        match self {
            Tab::Inicio => "Inicio",
            Tab::Creature(c) => c.name(),
            Tab::Guia => "Guía de portales",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Tab::Inicio => "icono_calavera",
            Tab::Creature(Creature::Zombie) => "icono_carne",
            Tab::Creature(Creature::Skeleton) => "icono_hueso",
            Tab::Creature(Creature::Spider) => "icono_arana",
            Tab::Guia => "icono_trofeo",
        }
    }
}

/// Ilustración del día de una criatura (348x122).
pub fn day_art(c: Creature, day: u8) -> String {
    match c {
        Creature::Zombie => format!("dia{day}"),
        Creature::Skeleton => format!("esq_dia{day}"),
        Creature::Spider => format!("ara_dia{day}"),
    }
}

/// Retrato de la criatura (256x256).
pub fn portrait(c: Creature) -> &'static str {
    match c {
        Creature::Zombie => "retrato_zombie",
        Creature::Skeleton => "retrato_esqueleto",
        Creature::Spider => "retrato_arana",
    }
}

pub(crate) fn sprite_name(n: &str) -> String {
    format!("mobs_arena:gui/sprites/{n}")
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub book: [f32; 4],
    pub banner: [f32; 4],
    pub tabs: [[f32; 4]; TABS.len()],
    /// Página izquierda y derecha (zona de contenido).
    pub left: [f32; 4],
    pub right: [f32; 4],
    pub days: [[f32; 4]; DAYS as usize],
    pub play: [f32; 4],
}

pub fn layout(size: [f32; 2]) -> Layout {
    let mut bw = (size[0] - TAB_W - 16.0).clamp(300.0, 520.0);
    if bw / BOOK_RATIO > size[1] - 30.0 {
        bw = ((size[1] - 30.0) * BOOK_RATIO).max(240.0);
    }
    let bh = bw / BOOK_RATIO;
    let total = bw + TAB_W + 6.0;
    let x0 = ((size[0] - total) / 2.0).floor().max(0.0);
    let by = (((size[1] - bh) / 2.0) + 10.0).floor().max(26.0);
    let bx = x0 + TAB_W + 6.0;
    let book = [bx, by, bw, bh];
    let page = |fx: f32| [bx + bw * fx, by + bh * 0.2, bw * 0.28, bh * 0.6];
    let left = page(0.14);
    let right = page(0.58);
    let banner_w = 130.0_f32.min(bw * 0.4);
    let banner = [bx + (bw - banner_w) / 2.0, by - 26.0, banner_w, banner_w * 256.0 / 480.0];
    let mut tabs = [[0.0; 4]; TABS.len()];
    for (i, t) in tabs.iter_mut().enumerate() {
        *t = [x0, by + 12.0 + i as f32 * (TAB_H + 4.0), TAB_W, TAB_H];
    }
    let row_h = (left[3] / DAYS as f32).floor();
    let mut days = [[0.0; 4]; DAYS as usize];
    for (i, d) in days.iter_mut().enumerate() {
        *d = [left[0], left[1] + i as f32 * row_h, left[2], row_h - 2.0];
    }
    let play = [right[0], right[1] + right[3] - 20.0, right[2], 20.0];
    Layout { book, banner, tabs, left, right, days, play }
}

pub fn contains(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Tab(Tab),
    Day(u8),
    /// Dentro de una arena, el botón de la página derecha sirve para abandonarla.
    Abandon,
    None,
}

/// Qué hay bajo el cursor. El libro solo informa: a las arenas se entra por su portal.
pub fn click(l: &Layout, tab: Tab, mouse: [f32; 2], in_arena: bool) -> Click {
    for (t, r) in TABS.iter().zip(l.tabs) {
        if contains(r, mouse) {
            return Click::Tab(*t);
        }
    }
    if let Tab::Creature(_) = tab {
        for (i, r) in l.days.iter().enumerate() {
            if contains(*r, mouse) {
                return Click::Day(i as u8 + 1);
            }
        }
        if contains(l.play, mouse) && in_arena {
            return Click::Abandon;
        }
    }
    Click::None
}

/// Parte `text` en líneas de ancho máximo `max` según `measure`.
pub fn wrap(text: &str, max: f32, measure: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let candidate = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if measure(&candidate) > max && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                line = word.to_owned();
            } else {
                line = candidate;
            }
        }
        lines.push(line);
    }
    lines
}

/// Nombre de cada día de la criatura.
pub fn day_name(c: Creature, day: u8) -> &'static str {
    const ZOMBIE: [&str; 5] = [
        "Cementerio abandonado",
        "Cripta cuadrada",
        "Necrópolis triangular",
        "Fortaleza de los muertos",
        "Reino de ultratumba",
    ];
    const SKELETON: [&str; 5] = [
        "Cañón de los fósiles",
        "Catacumbas de hueso",
        "Puestos de arqueros",
        "Osario fortificado",
        "Coliseo de huesos",
    ];
    const SPIDER: [&str; 5] = [
        "Bosque amortajado",
        "Mina infestada",
        "Barranco de los capullos",
        "Ciudadela de seda",
        "Trono de la tejedora",
    ];
    let i = usize::from(day.clamp(1, DAYS) - 1);
    match c {
        Creature::Zombie => ZOMBIE[i],
        Creature::Skeleton => SKELETON[i],
        Creature::Spider => SPIDER[i],
    }
}

/// Descripción de cada día de la criatura.
pub fn day_text(c: Creature, day: u8) -> &'static str {
    const ZOMBIE: [&str; 5] = [
        "Lápidas, árboles muertos y faroles de almas. Un único frente: los zombis llegan por el norte.",
        "Criptas en las esquinas, rejas y tumbas abiertas. Dos frentes opuestos.",
        "Barro, huesos y agua oscura. Tres frentes, uno por cada lado del triángulo.",
        "Fortaleza de piedra negra con torres. Cuatro frentes y zombis equipados.",
        "Necrópolis monumental. El Zombie colosal usa el Pisotón de ultratumba.",
    ];
    const SKELETON: [&str; 5] = [
        "Arena y fósiles gigantes. La mitad dispara con arco y la otra mitad ataca con espadas de hueso.",
        "Pilares de hueso y muretes-osario donde cubrirse de las flechas. Dos frentes.",
        "Torres de vigía en ruinas sobre arena roja. Tres frentes de arqueros y espadachines.",
        "Fortaleza de arenisca y hueso. Cuatro frentes; arcos y espadas encantados y armaduras.",
        "El Esqueleto colosal desata una lluvia de huesos: solo te salva estar bajo techo.",
    ];
    const SPIDER: [&str; 5] = [
        "Troncos secos y seda. Las arañas trepan los muros y las de cueva envenenan. Un frente.",
        "Pilares y vigas con telarañas. Más arañas venenosas y dos frentes opuestos.",
        "Capullos enormes entre toba y raíces. Tres frentes; las telarañas te frenan a ti, no a ellas.",
        "Pizarra envuelta en seda. Cuatro frentes de arañas veloces, fuertes, duras o invisibles.",
        "La Araña colosal marca dónde estás y salta: sal del círculo o te atrapará en su seda.",
    ];
    let i = usize::from(day.clamp(1, DAYS) - 1);
    match c {
        Creature::Zombie => ZOMBIE[i],
        Creature::Skeleton => SKELETON[i],
        Creature::Spider => SPIDER[i],
    }
}

pub const INTRO: &str = "Cada criatura tiene su propia dimensión con cinco arenas: cuatro días de oleadas cada vez mayores y un jefe final. Supera un día para abrir el siguiente. Al derrotar al jefe ganas su trofeo y se desbloquea la siguiente criatura.\n\nSolo se entra por su portal: mira cómo montarlo en la guía.";

/// Guía: los portales en la página izquierda y lo demás en la derecha.
pub const GUIDE: [&[(&str, &str)]; 2] = [
    &[
        ("Portal Zombie", "64 carnes podridas y 4 cubos de agua: 4 cubos de jugo. Hueco de 2x2 en tierra."),
        ("Portal Esqueleto", "Con 64 huesos, 4 médulas óseas. Hueco de 2x2 en bloques de hueso."),
        ("Portal Araña", "Con 64 hilos, 4 sacos de huevos. Hueco de 2x2 en lana blanca."),
    ],
    &[
        ("Cómo se montan", "Rodea el hueco, pon base debajo, llénalo y métete. Es la única entrada."),
        ("Las reglas", "Los enemigos dan experiencia, no botín. Si mueres, repites el día sin perder nada."),
        ("Salir", "Al ganar eliges seguir o volver. Dentro, este libro te deja abandonar."),
    ],
];

fn day_shape(day: u8) -> &'static str {
    match day {
        1 => "círculo de 48",
        2 => "cuadrado de 48",
        3 => "triángulo de 64",
        4 => "cuadrado de 96",
        _ => "cuadrado de 160",
    }
}

/// Estadísticas del día para las filas con icono: (enemigos, vida, daño, forma).
pub fn day_stats(c: Creature, day: u8) -> [String; 4] {
    let spec = c.spec();
    let s = spec.stats(day);
    let enemies = if day == DAYS { "1 jefe".to_owned() } else { format!("{} enemigos", spec.enemy_count(day)) };
    [enemies, format!("{:.0} PV", s.health), format!("{:.1} de daño", s.damage), day_shape(day).to_owned()]
}

/// Estado que el cliente conoce: el progreso que le manda el servidor.
pub struct View<'a> {
    pub progress: &'a Progress,
    pub known: bool,
    pub in_arena: bool,
    pub tab: Tab,
    pub day: u8,
}

/// Estado de un día para la página derecha: `(texto, si es bueno)`. El portal lleva al primero sin
/// superar o, con la criatura completada, otra vez al jefe.
pub fn day_state(progress: &Progress, c: Creature, day: u8) -> (&'static str, bool) {
    if day == progress.next_day(c.id()).unwrap_or(DAYS) {
        ("Te espera en el portal", true)
    } else if progress.creature(c.id()).days_completed >= day {
        ("Superado", true)
    } else {
        ("Bloqueado", false)
    }
}

pub(crate) fn icon(draw: &mut dyn mod_api::DrawContext, name: &str, at: [f32; 2], size: f32) {
    draw.sprite(&sprite_name(name), [0.0, 0.0, 64.0, 64.0], [at[0].floor(), at[1].floor(), size, size], None);
}

/// Texto fino: se dibuja con la matriz escalada para que quepa en las páginas.
pub(crate) fn put(draw: &mut dyn mod_api::DrawContext, text: &str, x: f32, y: f32, color: u32) {
    let at = [(x / TS).round() as i32, (y / TS).round() as i32];
    let ops = vec![
        mod_api::GuiDraw::Push(vec![mod_api::client::hud_layout::PoseOp::Scale(TS, TS)]),
        mod_api::GuiDraw::Text { text: mod_api::Text::literal(text), x: at[0], y: at[1], color, shadow: false },
        mod_api::GuiDraw::Pop,
    ];
    let _ = draw.gui_paint(&ops);
}

pub(crate) fn width(draw: &dyn mod_api::DrawContext, text: &str) -> f32 {
    draw.text_width(text) * TS
}

pub(crate) fn paragraph(draw: &mut dyn mod_api::DrawContext, text: &str, x: f32, y: f32, w: f32, color: u32) -> f32 {
    let lines = wrap(text, w, &|s| width(draw, s));
    let mut y = y;
    for line in lines {
        put(draw, &line, x, y, color);
        y += LH;
    }
    y
}

pub(crate) fn centered(draw: &mut dyn mod_api::DrawContext, text: &str, rect: [f32; 4], color: u32, shadow: bool) {
    if shadow {
        let w = draw.text_width(text);
        draw.text(text, [(rect[0] + (rect[2] - w) / 2.0).floor(), (rect[1] + (rect[3] - 8.0) / 2.0).floor()], color, true);
    } else {
        let w = width(draw, text);
        put(draw, text, (rect[0] + (rect[2] - w) / 2.0).floor(), (rect[1] + (rect[3] - 8.0 * TS) / 2.0).floor(), color);
    }
}

pub(crate) fn button(draw: &mut dyn mod_api::DrawContext, state: &str, rect: [f32; 4]) {
    let (w, h) = (300.0, 90.0);
    draw.sprite(&sprite_name(state), [0.0, 0.0, w, h], rect, None);
}

pub fn render(draw: &mut dyn mod_api::DrawContext, size: [f32; 2], mouse: [f32; 2], v: &View<'_>) {
    let l = layout(size);
    draw.fill([0.0, 0.0, size[0], size[1]], 0x99_00_00_00);
    draw.sprite(&sprite_name("fondo"), [0.0, 0.0, 880.0, 554.0], l.book, None);

    let prog = v.progress;
    let [lx, ly, lw, lh] = l.left;
    let [rx, ry, rw, _] = l.right;
    match v.tab {
        Tab::Inicio => {
            let s = (lw - 10.0).min(56.0);
            draw.sprite(&sprite_name("retrato_zombie"), [0.0, 0.0, 256.0, 256.0], [lx + (lw - s) / 2.0, ly, s, s], None);
            let mut y = ly + s + 6.0;
            put(draw, "Roadmap", lx, y, TITLE);
            y += 10.0;
            for creature in Creature::ALL {
                let id = creature.id();
                let c = prog.creature(id);
                let unlocked = prog.is_unlocked(id);
                let (name, ic) = (creature.name(), Tab::Creature(creature).icon());
                let (state, color, mark) = if !unlocked {
                    ("bloqueado".to_owned(), INK_DIM, "icono_candado")
                } else if c.boss_defeated {
                    ("completado".to_owned(), GOOD, "icono_check")
                } else {
                    (format!("{}/{} días", c.days_completed, DAYS), INK, ic)
                };
                icon(draw, mark, [lx, y - 1.0], 9.0);
                put(draw, &format!("{name}: {state}"), lx + 12.0, y, color);
                y += 11.0;
            }
            put(draw, "Libro de las Arenas", rx, ry, TITLE);
            paragraph(draw, INTRO, rx, ry + 10.0, rw, INK);
        }
        Tab::Creature(creature) if !prog.is_unlocked(creature.id()) => {
            let s = (lw - 20.0).min(56.0);
            icon(draw, "icono_candado", [lx + (lw - s) / 2.0, ly + (lh - s) / 2.0 - 6.0], s);
            put(draw, creature.name(), rx, ry, INK_DIM);
            let text = match creature.previous() {
                Some(p) => format!("Bloqueado. Derrota {} del día 5 para desbloquear esta criatura.", p.to_boss()),
                None => "Bloqueado.".to_owned(),
            };
            paragraph(draw, &text, rx, ry + 10.0, rw, INK);
        }
        Tab::Creature(creature) => {
            let c = prog.creature(creature.id());
            for (i, r) in l.days.iter().enumerate() {
                let day = i as u8 + 1;
                let can = prog.can_play(creature.id(), day);
                let state = if v.day == day { "boton_hover" } else if can { "boton_normal" } else { "boton_off" };
                button(draw, state, *r);
                let mark = if c.days_completed >= day { Some("icono_check") } else if !can { Some("icono_candado") } else if day == DAYS { Some("icono_jefe") } else { None };
                if let Some(m) = mark {
                    icon(draw, m, [r[0] + 8.0, r[1] + (r[3] - 14.0) / 2.0], 14.0);
                }
                let label = if day == DAYS { "Jefe".to_owned() } else { format!("Día {day}") };
                let color = if can { BTN_TEXT } else { 0xFF_a0_a0_a0 };
                centered(draw, &label, [r[0] + 20.0, r[1], r[2] - 24.0, r[3]], color, true);
            }
            let day = v.day.clamp(1, DAYS);
            draw.sprite(&sprite_name(&day_art(creature, day)), [0.0, 0.0, 348.0, 122.0], [rx, ry, rw, (rw * 122.0 / 348.0).floor()], None);
            let mut y = ry + (rw * 122.0 / 348.0).floor() + 3.0;
            y = paragraph(draw, day_name(creature, day), rx, y, rw, TITLE);
            let stats = day_stats(creature, day);
            for (ic, text) in [("icono_calavera", &stats[0]), ("icono_corazon", &stats[1]), ("icono_espada", &stats[2])] {
                icon(draw, ic, [rx, y - 1.0], 8.0);
                put(draw, text, rx + 11.0, y, INK);
                y += 9.0;
            }
            let limit = l.play[1] - 2.0;
            for line in wrap(day_text(creature, day), rw, &|s| width(draw, s)) {
                if y + 1.0 + LH > limit {
                    break;
                }
                put(draw, &line, rx, y + 1.0, INK_DIM);
                y += LH;
            }
            if v.in_arena {
                button(draw, if contains(l.play, mouse) { "boton_hover" } else { "boton_normal" }, l.play);
                centered(draw, "Abandonar arena", l.play, BTN_TEXT, true);
            } else {
                // Sin botón: el libro informa y a la arena se entra por el portal.
                let (label, good) = day_state(prog, creature, day);
                let w = width(draw, label);
                put(draw, label, rx + (rw - w) / 2.0, l.play[1] + 7.0, if good { GOOD } else { INK_DIM });
            }
        }
        Tab::Guia => {
            for (page, steps) in [l.left, l.right].into_iter().zip(GUIDE) {
                let mut y = page[1];
                for (title, body) in steps {
                    put(draw, title, page[0], y, GOOD);
                    y = paragraph(draw, body, page[0], y + 9.0, page[2], INK) + 4.0;
                }
            }
        }
    }

    // Cabecera colgante y pestañas laterales.
    draw.sprite(&sprite_name("cabecera"), [0.0, 0.0, 480.0, 256.0], l.banner, None);
    centered(draw, "ARENAS", [l.banner[0], l.banner[1] + l.banner[3] * 0.34, l.banner[2], l.banner[3] * 0.3], 0xFF_f0_c8_50, true);
    let mut hovered = None;
    for (t, r) in TABS.iter().zip(l.tabs) {
        let locked = matches!(t, Tab::Creature(c) if !prog.is_unlocked(c.id()));
        let name = if *t == v.tab { "pestana_activa" } else if locked { "pestana_bloqueada" } else { "pestana_normal" };
        let hover = contains(r, mouse);
        let tint = if hover || *t == v.tab { WHITE } else { 0xFF_c4_c4_c4 };
        draw.sprite(&sprite_name(name), [0.0, 0.0, 112.0, 88.0], r, Some(tint));
        let ic = if locked { "icono_candado" } else { t.icon() };
        icon(draw, ic, [r[0] + (r[2] - 16.0) / 2.0, r[1] + (r[3] - 16.0) / 2.0], 16.0);
        if hover {
            hovered = Some((*t, r));
        }
    }
    if let Some((t, r)) = hovered {
        let w = draw.text_width(t.title());
        draw.fill([r[0] + r[2] + 2.0, r[1] + 9.0, w + 8.0, 13.0], 0xE0_10_14_0c);
        draw.text(t.title(), [r[0] + r[2] + 6.0, r[1] + 12.0], 0xFF_e8_f0_d8, false);
    }
    if !v.known {
        draw.text("Sincronizando…", [l.book[0] + 14.0, l.book[1] + l.book[3] - 14.0], 0xFF_d8_d0_b0, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(s: &str) -> f32 {
        s.chars().count() as f32 * 6.0
    }

    #[test]
    fn wrap_respects_width_and_keeps_words() {
        let lines = wrap("uno dos tres cuatro cinco seis", 60.0, &measure);
        assert!(lines.iter().all(|l| measure(l) <= 60.0), "{lines:?}");
        assert_eq!(lines.join(" "), "uno dos tres cuatro cinco seis");
        assert_eq!(wrap("a\nb", 100.0, &measure), vec!["a", "b"]);
    }

    #[test]
    fn layout_fits_the_screen_at_common_sizes() {
        for size in [[427.0, 240.0], [640.0, 360.0], [480.0, 270.0], [854.0, 480.0]] {
            let l = layout(size);
            let [bx, by, bw, bh] = l.book;
            assert!(bx >= 0.0 && bx + bw <= size[0] + 0.5, "ancho en {size:?}");
            assert!(l.banner[1] >= 0.0 && by + bh <= size[1] + 0.5, "alto en {size:?}");
            for t in l.tabs {
                assert!(t[0] >= 0.0 && t[1] + t[3] <= size[1]);
            }
            for r in [l.left, l.right, l.play] {
                assert!(r[0] >= bx && r[0] + r[2] <= bx + bw && r[1] >= by && r[1] + r[3] <= by + bh, "página fuera del libro {r:?}");
            }
            for d in l.days {
                assert!(d[1] + d[3] <= l.left[1] + l.left[3] + 1.0);
            }
        }
    }

    /// La guía no se corta y cabe en las páginas con la ventana más pequeña.
    #[test]
    fn guide_fits_its_pages() {
        let l = layout([427.0, 240.0]);
        for (page, steps) in [l.left, l.right].into_iter().zip(GUIDE) {
            let lines: usize = steps.iter().map(|(_, body)| wrap(body, page[2], &|s| s.chars().count() as f32 * 5.6 * TS).len()).sum();
            let height = lines as f32 * LH + steps.len() as f32 * 13.0 - 4.0;
            assert!(height <= page[3], "{height} de {}", page[3]);
        }
    }

    /// El texto de cada día cabe en las cuatro líneas que quedan sobre el botón.
    #[test]
    fn day_texts_fit_above_the_button() {
        let l = layout([427.0, 240.0]);
        for c in Creature::ALL {
            for day in 1..=DAYS {
                let n = wrap(day_text(c, day), l.right[2], &|s| s.chars().count() as f32 * 5.6 * TS).len();
                assert!(n <= 4, "{} día {day}: {n} líneas", c.name());
            }
        }
    }

    /// Dentro de la arena se puede abandonar; fuera, el libro no lleva a ninguna parte.
    #[test]
    fn clicks_select_tabs_and_days_but_never_enter() {
        let l = layout([640.0, 360.0]);
        let zombie = Tab::Creature(Creature::Zombie);
        let t = l.tabs[TABS.len() - 1];
        assert_eq!(click(&l, Tab::Inicio, [t[0] + 2.0, t[1] + 2.0], false), Click::Tab(Tab::Guia));
        let d = l.days[2];
        assert_eq!(click(&l, zombie, [d[0] + 2.0, d[1] + 2.0], false), Click::Day(3));
        assert_eq!(click(&l, Tab::Guia, [d[0] + 2.0, d[1] + 2.0], false), Click::None);
        let p = [l.play[0] + 2.0, l.play[1] + 2.0];
        assert_eq!(click(&l, zombie, p, false), Click::None);
        assert_eq!(click(&l, zombie, p, true), Click::Abandon);
    }

    #[test]
    fn day_state_points_at_the_day_of_the_portal() {
        let mut p = Progress::default();
        p.complete_day("zombie", 1);
        let texts = |p: &Progress| (1..=DAYS).map(|d| day_state(p, Creature::Zombie, d).0).collect::<Vec<_>>();
        assert_eq!(texts(&p), ["Superado", "Te espera en el portal", "Bloqueado", "Bloqueado", "Bloqueado"]);
        for d in 2..=DAYS {
            p.complete_day("zombie", d);
        }
        assert_eq!(texts(&p), ["Superado", "Superado", "Superado", "Superado", "Te espera en el portal"]);
    }

    #[test]
    fn stats_match_the_config() {
        assert_eq!(day_stats(Creature::Zombie, 1)[0], "10 enemigos");
        assert_eq!(day_stats(Creature::Zombie, 5)[0], "1 jefe");
        assert_eq!(day_stats(Creature::Zombie, 5)[1], "200 PV");
        assert_eq!(day_stats(Creature::Skeleton, 5)[1], "400 PV");
        assert_eq!(day_stats(Creature::Spider, 5)[1], "600 PV");
    }
}
