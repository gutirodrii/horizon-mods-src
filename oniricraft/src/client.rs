//! El cliente: lo que se ve del sueño. La luna de lucidez, el objetivo y el reloj, el Sentido
//! onírico, los avisos en grande, el iris al dormirse y la niebla del Peso.
use std::sync::Mutex;

use mod_api::{ClientHost, DrawContext, Identifier};

use crate::anomaly::{Essence, Rarity};
use crate::dream::{Hud, is_dream_level};
use crate::peso::Peso;
use crate::ui::{self, SMALL};
use crate::{config, lucidity, MOD_ID};

/// Lo que el cliente sabe del sueño.
#[derive(Clone)]
struct View {
    hud: Hud,
    /// Ticks desde el último estado recibido (para que el reloj baje suave).
    since_hud: u32,
    /// Ticks desde que se llegó al sueño (para abrir el iris y el cartel de entrada).
    since_arrival: u32,
    was_in_dream: bool,
    /// Aviso de anomalía detectada: secuencia vista y ticks desde que apareció.
    seen_seq: i32,
    toast_age: u32,
    /// Resumen de la noche: secuencia vista y ticks desde que apareció.
    summary_seq: i32,
    summary_age: u32,
    clock: u32,
}

static VIEW: Mutex<Option<View>> = Mutex::new(None);

fn with_view<R>(f: impl FnOnce(&mut View) -> R) -> R {
    let mut g = VIEW.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(|| View {
        hud: Hud::default(),
        since_hud: 0,
        since_arrival: 0,
        was_in_dream: false,
        seen_seq: 0,
        toast_age: 999,
        summary_seq: 0,
        summary_age: 9999,
        clock: 0,
    }))
}

/// Ticks que se ve el aviso de anomalía detectada y el resumen de la noche.
const TOAST_TICKS: u32 = 100;
const SUMMARY_TICKS: u32 = 280;
/// Ticks del cartel de entrada: empieza cuando el iris ya se abre.
const INTRO_FROM: u32 = 30;
const INTRO_TO: u32 = 220;

/// El servidor manda el estado del sueño.
pub fn receive(hud: Hud) {
    with_view(|v| {
        if hud.toast_seq.0 != v.seen_seq {
            v.seen_seq = hud.toast_seq.0;
            if hud.toast_seq.0 > 0 {
                v.toast_age = 0;
            }
        }
        if hud.summary_seq.0 != v.summary_seq {
            v.summary_seq = hud.summary_seq.0;
            if hud.summary_seq.0 > 0 && !hud.summary.is_empty() {
                v.summary_age = 0;
            }
        }
        v.since_hud = 0;
        v.hud = hud;
    });
}

fn camera_in_dream(host: &dyn ClientHost) -> bool {
    host.camera().is_some_and(|c| is_dream_level(&c.dimension))
}

/// En el sueño no hay inventario: ni el propio ni el creativo se abren.
pub fn blocks_screen(host: &dyn ClientHost, new: &mod_api::ScreenView<'_>) -> bool {
    camera_in_dream(host) && blocked_screen(new.id, new.menu)
}

fn blocked_screen(id: &str, menu: Option<&str>) -> bool {
    (id == "inventory" && menu.is_none()) || id == "creative"
}

pub fn tick(host: &dyn ClientHost) {
    let here = camera_in_dream(host);
    with_view(|v| {
        if here && !v.was_in_dream {
            v.since_arrival = 0;
            v.summary_age = 9999;
        }
        if !here && v.was_in_dream {
            // Fuera del sueño: lo que quedara del sueño se olvida.
            v.hud.in_dream = false;
            v.hud.opening = false;
        }
        v.was_in_dream = here;
        v.clock = v.clock.wrapping_add(1);
        v.since_hud = v.since_hud.saturating_add(1);
        v.since_arrival = v.since_arrival.saturating_add(1);
        v.toast_age = v.toast_age.saturating_add(1);
        v.summary_age = v.summary_age.saturating_add(1);
    });
}

/// Peso activo según el último estado recibido (no se aplica dentro del sueño).
fn peso(host: &dyn ClientHost) -> Peso {
    if camera_in_dream(host) {
        return Peso::Ninguno;
    }
    with_view(|v| if v.hud.peso_ticks.0 > 0 { Peso::from_index(v.hud.peso.0.clamp(0, 4) as u8) } else { Peso::Ninguno })
}

// ───────────────────────────── dibujo ─────────────────────────────

/// La luna: se llena desde abajo con los fragmentos.
pub fn moon(draw: &mut dyn DrawContext, c: [f32; 2], r: f32, fill: f32) {
    ui::disc(draw, c, r + 1.0, 0xFF8A7AB8);
    let rows = (r * 2.0).ceil() as i32;
    for i in 0..rows {
        let y = -r + i as f32 + 0.5;
        let half = (r * r - y * y).max(0.0).sqrt();
        // Altura desde abajo de esta franja, de 0 a 1.
        let from_bottom = 1.0 - (i as f32 + 0.5) / rows as f32;
        let color = if from_bottom <= fill { 0xFFF2E6B8 } else { 0xFF221C38 };
        draw.fill([c[0] - half, c[1] + y - 0.5, half * 2.0, 1.0], color);
    }
    // Cráteres sutiles.
    let k = r / 12.0;
    for (dx, dy, cr) in [(-3.0, -2.0, 1.6), (3.0, 3.0, 2.0), (2.5, -4.0, 1.0)] {
        ui::disc(draw, [c[0] + dx * k, c[1] + dy * k], cr * k, 0x22000000);
    }
}

/// El iris: negro fuera de un círculo de radio `r`.
fn iris(draw: &mut dyn DrawContext, size: [f32; 2], r: f32) {
    let c = [size[0] / 2.0, size[1] / 2.0];
    let outer = (size[0] * size[0] + size[1] * size[1]).sqrt();
    if r <= 0.5 {
        draw.fill([0.0, 0.0, size[0], size[1]], 0xFF000000);
        return;
    }
    let n = 72;
    for i in 0..n {
        let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
        let p = |a: f32, rad: f32| [c[0] + a.cos() * rad, c[1] + a.sin() * rad];
        draw.quad([p(a0, r), p(a0, outer), p(a1, outer), p(a1, r)], 0xFF000000);
        // Un borde violeta, como la luz a través de los párpados.
        draw.quad([p(a0, r), p(a0, r + 6.0), p(a1, r + 6.0), p(a1, r)], 0x66301850);
    }
}

pub fn item_key(host: &dyn ClientHost, id: &str) -> Option<mod_api::ItemKey> {
    host.item_key(&Identifier::parse(id).ok()?)
}

pub fn rarity_of(index: i32) -> Rarity {
    match index {
        1 => Rarity::Rare,
        2 => Rarity::Epic,
        _ => Rarity::Common,
    }
}

/// El Sentido onírico: de 1 a 5 según lo cerca que queda una anomalía sin detectar, y cómo se dice.
pub fn sense(near: i32) -> Option<(u32, &'static str, u32)> {
    Some(match near {
        i32::MIN..=-1 => return None,
        0..=4 => (5, "¡Aquí mismo!", 0xFFFF6A5A),
        5..=10 => (4, "Muy cerca", 0xFFFFA04A),
        11..=18 => (3, "Cerca", 0xFFFFD86A),
        19..=30 => (2, "Tibio", 0xFF8AC8FF),
        _ => (1, "Lejos", 0xFF7A8AD8),
    })
}

/// Opacidad de algo que aparece en `fade_in` ticks y se va en los últimos `fade_out` de `total`.
fn envelope(age: f32, total: f32, fade_in: f32, fade_out: f32) -> f32 {
    if age < 0.0 || age >= total {
        return 0.0;
    }
    (age / fade_in).min((total - age) / fade_out).clamp(0.0, 1.0)
}

pub fn draw_hud(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    let size = draw.size();
    let here = camera_in_dream(host);
    let v = with_view(|v| v.clone());

    // Dormirse: el iris se cierra; mientras se abre el sueño, todo negro; al llegar, se abre.
    let max_r = (size[0] * size[0] + size[1] * size[1]).sqrt() / 2.0;
    if v.hud.opening && !here {
        iris(draw, size, 0.0);
        return;
    }
    if host.mod_screen() == Some(MOD_ID) {
        return;
    }
    if here {
        dream_hud(host, draw, size, &v);
        if v.since_arrival < 50 {
            iris(draw, size, max_r * (v.since_arrival as f32 / 50.0).powf(1.5));
        }
    } else {
        awake_hud(host, draw, size, &v);
        if let Some(t) = host.local_sleep_timer().filter(|t| (1..=100).contains(t)) {
            let k = 1.0 - t as f32 / 100.0;
            iris(draw, size, max_r * k.powf(0.8));
        }
    }
}

fn dream_hud(host: &dyn ClientHost, draw: &mut dyn DrawContext, size: [f32; 2], v: &View) {
    let hud = &v.hud;
    let clock = v.clock as f32;
    let goal = hud.goal.0.max(0);
    let found = hud.found.0.clamp(0, goal);
    let left = (hud.ticks_left.0 - v.since_hud as i32).max(0);
    let bonus = hud.bonus.0.max(0);

    // Poco tiempo: los bordes de la pantalla laten en rojo.
    if hud.in_dream && left <= 200 && found < goal {
        let a = 0.18 + 0.22 * ui::pulse(clock, 16.0);
        draw.fill_gradient([0.0, 0.0, size[0], 28.0], ui::fade(0xFFB01030, a), 0x00B01030);
        draw.fill_gradient([0.0, size[1] - 28.0, size[0], 28.0], 0x00B01030, ui::fade(0xFFB01030, a));
    }

    // Arriba a la izquierda: la luna de lucidez y las esencias recogidas.
    let frags = hud.fragments.0.max(0) as u32;
    let lvl = lucidity::level(frags);
    moon(draw, [20.0, 20.0], 12.0, lucidity::moon_fill(frags));
    draw.text(&format!("Lucidez {lvl}"), [38.0, 8.0], 0xFFE8DCFF, true);
    ui::text(draw, lucidity::name(lvl), 38.0, 19.0, SMALL, 0xFFC8B8E8, true);
    let next = match lucidity::to_next(frags) {
        Some(n) => format!("{frags} fragm. · faltan {n}"),
        None => format!("{frags} fragm. · máxima"),
    };
    ui::text(draw, &next, 38.0, 27.0, SMALL, 0xFFA898C8, true);
    let mut x = 8.0;
    for (e, n) in [(Essence::Reflejo, hud.reflejo.0), (Essence::Eco, hud.eco.0), (Essence::OtroLado, hud.otro.0)] {
        if n <= 0 {
            continue;
        }
        draw.fill([x, 38.0, 18.0, 18.0], 0xCC6A5A8C);
        draw.fill([x + 1.0, 39.0, 16.0, 16.0], 0xCC1A1428);
        if let Some(key) = item_key(host, e.item()) {
            draw.item(key, [x + 1.0, 39.0], 16.0);
        }
        let t = n.to_string();
        let w = draw.text_width(&t);
        draw.text(&t, [x + 18.0 - w, 48.0], 0xFFFFFFFF, true);
        x += 20.0;
    }

    // Arriba en el centro: el objetivo y el reloj.
    if goal > 0 {
        let (pw, ph) = (160.0, 50.0);
        let (px, py) = (((size[0] - pw) / 2.0).round(), 4.0);
        let cx = px + pw / 2.0;
        let done = found >= goal;
        ui::panel(draw, [px, py, pw, ph], 0xC0181030, 0xC00C0818, if done { 0xFFE8C860 } else { 0xFF5A4A8C });
        ui::text(draw, "ANOMALÍAS", px + 6.0, py + 5.0, SMALL, 0xFFA898C8, false);
        ui::right(draw, &format!("{found}/{goal}"), px + pw - 6.0, py + 4.0, 1.0, if done { 0xFFFFE08A } else { 0xFFFFFFFF }, true);
        // Un rombo por anomalía: dorado si ya está encontrada.
        let n = goal.min(15);
        let pitch = 9.0;
        let start = cx - (n as f32 * pitch) / 2.0 + pitch / 2.0;
        for i in 0..n {
            let c = [start + i as f32 * pitch, py + 20.0];
            let lit = i < found;
            // El último encontrado da un latido.
            let pop = if lit && i == found - 1 && v.toast_age < 12 { 1.5 - v.toast_age as f32 / 24.0 } else { 0.0 };
            ui::diamond(draw, c, 4.0 + pop, if lit { 0xFFFFF2B0 } else { 0xFF5A4A8C });
            ui::diamond(draw, c, 2.8 + pop, if lit { 0xFFE8B030 } else { 0xFF181030 });
        }
        // El reloj: cada anomalía le suma tiempo.
        let danger = left <= 200 && !done;
        let color = if done {
            0xFFFFE08A
        } else if danger {
            ui::mix(0xFFFF5A5A, 0xFFFFFFFF, ui::pulse(clock, 10.0) * 0.6)
        } else if left <= 400 {
            0xFFFFB04A
        } else {
            0xFFE8DCFF
        };
        ui::centered(draw, &ui::time_text(left), cx, py + 27.0, 1.5, color, true);
        let initial = config::dream_ticks().max(1) as f32;
        let fill = if danger { 0xFFE04050 } else if left <= 400 { 0xFFE8A040 } else { 0xFF9A7AF0 };
        ui::bar(draw, [px + 8.0, py + 41.0, pw - 16.0, 5.0], left as f32 / initial, 0xFF120C22, fill);
        if v.toast_age < 40 && bonus > 0 && hud.toast_seq.0 > 0 {
            let a = envelope(v.toast_age as f32, 40.0, 3.0, 15.0);
            ui::text(draw, &format!("+{bonus} s"), cx + 28.0, py + 30.0 - v.toast_age as f32 * 0.25, 1.0, ui::fade(0xFF7AFF9A, a), true);
        }

        // El Sentido onírico: cuánto falta hasta la anomalía más cercana.
        if let Some((bars, word, color)) = sense(hud.near.0).filter(|_| !done) {
            let label = "Sentido onírico";
            let (lw, ww) = (ui::width(draw, label, SMALL), ui::width(draw, word, SMALL));
            let total = lw + 5.0 + 5.0 * 9.0 + 3.0 + ww;
            let sx = (cx - total / 2.0).round();
            let sy = py + ph + 4.0;
            ui::text(draw, label, sx, sy, SMALL, 0xFFA898C8, true);
            let beat = if bars == 5 { ui::pulse(clock, 8.0) } else { 0.0 };
            for i in 0..5 {
                let on = i < bars;
                let c = if on { ui::mix(color, 0xFFFFFFFF, beat * 0.5) } else { 0xAA2A2040 };
                draw.fill([sx + lw + 5.0 + i as f32 * 9.0, sy, 7.0, 5.0], c);
            }
            ui::text(draw, word, sx + lw + 5.0 + 45.0 + 3.0, sy, SMALL, color, true);
        }
    }

    // Al entrar: el cartel que dice dónde estás y qué hay que hacer.
    if goal > 0 && (INTRO_FROM..INTRO_TO).contains(&v.since_arrival) {
        let a = envelope((v.since_arrival - INTRO_FROM) as f32, (INTRO_TO - INTRO_FROM) as f32, 20.0, 30.0);
        let cy = (size[1] * 0.30).round();
        let cx = size[0] / 2.0;
        draw.fill_gradient([0.0, cy - 26.0, size[0], 20.0], 0x00080410, ui::fade(0xA0080410, a));
        draw.fill([0.0, cy - 6.0, size[0], 62.0], ui::fade(0xA0080410, a));
        draw.fill_gradient([0.0, cy + 56.0, size[0], 20.0], ui::fade(0xA0080410, a), 0x00080410);
        let title = "ESTÁS SOÑANDO";
        let scale = (3.0f32).min((size[0] - 24.0) / draw.text_width(title).max(1.0));
        ui::centered(draw, title, cx, cy, scale, ui::fade(0xFFE8DCFF, a), true);
        let plural = if goal == 1 { "anomalía" } else { "anomalías" };
        let goal_line = format!("Encuentra {goal} {plural} antes de que amanezca");
        let scale = (1.25f32).min((size[0] - 24.0) / draw.text_width(&goal_line).max(1.0));
        ui::centered(draw, &goal_line, cx, cy + 30.0, scale, ui::fade(0xFFFFE08A, a), true);
        let time_line = format!("Tienes {} · cada anomalía suma +{bonus} s", ui::time_text(config::dream_ticks() as i32));
        ui::centered(draw, &time_line, cx, cy + 45.0, SMALL, ui::fade(0xFFC8B8E8, a), true);
    }

    // Anomalía detectada: su nombre en grande.
    if v.toast_age < TOAST_TICKS && !hud.toast.is_empty() {
        let age = v.toast_age as f32;
        let a = envelope(age, TOAST_TICKS as f32, 4.0, 20.0);
        let rarity = rarity_of(hud.toast_rarity.0);
        let cx = size[0] / 2.0;
        let cy = (size[1] * 0.60).round();
        ui::centered(draw, "ANOMALÍA DETECTADA", cx, cy, SMALL, ui::fade(0xFFA898C8, a), true);
        let pop = 1.5 + 0.6 * (1.0 - age / 6.0).max(0.0);
        let scale = pop.min((size[0] - 24.0) / draw.text_width(&hud.toast).max(1.0));
        ui::centered(draw, &hud.toast, cx, cy + 9.0, scale, ui::fade(rarity.color(), a), true);
        let (note, color) =
            if hud.toast_new { ("¡NUEVA EN EL REGISTRO!".to_owned(), 0xFFFFE08A) } else { (format!("{} · ya registrada", rarity.name()), 0xFFA898C8) };
        ui::centered(draw, &note, cx, cy + 26.0, SMALL, ui::fade(color, a), true);
    }
}

fn awake_hud(host: &dyn ClientHost, draw: &mut dyn DrawContext, size: [f32; 2], v: &View) {
    let p = peso(host);
    if p != Peso::Ninguno {
        let hours = v.hud.peso_ticks.0.max(0) / 1000;
        draw.text(&format!("Peso Onírico: {} · {hours} h", p.name()), [6.0, 6.0], 0xFFB0A0D0, true);
    }
    // Al despertar: cómo fue la noche.
    let lines = &v.hud.summary;
    if v.summary_age >= SUMMARY_TICKS || lines.is_empty() {
        return;
    }
    let a = envelope(v.summary_age as f32, SUMMARY_TICKS as f32, 10.0, 40.0);
    let hint = "Abre el Códice Onírico con su tecla (J) o con el Diario de Sueños";
    let widest = lines.iter().enumerate().map(|(i, l)| ui::width(draw, l, if i == 0 { 1.25 } else { 1.0 })).fold(ui::width(draw, hint, SMALL), f32::max);
    let pw = (widest + 28.0).min(size[0] - 8.0);
    let ph = 20.0 + lines.len() as f32 * 11.0 + 18.0;
    let (px, py) = (((size[0] - pw) / 2.0).round(), 24.0);
    let cx = px + pw / 2.0;
    ui::panel(draw, [px, py, pw, ph], ui::fade(0xE0181030, a), ui::fade(0xE00C0818, a), ui::fade(0xFF7A6AB8, a));
    let mut y = py + 7.0;
    for (i, line) in lines.iter().enumerate() {
        let (scale, color) = match i {
            0 => (1.25, 0xFFE8DCFF),
            _ if line.starts_with('¡') || line.starts_with("Nuevo título") => (1.0, 0xFFFFE08A),
            _ if line.contains("Registro") => (1.0, 0xFF8AD8FF),
            _ if line.starts_with('+') => (1.0, 0xFF9AFFB0),
            _ => (1.0, 0xFFC8C0E0),
        };
        ui::centered(draw, line, cx, y, scale, ui::fade(color, a), true);
        y += if i == 0 { 15.0 } else { 11.0 };
    }
    ui::centered(draw, hint, cx, py + ph - 11.0, SMALL, ui::fade(0xFF8A7AB8, a), false);
}

// ───────────────────────────── incienso ─────────────────────────────

/// Bloque del Incienso y la partícula de humo, resueltos al registrar.
pub static INCENSE: std::sync::OnceLock<(mod_api::BlockKey, mod_api::ParticleKey)> = std::sync::OnceLock::new();

/// Un hilo de humo violeta sobre el Incienso Onírico.
pub fn incense_smoke(host: &mut dyn ClientHost, event: &mut mod_api::BlockAnimateTickEvent<'_>) {
    use mod_api::RandomSource;
    let Some((block, smoke)) = INCENSE.get() else { return };
    if event.state.block() != *block {
        return;
    }
    let r = &mut *event.random;
    if r.next_float() < 0.6 {
        let [x, y, z] = event.pos.map(f64::from);
        let at = [x + 0.5 + (r.next_double() - 0.5) * 0.05, y + 0.8, z + 0.5 + (r.next_double() - 0.5) * 0.05];
        let _ = host.add_particle(&mod_api::ParticleOptions::simple(*smoke), at, [0.0, 0.02, 0.0]);
    }
}

// ───────────────────────────── niebla ─────────────────────────────

pub fn fog(host: &dyn ClientHost, fog_type: mod_api::client::fog::FogType, fog: &mut mod_api::client::fog::FogData) {
    if !matches!(fog_type, mod_api::client::fog::FogType::Atmospheric) {
        return;
    }
    if camera_in_dream(host) {
        // Los bordes del sueño se pierden en una bruma violeta.
        fog.environmental_start = fog.environmental_start.min(24.0);
        fog.environmental_end = fog.environmental_end.min(72.0);
        return;
    }
    if peso(host).fog() {
        fog.environmental_start = 0.0;
        fog.environmental_end = fog.environmental_end.min(18.0);
        fog.render_distance_start = 0.0;
        fog.render_distance_end = fog.render_distance_end.min(24.0);
        fog.sky_end = fog.sky_end.min(24.0);
        fog.cloud_end = fog.cloud_end.min(24.0);
    }
}

pub fn fog_color(host: &dyn ClientHost, fog_type: mod_api::client::fog::FogType, rgb: &mut [f32; 3]) {
    if !matches!(fog_type, mod_api::client::fog::FogType::Atmospheric) {
        return;
    }
    if camera_in_dream(host) {
        *rgb = [0.16, 0.10, 0.26];
    } else if peso(host).fog() {
        *rgb = [0.52, 0.52, 0.58];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_own_inventory_is_blocked() {
        assert!(blocked_screen("inventory", None));
        assert!(blocked_screen("creative", None));
        // Un cofre o la pantalla del propio mod no son el inventario del jugador.
        assert!(!blocked_screen("inventory", Some("minecraft:generic_9x3")));
        assert!(!blocked_screen("mod", None));
        assert!(!blocked_screen("paused", None));
    }

    #[test]
    fn the_sense_warms_up_as_you_get_closer() {
        assert_eq!(sense(-1), None);
        let bars: Vec<u32> = [0, 8, 15, 25, 60].iter().map(|d| sense(*d).unwrap().0).collect();
        assert_eq!(bars, vec![5, 4, 3, 2, 1]);
    }

    #[test]
    fn banners_fade_in_and_out() {
        assert_eq!(envelope(-1.0, 100.0, 10.0, 20.0), 0.0);
        assert_eq!(envelope(100.0, 100.0, 10.0, 20.0), 0.0);
        assert_eq!(envelope(50.0, 100.0, 10.0, 20.0), 1.0);
        assert!(envelope(5.0, 100.0, 10.0, 20.0) < 1.0);
        assert!(envelope(95.0, 100.0, 10.0, 20.0) < 1.0);
    }

    #[test]
    fn rarities_by_index() {
        assert_eq!(rarity_of(Rarity::Epic as i32), Rarity::Epic);
        assert_eq!(rarity_of(Rarity::Rare as i32), Rarity::Rare);
        assert_eq!(rarity_of(99), Rarity::Common);
    }
}
