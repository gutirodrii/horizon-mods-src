//! Máquina de estados de un ascensor: atiende una solicitud a la vez y guarda el resto en cola.
//! Pura: no toca el mundo; devuelve eventos que el servidor ejecuta y confirma.
use crate::motion;
use crate::queue::{Push, Queue};

/// Ticks que tardan las puertas en cerrarse antes de moverse.
pub const CLOSE_TICKS: u32 = 12;
/// Ticks que la cabina espera con las puertas abiertas antes de atender la siguiente solicitud.
pub const DWELL_TICKS: u32 = 60;
/// Ticks que se queda marcado el estado de bloqueo antes de volver a estar disponible.
pub const BLOCKED_TICKS: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// Las puertas se cierran antes de partir.
    Closing { left: u32, target: i32 },
    Moving { dir: i32, target: i32, index: i32, total: i32, wait: u32 },
    /// Parada con las puertas abiertas.
    Dwell { left: u32 },
    Blocked { left: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Empiezan a cerrarse las puertas.
    Close,
    /// Hay que desplazar la cabina un bloque (`+1` sube, `-1` baja); confirmar con `step_result`.
    Step(i32),
    /// La cabina ha llegado a ese nivel: sonido de llegada y puertas abiertas.
    Arrive(i32),
    /// Se reabren las puertas en la planta actual.
    Reopen,
    /// El viaje se cancela por un obstáculo.
    Blocked,
    /// Las puertas se abren tras un bloqueo, ya en reposo.
    Recovered,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// Se atiende ya (cabina parada en esa planta: reabre puertas).
    Here,
    Queued,
    Duplicate,
    Full,
    /// El ascensor está bloqueado y no acepta peticiones.
    Refused,
}

#[derive(Clone, Debug)]
pub struct Machine {
    pub queue: Queue,
    pub phase: Phase,
    pub speed: f64,
}

impl Default for Machine {
    fn default() -> Self {
        Machine { queue: Queue::new(), phase: Phase::Idle, speed: motion::DEFAULT_SPEED }
    }
}

impl Machine {
    pub fn new(speed: f64) -> Self {
        Machine { queue: Queue::new(), phase: Phase::Idle, speed: motion::clamp_speed(speed) }
    }

    pub fn is_moving(&self) -> bool {
        matches!(self.phase, Phase::Closing { .. } | Phase::Moving { .. })
    }

    pub fn is_blocked(&self) -> bool {
        matches!(self.phase, Phase::Blocked { .. })
    }

    /// Las puertas pueden estar abiertas: nunca mientras se cierran o se mueve.
    pub fn doors_may_be_open(&self) -> bool {
        matches!(self.phase, Phase::Idle | Phase::Dwell { .. })
    }

    /// Nivel hacia el que va la cabina, si va hacia alguno.
    pub fn target(&self) -> Option<i32> {
        match self.phase {
            Phase::Closing { target, .. } | Phase::Moving { target, .. } => Some(target),
            _ => None,
        }
    }

    /// Una planta pide el ascensor.
    pub fn request(&mut self, y: i32, current_y: i32) -> Request {
        if self.is_blocked() {
            return Request::Refused;
        }
        if y == current_y && !self.is_moving() {
            // Ya está aquí: se reabren o se mantienen las puertas.
            self.phase = Phase::Dwell { left: DWELL_TICKS };
            return Request::Here;
        }
        if self.target() == Some(y) {
            return Request::Duplicate;
        }
        match self.queue.push(y) {
            Push::Added => Request::Queued,
            Push::Duplicate => Request::Duplicate,
            Push::Full => Request::Full,
        }
    }

    /// Un tick del servidor. `current_y` es el nivel actual de la cabina.
    pub fn tick(&mut self, current_y: i32) -> Option<Event> {
        match self.phase {
            Phase::Idle => self.start_next(current_y),
            Phase::Dwell { left } => {
                if left > 1 {
                    self.phase = Phase::Dwell { left: left - 1 };
                    None
                } else {
                    self.phase = Phase::Idle;
                    self.start_next(current_y)
                }
            }
            Phase::Closing { left, target } => {
                if left > 1 {
                    self.phase = Phase::Closing { left: left - 1, target };
                    return None;
                }
                let total = (target - current_y).abs();
                if total == 0 {
                    self.phase = Phase::Dwell { left: DWELL_TICKS };
                    return Some(Event::Arrive(current_y));
                }
                let dir = (target - current_y).signum();
                self.phase = Phase::Moving {
                    dir,
                    target,
                    index: 0,
                    total,
                    wait: motion::step_ticks(self.speed, 0, total),
                };
                None
            }
            Phase::Moving { dir, target, index, total, wait } => {
                if wait > 1 {
                    self.phase = Phase::Moving { dir, target, index, total, wait: wait - 1 };
                    None
                } else {
                    // Se queda esperando la confirmación: el servidor llama a `step_result`.
                    self.phase = Phase::Moving { dir, target, index, total, wait: 0 };
                    Some(Event::Step(dir))
                }
            }
            Phase::Blocked { left } => {
                if left > 1 {
                    self.phase = Phase::Blocked { left: left - 1 };
                    None
                } else {
                    self.phase = Phase::Idle;
                    Some(Event::Recovered)
                }
            }
        }
    }

    fn start_next(&mut self, current_y: i32) -> Option<Event> {
        let target = self.queue.pop()?;
        if target == current_y {
            self.phase = Phase::Dwell { left: DWELL_TICKS };
            return Some(Event::Arrive(current_y));
        }
        self.phase = Phase::Closing { left: CLOSE_TICKS, target };
        Some(Event::Close)
    }

    /// Resultado del `Event::Step` anterior. `new_y` es el nivel tras el paso.
    pub fn step_result(&mut self, ok: bool, new_y: i32) -> Option<Event> {
        let Phase::Moving { dir, target, index, total, .. } = self.phase else { return None };
        if !ok {
            self.queue.clear();
            self.phase = Phase::Blocked { left: BLOCKED_TICKS };
            return Some(Event::Blocked);
        }
        if new_y == target {
            self.phase = Phase::Dwell { left: DWELL_TICKS };
            return Some(Event::Arrive(new_y));
        }
        let index = index + 1;
        self.phase = Phase::Moving {
            dir,
            target,
            index,
            total,
            wait: motion::step_ticks(self.speed, index, total),
        };
        None
    }

    /// El viaje no puede empezar o seguir (obstáculo, guías rotas...): se cancela y se bloquea un rato.
    pub fn fail(&mut self) -> Event {
        self.queue.clear();
        self.phase = Phase::Blocked { left: BLOCKED_TICKS };
        Event::Blocked
    }

    /// Cancela todo (el ascensor deja de existir, se descarga el chunk...).
    pub fn reset(&mut self) {
        self.queue.clear();
        self.phase = Phase::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simula el servidor: ejecuta los pasos y devuelve los eventos y la Y final.
    fn run(m: &mut Machine, mut y: i32, max_ticks: u32) -> (Vec<Event>, i32) {
        let mut events = Vec::new();
        for _ in 0..max_ticks {
            if let Some(e) = m.tick(y) {
                events.push(e);
                if let Event::Step(d) = e {
                    y += d;
                    if let Some(after) = m.step_result(true, y) {
                        events.push(after);
                    }
                }
            }
        }
        (events, y)
    }

    #[test]
    fn call_moves_to_floor_and_opens() {
        let mut m = Machine::default();
        assert_eq!(m.request(70, 64), Request::Queued);
        let (events, y) = run(&mut m, 64, 600);
        assert_eq!(y, 70);
        assert_eq!(events.first(), Some(&Event::Close));
        assert_eq!(events.iter().filter(|e| matches!(e, Event::Step(1))).count(), 6);
        assert!(events.contains(&Event::Arrive(70)));
        assert!(m.queue.is_empty());
    }

    #[test]
    fn doors_never_open_while_moving() {
        let mut m = Machine::default();
        m.request(80, 64);
        let mut y = 64;
        for _ in 0..800 {
            if let Some(Event::Step(d)) = m.tick(y) {
                assert!(!m.doors_may_be_open());
                y += d;
                m.step_result(true, y);
            }
            if m.is_moving() {
                assert!(!m.doors_may_be_open());
            }
        }
        assert_eq!(y, 80);
    }

    #[test]
    fn requests_are_served_in_order_without_duplicates() {
        let mut m = Machine::default();
        assert_eq!(m.request(70, 64), Request::Queued);
        assert_eq!(m.request(60, 64), Request::Queued);
        assert_eq!(m.request(70, 64), Request::Duplicate);
        let (events, y) = run(&mut m, 64, 2000);
        let arrivals: Vec<i32> = events.iter().filter_map(|e| if let Event::Arrive(a) = e { Some(*a) } else { None }).collect();
        assert_eq!(arrivals, vec![70, 60]);
        assert_eq!(y, 60);
    }

    #[test]
    fn request_for_current_floor_reopens_doors() {
        let mut m = Machine::default();
        assert_eq!(m.request(64, 64), Request::Here);
        assert!(m.doors_may_be_open());
        assert!(m.queue.is_empty());
    }

    #[test]
    fn request_for_target_while_moving_is_duplicate() {
        let mut m = Machine::default();
        m.request(70, 64);
        m.tick(64);
        assert!(m.is_moving());
        assert_eq!(m.request(70, 64), Request::Duplicate);
        assert_eq!(m.request(64, 64), Request::Queued, "no abre puertas en marcha");
    }

    #[test]
    fn obstacle_cancels_trip_and_blocks() {
        let mut m = Machine::default();
        m.request(80, 64);
        m.request(70, 64);
        let mut y = 64;
        let mut ev = None;
        for _ in 0..200 {
            if let Some(Event::Step(d)) = m.tick(y) {
                if y + d == 67 {
                    ev = m.step_result(false, y);
                    break;
                }
                y += d;
                m.step_result(true, y);
            }
        }
        assert_eq!(ev, Some(Event::Blocked));
        assert!(m.queue.is_empty(), "la cola se vacía");
        assert!(m.is_blocked());
        assert_eq!(m.request(64, y), Request::Refused);
        // Pasado el tiempo vuelve a estar disponible.
        let mut recovered = false;
        for _ in 0..BLOCKED_TICKS + 2 {
            if m.tick(y) == Some(Event::Recovered) {
                recovered = true;
            }
        }
        assert!(recovered);
        assert_eq!(m.request(64, y), Request::Queued);
    }

    #[test]
    fn goes_down_too() {
        let mut m = Machine::default();
        m.request(60, 64);
        let (_, y) = run(&mut m, 64, 600);
        assert_eq!(y, 60);
    }

    #[test]
    fn dwell_delays_next_request() {
        let mut m = Machine::default();
        m.request(66, 64);
        let mut y = 64;
        // Hasta justo la llegada.
        loop {
            if let Some(Event::Step(d)) = m.tick(y) {
                y += d;
                if let Some(Event::Arrive(_)) = m.step_result(true, y) {
                    break;
                }
            }
        }
        assert_eq!(y, 66);
        // Llega y espera con puertas abiertas antes de atender otra.
        m.request(64, y);
        for _ in 0..DWELL_TICKS - 2 {
            assert!(m.tick(y).is_none(), "sigue con las puertas abiertas");
            assert!(m.doors_may_be_open());
        }
        let (events, y2) = run(&mut m, y, 600);
        assert!(events.contains(&Event::Arrive(64)));
        assert_eq!(y2, 64);
    }

    #[test]
    fn step_result_outside_movement_is_ignored() {
        let mut m = Machine::default();
        assert_eq!(m.step_result(true, 3), None);
        assert_eq!(m.phase, Phase::Idle);
    }

    #[test]
    fn full_queue_reports_full() {
        let mut m = Machine::default();
        m.request(1000, 0);
        m.tick(0);
        for i in 0..crate::queue::QUEUE_LIMIT as i32 {
            assert_eq!(m.request(100 + i, 0), Request::Queued);
        }
        assert_eq!(m.request(500, 0), Request::Full);
    }

    #[test]
    fn fail_blocks_and_clears_the_queue() {
        let mut m = Machine::default();
        m.request(70, 64);
        m.request(80, 64);
        assert_eq!(m.fail(), Event::Blocked);
        assert!(m.queue.is_empty() && m.is_blocked());
        assert_eq!(m.request(64, 70), Request::Refused);
    }

    #[test]
    fn reset_clears_everything() {
        let mut m = Machine::default();
        m.request(70, 64);
        m.tick(64);
        m.reset();
        assert_eq!(m.phase, Phase::Idle);
        assert!(m.queue.is_empty());
    }
}
