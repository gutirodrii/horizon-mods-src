//! Pantalla de victoria dentro de la arena: enhorabuena, roadmap de la criatura, vista previa del
//! siguiente día y la elección obligatoria entre seguir o volver al mundo. Usa el arte del libro.

use crate::book::{self, BTN_TEXT, GOOD, INK, INK_DIM, LH, TITLE};
use crate::config::{Creature, DAYS};
use crate::progress::Progress;

/// Ticks de celebración (fuegos y enhorabuena) antes de que aparezca la pantalla.
pub const CELEBRATION_TICKS: u32 = 70;

/// Lo que el cliente sabe del día ganado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Won {
    pub creature: Creature,
    pub day: u8,
    /// Experiencia recibida (solo el jefe da).
    pub xp: u32,
    /// Primera vez que se gana este día.
    pub first: bool,
}

impl Won {
    /// Día al que lleva «Continuar», si lo hay (tras el jefe no queda ninguno).
    pub fn next(self) -> Option<u8> {
        (self.day < DAYS).then_some(self.day + 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Continue,
    Leave,
    None,
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub book: book::Layout,
    pub rows: [[f32; 4]; DAYS as usize],
    pub cont: Option<[f32; 4]>,
    pub leave: [f32; 4],
}

const BTN_H: f32 = 18.0;

pub fn layout(size: [f32; 2], won: Won) -> Layout {
    let b = book::layout(size);
    let [lx, ly, lw, lh] = b.left;
    // Bajo el título de la página izquierda, las cinco placas del roadmap.
    let top = ly + 20.0;
    let row_h = ((ly + lh - top) / DAYS as f32).floor();
    let mut rows = [[0.0; 4]; DAYS as usize];
    for (i, r) in rows.iter_mut().enumerate() {
        *r = [lx, top + i as f32 * row_h, lw, row_h - 2.0];
    }
    let [rx, ry, rw, rh] = b.right;
    let leave = [rx, ry + rh - BTN_H, rw, BTN_H];
    let cont = won.next().map(|_| [rx, leave[1] - BTN_H - 3.0, rw, BTN_H]);
    Layout { book: b, rows, cont, leave }
}

pub fn click(l: &Layout, mouse: [f32; 2]) -> Choice {
    if l.cont.is_some_and(|r| book::contains(r, mouse)) {
        Choice::Continue
    } else if book::contains(l.leave, mouse) {
        Choice::Leave
    } else {
        Choice::None
    }
}

/// Texto grande de la enhorabuena: (título, subtítulo).
pub fn congrats(won: Won) -> (String, String) {
    if won.day == DAYS {
        let sub = if won.xp > 0 { format!("Enhorabuena: +{} XP", won.xp) } else { "Enhorabuena".to_owned() };
        let beaten = if won.creature.feminine() { "DERROTADA" } else { "DERROTADO" };
        (format!("¡{} {beaten}!", won.creature.boss_name().to_uppercase()), sub)
    } else {
        let foes = match won.creature {
            Creature::Zombie => "todos los zombis",
            Creature::Skeleton => "todos los esqueletos",
            Creature::Spider => "todas las arañas",
        };
        (format!("¡DÍA {} SUPERADO!", won.day), format!("Enhorabuena, has acabado con {foes}"))
    }
}

/// Opacidad (0..=255) de la enhorabuena según el tick de la celebración: entra y se desvanece.
pub fn congrats_alpha(tick: u32) -> u32 {
    let t = tick.min(CELEBRATION_TICKS);
    let fade_in = (t * 255 / 8).min(255);
    let left = CELEBRATION_TICKS - t;
    let fade_out = (left * 255 / 12).min(255);
    fade_in.min(fade_out)
}

/// Dibuja la enhorabuena centrada en el HUD.
pub fn render_congrats(draw: &mut dyn mod_api::DrawContext, size: [f32; 2], won: Won, tick: u32) {
    let a = congrats_alpha(tick);
    if a < 8 {
        return;
    }
    let (title, sub) = congrats(won);
    let gold = (a << 24) | 0x00_f0_c8_50;
    let white = (a << 24) | 0x00_f0_f0_e0;
    // Escala que deja el título dentro de la pantalla con margen.
    let tw = draw.text_width(&title).max(1.0);
    let scale = (size[0] * 0.8 / tw).clamp(1.0, 3.0).floor();
    let y = size[1] * 0.3;
    draw.fill([0.0, y - 10.0, size[0], 8.0 * scale + 32.0], ((a * 2 / 5) << 24) | 0x00_0a_08_04);
    for (text, s, y, color) in [(&title, scale, y, gold), (&sub, 1.0, y + 8.0 * scale + 6.0, white)] {
        let w = draw.text_width(text) * s;
        let at = [((size[0] - w) / 2.0 / s).round() as i32, (y / s).round() as i32];
        let ops = vec![
            mod_api::GuiDraw::Push(vec![mod_api::client::hud_layout::PoseOp::Scale(s, s)]),
            mod_api::GuiDraw::Text { text: mod_api::Text::literal(text.as_str()), x: at[0], y: at[1], color, shadow: true },
            mod_api::GuiDraw::Pop,
        ];
        let _ = draw.gui_paint(&ops);
    }
}

/// Escribe líneas de un párrafo mientras quepan por encima de `limit`.
fn clipped(draw: &mut dyn mod_api::DrawContext, text: &str, x: f32, y: f32, w: f32, limit: f32, color: u32) -> f32 {
    let lines = book::wrap(text, w, &|s| book::width(draw, s));
    let mut y = y;
    for line in lines {
        if y + LH > limit {
            break;
        }
        book::put(draw, &line, x, y, color);
        y += LH;
    }
    y
}

pub fn render(draw: &mut dyn mod_api::DrawContext, size: [f32; 2], mouse: [f32; 2], won: Won, progress: &Progress) {
    let l = layout(size, won);
    let b = l.book;
    draw.fill([0.0, 0.0, size[0], size[1]], 0xB0_00_00_00);
    draw.sprite(&book::sprite_name("fondo"), [0.0, 0.0, 880.0, 554.0], b.book, None);

    // Página izquierda: qué se ha ganado y el roadmap.
    let [lx, ly, lw, _] = b.left;
    let head = if won.day == DAYS { "¡Jefe derrotado!".to_owned() } else { format!("Día {} superado", won.day) };
    book::put(draw, &head, lx, ly, TITLE);
    let reward = match (won.day == DAYS, won.first) {
        (true, true) => format!("+{} XP y Trofeo {}", won.xp, won.creature.name()),
        (true, false) => format!("+{} XP (repetición)", won.xp),
        (false, true) => "Nuevo día desbloqueado".to_owned(),
        (false, false) => "Día repetido".to_owned(),
    };
    book::put(draw, &reward, lx, ly + 9.0, GOOD);
    let id = won.creature.id();
    let done = progress.creature(id).days_completed;
    let next = won.next();
    for (i, r) in l.rows.iter().enumerate() {
        let day = i as u8 + 1;
        let is_next = next == Some(day);
        let open = progress.can_play(id, day);
        let state = if is_next { "boton_hover" } else if open { "boton_normal" } else { "boton_off" };
        book::button(draw, state, *r);
        let mark = if done >= day {
            Some("icono_check")
        } else if !open {
            Some("icono_candado")
        } else if day == DAYS {
            Some("icono_jefe")
        } else {
            None
        };
        let ic = (r[3] - 4.0).clamp(8.0, 14.0);
        if let Some(m) = mark {
            book::icon(draw, m, [r[0] + 6.0, r[1] + (r[3] - ic) / 2.0], ic);
        }
        let label = if day == DAYS { "Jefe".to_owned() } else { format!("Día {day}") };
        let label = if is_next { format!("» {label}") } else { label };
        let color = if open { BTN_TEXT } else { 0xFF_a0_a0_a0 };
        book::centered(draw, &label, [r[0] + 18.0, r[1], r[2] - 22.0, r[3]], color, r[3] >= 12.0);
    }
    let _ = lw;

    // Página derecha: vista previa del siguiente día o el trofeo.
    let [rx, ry, rw, _] = b.right;
    let limit = l.cont.unwrap_or(l.leave)[1] - 3.0;
    match next {
        Some(day) => {
            book::put(draw, &format!("Siguiente: {}", if day == DAYS { "el jefe".to_owned() } else { format!("día {day}") }), rx, ry, INK_DIM);
            let ih = (rw * 122.0 / 348.0).floor();
            draw.sprite(&book::sprite_name(&book::day_art(won.creature, day)), [0.0, 0.0, 348.0, 122.0], [rx, ry + 9.0, rw, ih], None);
            let mut y = ry + 9.0 + ih + 3.0;
            y = clipped(draw, book::day_name(won.creature, day), rx, y, rw, limit, TITLE);
            let stats = book::day_stats(won.creature, day);
            for (ic, text) in [("icono_calavera", &stats[0]), ("icono_corazon", &stats[1]), ("icono_espada", &stats[2])] {
                if y + 9.0 > limit {
                    break;
                }
                book::icon(draw, ic, [rx, y - 1.0], 8.0);
                book::put(draw, text, rx + 11.0, y, INK);
                y += 9.0;
            }
            clipped(draw, book::day_text(won.creature, day), rx, y + 1.0, rw, limit, INK_DIM);
        }
        None => {
            book::put(draw, &won.creature.completed(), rx, ry, TITLE);
            let s = 40.0_f32.min(rw * 0.4);
            book::icon(draw, "icono_trofeo", [rx + (rw - s) / 2.0, ry + 11.0], s);
            let name = won.creature.name();
            let next = crate::progress::Progress::next_creature(won.creature.id()).and_then(Creature::from_id);
            let text = match (won.first, next) {
                (true, Some(n)) => format!("El Trofeo {name} ya está en tu inventario: colócalo donde quieras. Nueva criatura: {}. Búscala en el Libro de las Arenas.", n.name()),
                (true, None) => format!("El Trofeo {name} ya está en tu inventario: colócalo donde quieras. Pronto llegarán más criaturas."),
                (false, _) => format!("Has vuelto a vencer {}. Puedes repetir cualquier día desde el Libro de las Arenas.", won.creature.to_boss()),
            };
            clipped(draw, &text, rx, ry + 15.0 + s, rw, limit, INK);
        }
    }

    // Botones: obligatorios, la pantalla no se cierra de otra forma.
    if let Some(r) = l.cont {
        let hover = book::contains(r, mouse);
        book::button(draw, if hover { "boton_hover" } else { "boton_normal" }, r);
        let label = if next == Some(DAYS) { "Luchar contra el jefe".to_owned() } else { format!("Continuar al día {}", won.day + 1) };
        book::centered(draw, &label, r, BTN_TEXT, true);
    }
    let hover = book::contains(l.leave, mouse);
    book::button(draw, if hover { "boton_hover" } else { "boton_normal" }, l.leave);
    book::centered(draw, "Volver al mundo", l.leave, BTN_TEXT, true);

    draw.sprite(&book::sprite_name("cabecera"), [0.0, 0.0, 480.0, 256.0], b.banner, None);
    book::centered(draw, "¡VICTORIA!", [b.banner[0], b.banner[1] + b.banner[3] * 0.34, b.banner[2], b.banner[3] * 0.3], 0xFF_f0_c8_50, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY2: Won = Won { creature: Creature::Zombie, day: 2, xp: 0, first: true };
    const BOSS: Won = Won { creature: Creature::Zombie, day: 5, xp: 1000, first: true };

    #[test]
    fn boss_has_no_continue() {
        assert_eq!(DAY2.next(), Some(3));
        assert_eq!(BOSS.next(), None);
        assert!(layout([640.0, 360.0], DAY2).cont.is_some());
        assert!(layout([640.0, 360.0], BOSS).cont.is_none());
    }

    #[test]
    fn buttons_stay_inside_the_right_page() {
        for size in [[427.0, 240.0], [640.0, 360.0], [854.0, 480.0]] {
            let l = layout(size, DAY2);
            let p = l.book.right;
            for r in [l.cont.unwrap(), l.leave] {
                assert!(r[1] >= p[1] && r[1] + r[3] <= p[1] + p[3] + 0.5, "{size:?} {r:?}");
            }
            assert!(l.cont.unwrap()[1] + BTN_H <= l.leave[1], "los botones se solapan");
            for r in l.rows {
                assert!(r[3] > 4.0 && r[1] + r[3] <= l.book.left[1] + l.book.left[3] + 0.5);
            }
        }
    }

    #[test]
    fn clicks_pick_a_choice() {
        let l = layout([640.0, 360.0], DAY2);
        let c = l.cont.unwrap();
        assert_eq!(click(&l, [c[0] + 3.0, c[1] + 3.0]), Choice::Continue);
        assert_eq!(click(&l, [l.leave[0] + 3.0, l.leave[1] + 3.0]), Choice::Leave);
        assert_eq!(click(&l, [1.0, 1.0]), Choice::None);
        let l = layout([640.0, 360.0], BOSS);
        assert_eq!(click(&l, [c[0] + 3.0, c[1] + 3.0]), Choice::None);
    }

    #[test]
    fn congrats_fades_in_and_out() {
        assert_eq!(congrats_alpha(0), 0);
        assert_eq!(congrats_alpha(30), 255);
        assert_eq!(congrats_alpha(CELEBRATION_TICKS), 0);
        assert!(congrats(BOSS).1.contains("1000"));
        assert!(congrats(DAY2).0.contains('2'));
    }
}
