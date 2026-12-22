//! La cola de notificaciones en pantalla: cuáles se ven, cuánto llevan y con qué opacidad.
//! Es lógica pura (el tiempo lo da quien llama), así se prueba sin el juego.

use std::collections::VecDeque;

use crate::logic::Level;

/// A lo sumo estas notificaciones a la vez; el resto espera su turno.
pub const MAX_VISIBLE: usize = 4;
/// A lo sumo estas esperando: más allá, se descarta la más antigua.
pub const MAX_WAITING: usize = 12;
/// Segundos que tarda en aparecer y en desaparecer.
pub const FADE_IN: f64 = 0.25;
pub const FADE_OUT: f64 = 0.45;

/// Una notificación ya redactada.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice<S> {
    /// Lo que se dibuja como icono (la pila, con su barra de durabilidad).
    pub stack: S,
    pub level: Level,
    /// Tipo de alerta («Alerta preventiva»).
    pub title: String,
    /// «¡Pico de diamante al 5% de durabilidad!».
    pub headline: String,
    /// «78 / 1561 de durabilidad».
    pub detail: String,
}

/// Una notificación en pantalla.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown<S> {
    pub notice: Notice<S>,
    /// Instante (segundos del reloj de quien llama) en que apareció.
    pub since: f64,
}

/// Las notificaciones visibles y las que esperan.
#[derive(Clone, Debug)]
pub struct Queue<S> {
    shown: Vec<Shown<S>>,
    waiting: VecDeque<Notice<S>>,
}

impl<S> Default for Queue<S> {
    fn default() -> Self {
        Self { shown: Vec::new(), waiting: VecDeque::new() }
    }
}

impl<S: Clone> Queue<S> {
    pub fn push(&mut self, notice: Notice<S>) {
        if self.waiting.len() >= MAX_WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back(notice);
    }

    pub fn clear(&mut self) {
        self.shown.clear();
        self.waiting.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty() && self.waiting.is_empty()
    }

    /// Retira las que han cumplido su tiempo, sube las que esperan y devuelve las visibles, de
    /// la más antigua a la más nueva. `now` y `duration` están en segundos.
    pub fn advance(&mut self, now: f64, duration: f64) -> &[Shown<S>] {
        self.shown.retain(|s| now - s.since < duration);
        while self.shown.len() < MAX_VISIBLE {
            let Some(notice) = self.waiting.pop_front() else { break };
            self.shown.push(Shown { notice, since: now });
        }
        &self.shown
    }
}

/// Opacidad de una notificación de edad `age` segundos con `duration` de vida: sube, se
/// mantiene y baja. Siempre entre 0 y 1.
pub fn fade(age: f64, duration: f64) -> f32 {
    if age < 0.0 || age >= duration {
        return 0.0;
    }
    let fade_out = FADE_OUT.min(duration / 2.0);
    let fade_in = FADE_IN.min(duration / 2.0);
    let a = if age < fade_in {
        age / fade_in
    } else if age > duration - fade_out {
        (duration - age) / fade_out
    } else {
        1.0
    };
    a.clamp(0.0, 1.0) as f32
}

/// Latido del borde de una alerta crítica: entre 0.55 y 1 de opacidad, unas 1.5 veces por segundo.
pub fn pulse(age: f64) -> f32 {
    (0.775 + 0.225 * (age * std::f64::consts::TAU * 1.5).sin()) as f32
}

/// `argb` con su opacidad multiplicada por `factor` (0 a 1).
pub fn with_alpha(argb: u32, factor: f32) -> u32 {
    let alpha = ((argb >> 24) as f32 * factor.clamp(0.0, 1.0)).round() as u32;
    (alpha << 24) | (argb & 0x00FF_FFFF)
}

/// Cómo se ve cada tipo de alerta: la crítica es más grande, roja, con borde grueso y latido.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub background: u32,
    pub accent: u32,
    pub title_color: u32,
    pub border: f32,
    pub padding: f32,
    pub icon: f32,
    pub pulses: bool,
}

pub fn style(level: Level) -> Style {
    match level {
        Level::Preventive => Style {
            background: 0xB021_1A08,
            accent: 0xFFFF_B000,
            title_color: 0xFFFF_C640,
            border: 1.0,
            padding: 4.0,
            icon: 16.0,
            pulses: false,
        },
        Level::Critical => Style {
            background: 0xD03A_0A0A,
            accent: 0xFFFF_2B2B,
            title_color: 0xFFFF_6060,
            border: 2.0,
            padding: 5.0,
            icon: 20.0,
            pulses: true,
        },
    }
}

/// Tamaño de la caja para tres líneas de texto de anchos `widths`: `[ancho, alto]`.
pub fn box_size(style: &Style, widths: [f32; 3], line_height: f32) -> [f32; 2] {
    let text_w = widths.into_iter().fold(0.0_f32, f32::max);
    let text_h = line_height * 3.0 + 2.0;
    let inner_h = text_h.max(style.icon);
    [
        style.border * 2.0 + style.padding * 3.0 + style.icon + text_w,
        style.border * 2.0 + style.padding * 2.0 + inner_h,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(tag: &str) -> Notice<String> {
        Notice {
            stack: tag.to_owned(),
            level: Level::Preventive,
            title: String::new(),
            headline: tag.to_owned(),
            detail: String::new(),
        }
    }

    fn tags(shown: &[Shown<String>]) -> Vec<&str> {
        shown.iter().map(|s| s.notice.stack.as_str()).collect()
    }

    #[test]
    fn notices_live_for_their_duration_and_the_next_one_takes_the_place() {
        let mut q = Queue::default();
        for tag in ["a", "b", "c", "d", "e"] {
            q.push(notice(tag));
        }
        assert_eq!(tags(q.advance(0.0, 5.0)), ["a", "b", "c", "d"]);
        // A mitad de vida no cambia nada.
        assert_eq!(tags(q.advance(4.9, 5.0)), ["a", "b", "c", "d"]);
        // Al cumplirse el tiempo salen, y entra la que esperaba con su propia cuenta.
        let shown = q.advance(5.0, 5.0);
        assert_eq!(tags(shown), ["e"]);
        assert_eq!(shown[0].since, 5.0);
        assert!(q.advance(10.0, 5.0).is_empty());
        assert!(q.is_empty());
    }

    #[test]
    fn the_waiting_line_is_capped_dropping_the_oldest() {
        let mut q = Queue::default();
        for i in 0..(MAX_WAITING + 3) {
            q.push(notice(&i.to_string()));
        }
        let first = tags(q.advance(0.0, 5.0)).first().map(|s| s.to_string());
        assert_eq!(first.as_deref(), Some("3"));
    }

    #[test]
    fn a_new_notice_joins_while_others_are_still_showing() {
        let mut q = Queue::default();
        q.push(notice("a"));
        assert_eq!(tags(q.advance(0.0, 5.0)), ["a"]);
        q.push(notice("b"));
        let shown = q.advance(2.0, 5.0);
        assert_eq!(tags(shown), ["a", "b"]);
        assert_eq!(shown[1].since, 2.0);
        assert_eq!(tags(q.advance(5.5, 5.0)), ["b"]);
    }

    #[test]
    fn clear_drops_shown_and_waiting() {
        let mut q = Queue::default();
        for tag in ["a", "b", "c", "d", "e"] {
            q.push(notice(tag));
        }
        q.advance(0.0, 5.0);
        q.clear();
        assert!(q.is_empty());
    }

    #[test]
    fn fade_rises_holds_and_falls() {
        let d = 5.0;
        assert_eq!(fade(0.0, d), 0.0);
        assert!((fade(FADE_IN / 2.0, d) - 0.5).abs() < 1e-6);
        assert_eq!(fade(1.0, d), 1.0);
        assert_eq!(fade(d - FADE_OUT, d), 1.0);
        assert!((fade(d - FADE_OUT / 2.0, d) - 0.5).abs() < 1e-6);
        assert_eq!(fade(d, d), 0.0);
        assert_eq!(fade(-1.0, d), 0.0);
        // Una vida muy corta no se sale de 0 a 1.
        for i in 0..=20 {
            let a = fade(f64::from(i) * 0.05, 1.0);
            assert!((0.0..=1.0).contains(&a));
        }
    }

    #[test]
    fn pulse_stays_inside_its_range() {
        for i in 0..200 {
            let p = pulse(f64::from(i) * 0.013);
            assert!((0.55..=1.0).contains(&p), "{p}");
        }
    }

    #[test]
    fn alpha_is_scaled_without_touching_the_colour() {
        assert_eq!(with_alpha(0xFF12_3456, 1.0), 0xFF12_3456);
        assert_eq!(with_alpha(0xFF12_3456, 0.0), 0x0012_3456);
        assert_eq!(with_alpha(0x8000_00FF, 0.5), 0x4000_00FF);
        assert_eq!(with_alpha(0xFF12_3456, 7.0), 0xFF12_3456);
    }

    #[test]
    fn critical_is_visibly_stronger_than_preventive() {
        let (p, c) = (style(Level::Preventive), style(Level::Critical));
        assert!(c.border > p.border);
        assert!(c.icon > p.icon);
        assert!(c.pulses && !p.pulses);
        assert_ne!(c.accent, p.accent);
        let widths = [80.0, 120.0, 60.0];
        let (sp, sc) = (box_size(&p, widths, 9.0), box_size(&c, widths, 9.0));
        assert!(sc[0] > sp[0] && sc[1] > sp[1]);
    }
}
