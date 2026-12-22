//! Datos de un ascensor y su formato de guardado (puro, sin API del juego).
//!
//! Se guardan como texto en la entidad de bloque del motor: una línea `clave=valor` por campo y
//! una línea `floor=...` por planta. Es simple, estable y comprobable con tests.

/// Plantas registradas como máximo en un ascensor.
pub const MAX_FLOORS: usize = 16;
/// Altura máxima de recorrido (bloques entre la planta más baja y la más alta).
pub const MAX_TRAVEL: i32 = 128;
/// Altura máxima de la cabina, plataforma incluida.
pub const MAX_CABIN_HEIGHT: i32 = 3;
/// Distancia horizontal máxima entre un panel y el hueco.
pub const MAX_PANEL_DISTANCE: i32 = 3;
/// Lado máximo de la plataforma.
pub const MAX_SIZE: u8 = 3;
/// Longitud máxima del nombre de un ascensor o de una planta.
pub const MAX_NAME: usize = 24;

/// Una planta: el nivel de la plataforma al parar y el panel de llamada que la sirve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Floor {
    pub name: String,
    /// Coordenada Y del bloque de plataforma cuando la cabina está en esta planta.
    pub y: i32,
    /// Posición del panel de llamada vinculado.
    pub panel: [i32; 3],
}

/// Estado de funcionamiento (lo ven los paneles y la interfaz).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Status {
    /// Detenido en una planta.
    #[default]
    Idle,
    Up,
    Down,
    /// Un obstáculo impide moverse.
    Blocked,
}

impl Status {
    pub fn code(self) -> &'static str {
        match self {
            Status::Idle => "idle",
            Status::Up => "up",
            Status::Down => "down",
            Status::Blocked => "blocked",
        }
    }

    pub fn from_code(code: &str) -> Status {
        match code {
            "up" => Status::Up,
            "down" => Status::Down,
            "blocked" => Status::Blocked,
            _ => Status::Idle,
        }
    }
}

/// Todo lo que se guarda de un ascensor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elevator {
    /// Identificador único (hexadecimal).
    pub id: String,
    pub name: String,
    pub dimension: String,
    /// Posición actual del motor (cambia al moverse la cabina).
    pub motor: [i32; 3],
    /// Lado de la plataforma, 1 a 3.
    pub size: u8,
    /// Esquina mínima (x, z) de la plataforma.
    pub min_xz: [i32; 2],
    /// Altura de la cabina (plataforma incluida), 1 a 3.
    pub height: u8,
    /// Eje de las guías: `x` si están al oeste y al este, `z` si al norte y al sur.
    pub rail_axis: char,
    pub floors: Vec<Floor>,
    pub status: Status,
}

#[derive(Debug, PartialEq, Eq)]
pub enum FloorError {
    TooMany,
    /// Ya hay una planta a esa altura.
    DuplicateLevel,
    /// El panel ya pertenece a este ascensor.
    DuplicatePanel,
    OutOfRange,
}

impl Elevator {
    pub fn new(id: String, dimension: String, motor: [i32; 3]) -> Self {
        Elevator {
            id,
            name: "Ascensor".to_owned(),
            dimension,
            motor,
            size: 1,
            min_xz: [motor[0], motor[2]],
            height: 1,
            rail_axis: 'x',
            floors: Vec::new(),
            status: Status::Idle,
        }
    }

    /// Y del bloque de plataforma ahora mismo.
    pub fn current_y(&self) -> i32 {
        self.motor[1]
    }

    /// Índice de la planta en la que está la cabina, si está exactamente en una.
    pub fn current_floor(&self) -> Option<usize> {
        self.floors.iter().position(|f| f.y == self.current_y())
    }

    pub fn floor_at(&self, y: i32) -> Option<usize> {
        self.floors.iter().position(|f| f.y == y)
    }

    pub fn floor_of_panel(&self, panel: [i32; 3]) -> Option<usize> {
        self.floors.iter().position(|f| f.panel == panel)
    }

    /// Cota inferior y superior del recorrido (nivel de plataforma).
    pub fn travel_range(&self) -> Option<(i32, i32)> {
        let lo = self.floors.iter().map(|f| f.y).min()?;
        let hi = self.floors.iter().map(|f| f.y).max()?;
        Some((lo, hi))
    }

    /// Registra una planta (o devuelve error). Las plantas se mantienen ordenadas de abajo a arriba.
    pub fn add_floor(&mut self, floor: Floor) -> Result<usize, FloorError> {
        if self.floors.len() >= MAX_FLOORS {
            return Err(FloorError::TooMany);
        }
        if self.floor_at(floor.y).is_some() {
            return Err(FloorError::DuplicateLevel);
        }
        if self.floor_of_panel(floor.panel).is_some() {
            return Err(FloorError::DuplicatePanel);
        }
        let lo = self.floors.iter().map(|f| f.y).chain([floor.y]).min().unwrap_or(floor.y);
        let hi = self.floors.iter().map(|f| f.y).chain([floor.y]).max().unwrap_or(floor.y);
        if hi - lo > MAX_TRAVEL {
            return Err(FloorError::OutOfRange);
        }
        let name = floor.name.clone();
        self.floors.push(floor);
        self.floors.sort_by_key(|f| f.y);
        Ok(self.floors.iter().position(|f| f.name == name).unwrap_or(0))
    }

    /// Quita la planta de un panel. Devuelve la planta quitada.
    pub fn remove_panel(&mut self, panel: [i32; 3]) -> Option<Floor> {
        let i = self.floor_of_panel(panel)?;
        Some(self.floors.remove(i))
    }

    pub fn rename_floor(&mut self, index: usize, name: &str) -> bool {
        match (self.floors.get_mut(index), clean_name(name)) {
            (Some(f), Some(n)) => {
                f.name = n;
                true
            }
            _ => false,
        }
    }

    /// Nombre por defecto de una planta según su posición relativa (la más baja es la 0).
    pub fn default_floor_name(&self, y: i32) -> String {
        let below = self.floors.iter().filter(|f| f.y < y).count();
        if below == 0 && self.floors.is_empty() {
            "Planta baja".to_owned()
        } else {
            format!("Planta {}", self.floors.len() + 1)
        }
    }

    /// Celdas (x, z) de la plataforma.
    pub fn footprint(&self) -> Vec<[i32; 2]> {
        let n = i32::from(self.size);
        let mut out = Vec::with_capacity((n * n) as usize);
        for dx in 0..n {
            for dz in 0..n {
                out.push([self.min_xz[0] + dx, self.min_xz[1] + dz]);
            }
        }
        out
    }

    // ----- Texto -----

    pub fn to_text(&self) -> String {
        let mut s = String::new();
        let mut line = |k: &str, v: String| {
            s.push_str(k);
            s.push('=');
            s.push_str(&v);
            s.push('\n');
        };
        line("id", self.id.clone());
        line("name", self.name.clone());
        line("dim", self.dimension.clone());
        line("motor", format!("{},{},{}", self.motor[0], self.motor[1], self.motor[2]));
        line("size", self.size.to_string());
        line("min", format!("{},{}", self.min_xz[0], self.min_xz[1]));
        line("height", self.height.to_string());
        line("rails", self.rail_axis.to_string());
        line("status", self.status.code().to_owned());
        for f in &self.floors {
            line("floor", format!("{}|{}|{},{},{}", f.y, f.name, f.panel[0], f.panel[1], f.panel[2]));
        }
        s
    }

    pub fn from_text(text: &str) -> Option<Elevator> {
        let mut e = Elevator::new(String::new(), String::new(), [0, 0, 0]);
        let mut have_id = false;
        for raw in text.lines() {
            let Some((k, v)) = raw.split_once('=') else { continue };
            match k {
                "id" => {
                    e.id = v.to_owned();
                    have_id = !v.is_empty();
                }
                "name" => e.name = clean_name(v).unwrap_or_else(|| "Ascensor".to_owned()),
                "dim" => e.dimension = v.to_owned(),
                "motor" => e.motor = parse3(v)?,
                "size" => e.size = v.parse::<u8>().ok()?.clamp(1, MAX_SIZE),
                "min" => {
                    let (a, b) = v.split_once(',')?;
                    e.min_xz = [a.parse().ok()?, b.parse().ok()?];
                }
                "height" => e.height = v.parse::<u8>().ok()?.clamp(1, MAX_CABIN_HEIGHT as u8),
                "rails" => e.rail_axis = if v == "z" { 'z' } else { 'x' },
                "status" => e.status = Status::from_code(v),
                "floor" => {
                    let mut parts = v.splitn(3, '|');
                    let y = parts.next()?.parse().ok()?;
                    let name = clean_name(parts.next()?)?;
                    let panel = parse3(parts.next()?)?;
                    if e.floors.len() < MAX_FLOORS {
                        e.floors.push(Floor { name, y, panel });
                    }
                }
                _ => {}
            }
        }
        if !have_id {
            return None;
        }
        e.floors.sort_by_key(|f| f.y);
        Some(e)
    }
}

/// Valor de la propiedad `status` de un panel de la planta `floor_y` según el estado del ascensor.
pub fn panel_status(status: Status, current_y: i32, floor_y: i32) -> &'static str {
    match status {
        Status::Up => "up",
        Status::Down => "down",
        Status::Blocked => "blocked",
        Status::Idle if current_y == floor_y => "here",
        Status::Idle => "away",
    }
}

fn parse3(v: &str) -> Option<[i32; 3]> {
    let mut it = v.split(',');
    let a = it.next()?.trim().parse().ok()?;
    let b = it.next()?.trim().parse().ok()?;
    let c = it.next()?.trim().parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some([a, b, c])
}

/// Limpia un nombre: sin saltos de línea ni `|` ni `=`, recortado y no vacío.
pub fn clean_name(name: &str) -> Option<String> {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && *c != '|' && *c != '=')
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_NAME)
        .collect();
    let cleaned = cleaned.trim().to_owned();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Identificador nuevo a partir de una semilla (hora, posición...). Hexadecimal de 16 cifras.
pub fn new_id(seed: u64, motor: [i32; 3]) -> String {
    let mut h = seed ^ 0x9E37_79B9_7F4A_7C15;
    for v in motor {
        h = (h ^ (v as i64 as u64)).wrapping_mul(0x0100_0000_01B3);
        h ^= h >> 29;
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Elevator {
        let mut e = Elevator::new("abc".into(), "minecraft:overworld".into(), [10, 64, -3]);
        e.size = 2;
        e.height = 3;
        e.rail_axis = 'z';
        e.add_floor(Floor { name: "Sótano".into(), y: 64, panel: [8, 65, -3] }).unwrap();
        e.add_floor(Floor { name: "Terraza".into(), y: 80, panel: [8, 81, -3] }).unwrap();
        e
    }

    #[test]
    fn text_roundtrip() {
        let mut e = sample();
        e.status = Status::Up;
        let back = Elevator::from_text(&e.to_text()).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn missing_id_is_refused() {
        assert!(Elevator::from_text("name=x\nmotor=1,2,3\n").is_none());
        assert!(Elevator::from_text("").is_none());
    }

    #[test]
    fn corrupt_motor_is_refused() {
        assert!(Elevator::from_text("id=a\nmotor=1,2\n").is_none());
        assert!(Elevator::from_text("id=a\nmotor=1,2,3,4\n").is_none());
    }

    #[test]
    fn floors_stay_sorted_and_unique() {
        let mut e = sample();
        e.add_floor(Floor { name: "Medio".into(), y: 72, panel: [8, 73, -3] }).unwrap();
        let ys: Vec<i32> = e.floors.iter().map(|f| f.y).collect();
        assert_eq!(ys, vec![64, 72, 80]);
        assert_eq!(
            e.add_floor(Floor { name: "Otra".into(), y: 72, panel: [1, 1, 1] }),
            Err(FloorError::DuplicateLevel)
        );
        assert_eq!(
            e.add_floor(Floor { name: "Otra".into(), y: 73, panel: [8, 73, -3] }),
            Err(FloorError::DuplicatePanel)
        );
    }

    #[test]
    fn floor_limit_and_travel_limit() {
        let mut e = Elevator::new("a".into(), "d".into(), [0, 0, 0]);
        for i in 0..MAX_FLOORS as i32 {
            e.add_floor(Floor { name: format!("P{i}"), y: i * 2, panel: [i, 0, 0] }).unwrap();
        }
        assert_eq!(e.add_floor(Floor { name: "X".into(), y: 100, panel: [99, 0, 0] }), Err(FloorError::TooMany));
        let mut e = Elevator::new("a".into(), "d".into(), [0, 0, 0]);
        e.add_floor(Floor { name: "A".into(), y: 0, panel: [0, 0, 0] }).unwrap();
        assert_eq!(
            e.add_floor(Floor { name: "B".into(), y: MAX_TRAVEL + 1, panel: [1, 0, 0] }),
            Err(FloorError::OutOfRange)
        );
        assert!(e.add_floor(Floor { name: "B".into(), y: MAX_TRAVEL, panel: [1, 0, 0] }).is_ok());
    }

    #[test]
    fn remove_panel_unlinks_floor() {
        let mut e = sample();
        assert_eq!(e.remove_panel([8, 65, -3]).unwrap().name, "Sótano");
        assert_eq!(e.floors.len(), 1);
        assert!(e.remove_panel([8, 65, -3]).is_none());
    }

    #[test]
    fn names_are_sanitised() {
        assert_eq!(clean_name("  Planta | 1=x\n ").as_deref(), Some("Planta  1x"));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"a".repeat(100)).unwrap().chars().count(), MAX_NAME);
        let mut e = sample();
        assert!(!e.rename_floor(0, "|||"));
        assert!(e.rename_floor(0, "Garaje"));
        assert_eq!(e.floors[0].name, "Garaje");
        assert!(!e.rename_floor(9, "X"));
    }

    #[test]
    fn footprint_and_current_floor() {
        let mut e = sample();
        e.min_xz = [10, -3];
        assert_eq!(e.footprint(), vec![[10, -3], [10, -2], [11, -3], [11, -2]]);
        assert_eq!(e.current_floor(), Some(0));
        e.motor[1] = 70;
        assert_eq!(e.current_floor(), None);
        assert_eq!(e.travel_range(), Some((64, 80)));
    }

    #[test]
    fn ids_differ_by_seed_and_position() {
        assert_ne!(new_id(1, [0, 0, 0]), new_id(2, [0, 0, 0]));
        assert_ne!(new_id(1, [0, 0, 0]), new_id(1, [0, 1, 0]));
        assert_eq!(new_id(7, [1, 2, 3]).len(), 16);
    }

    #[test]
    fn panel_indicator_follows_the_elevator() {
        assert_eq!(panel_status(Status::Idle, 64, 64), "here");
        assert_eq!(panel_status(Status::Idle, 64, 70), "away");
        assert_eq!(panel_status(Status::Up, 64, 64), "up");
        assert_eq!(panel_status(Status::Down, 70, 64), "down");
        assert_eq!(panel_status(Status::Blocked, 70, 70), "blocked");
    }

    #[test]
    fn status_codes_roundtrip() {
        for s in [Status::Idle, Status::Up, Status::Down, Status::Blocked] {
            assert_eq!(Status::from_code(s.code()), s);
        }
        assert_eq!(Status::from_code("???"), Status::Idle);
    }
}
