//! Waypoints: el modelo, su archivo de texto, la búsqueda y la navegación (distancia y rumbo).
//! Puro: no llama al juego.

/// Iconos de waypoint (sprites en `assets/world_map_waypoints/textures/gui/sprites/icons/`). Su nombre
/// visible es la clave `world_map_waypoints.icon.<icono>`.
pub const ICONS: [&str; 16] = [
    "home",
    "mine",
    "village",
    "portal",
    "fortress",
    "farm",
    "death",
    "explore",
    "star",
    "chest",
    "tree",
    "mountain",
    "anchor",
    "danger",
    "heart",
    "flag",
];

pub const ICON_DEATH: u8 = 6;

/// Colores que se pueden elegir (ARGB).
pub const COLORS: [u32; 16] = [
    0xFF_E8_3B_3B, 0xFF_F0_8A_24, 0xFF_F5_D0_2E, 0xFF_8E_D8_3A, 0xFF_2E_B8_4E, 0xFF_2E_C8_C0, 0xFF_3A_9C_F0, 0xFF_3A_5C_E8,
    0xFF_8E_4C_E8, 0xFF_D8_4C_C8, 0xFF_F2_8C_B8, 0xFF_8A_5A_32, 0xFF_FF_FF_FF, 0xFF_A0_A0_A0, 0xFF_50_50_50, 0xFF_14_14_14,
];

pub fn icon_sprite(icon: u8) -> String {
    let name = ICONS.get(usize::from(icon)).map_or("flag", |i| *i);
    format!("world_map_waypoints:gui/sprites/icons/{name}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waypoint {
    pub id: u32,
    pub name: String,
    pub color: u32,
    pub icon: u8,
    pub pos: [i32; 3],
    pub dimension: String,
    pub description: String,
    /// Se dibuja en el mapa.
    pub visible: bool,
    /// Aparece en la brújula y en el mundo.
    pub hud: bool,
    /// Creado solo al morir.
    pub death: bool,
}

impl Waypoint {
    pub fn new(id: u32, name: &str, pos: [i32; 3], dimension: &str) -> Waypoint {
        Waypoint {
            id,
            name: name.to_owned(),
            color: COLORS[6],
            icon: 15,
            pos,
            dimension: dimension.to_owned(),
            description: String::new(),
            visible: true,
            hud: true,
            death: false,
        }
    }
}

/// Muertes automáticas que se conservan (las más antiguas se borran).
pub const MAX_DEATHS: usize = 5;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    pub list: Vec<Waypoint>,
    pub next_id: u32,
    /// Waypoint elegido como destino en el HUD.
    pub target: Option<u32>,
}

impl Book {
    pub fn get(&self, id: u32) -> Option<&Waypoint> {
        self.list.iter().find(|w| w.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Waypoint> {
        self.list.iter_mut().find(|w| w.id == id)
    }

    pub fn fresh_id(&mut self) -> u32 {
        self.next_id = self.next_id.max(self.list.iter().map(|w| w.id + 1).max().unwrap_or(1)).max(1);
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Añade o reemplaza (mismo id).
    pub fn upsert(&mut self, w: Waypoint) {
        match self.list.iter_mut().find(|o| o.id == w.id) {
            Some(o) => *o = w,
            None => self.list.push(w),
        }
    }

    /// Suma los marcadores de otro libro; si un id ya está cogido, el que llega toma uno nuevo.
    pub fn absorb(&mut self, other: Book) {
        for mut w in other.list {
            let old = w.id;
            if self.get(old).is_some() {
                w.id = self.fresh_id();
            }
            if other.target == Some(old) {
                self.target = Some(w.id);
            }
            self.list.push(w);
        }
    }

    pub fn remove(&mut self, id: u32) {
        self.list.retain(|w| w.id != id);
        if self.target == Some(id) {
            self.target = None;
        }
    }

    /// Un waypoint de muerte nuevo; quita los más viejos si hay demasiados, menos el que se esté siguiendo.
    pub fn add_death(&mut self, pos: [i32; 3], dimension: &str, label: &str) -> u32 {
        let id = self.fresh_id();
        let mut w = Waypoint::new(id, label, pos, dimension);
        w.icon = ICON_DEATH;
        w.color = COLORS[0];
        w.death = true;
        self.list.push(w);
        let deaths: Vec<u32> = self.list.iter().filter(|w| w.death && self.target != Some(w.id)).map(|w| w.id).collect();
        if deaths.len() > MAX_DEATHS {
            for old in &deaths[..deaths.len() - MAX_DEATHS] {
                self.remove(*old);
            }
        }
        id
    }

    /// El destino, solo si está en `dimension`: uno de otra dimensión no se navega.
    pub fn active_target(&self, dimension: &str) -> Option<&Waypoint> {
        self.target.and_then(|id| self.get(id)).filter(|w| w.dimension == dimension)
    }
}

/// Cuándo se ha llegado al destino: hay que haber estado lejos de él, para que elegir uno que está al lado
/// (o morirse) no cuente como llegar.
#[derive(Clone, Debug, Default)]
pub struct Arrival {
    following: Option<(u32, [i32; 3])>,
    away: bool,
}

impl Arrival {
    const AWAY: f64 = 16.0;
    const NEAR: f64 = 5.0;
    /// En altura, más margen: el marcador puede estar en el tejado o en la entrada.
    const NEAR_Y: f64 = 8.0;

    /// El destino al que se acaba de llegar.
    pub fn step(&mut self, book: &Book, dimension: &str, me: [f64; 3]) -> Option<u32> {
        let target = book.target.and_then(|id| book.get(id));
        let now = target.map(|w| (w.id, w.pos));
        if self.following != now {
            *self = Arrival { following: now, away: false };
        }
        let w = target?;
        if w.dimension != dimension || distance(me, w.pos) > Self::AWAY || (me[1] - f64::from(w.pos[1])).abs() > Self::AWAY {
            self.away = true;
            return None;
        }
        let here = distance(me, w.pos) <= Self::NEAR && (me[1] - f64::from(w.pos[1])).abs() <= Self::NEAR_Y;
        (self.away && here).then_some(w.id)
    }
}

// ---------------------------------------------------------------------------------------------
// Búsqueda.

fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            c => c,
        })
        .collect()
}

/// ¿Encaja el waypoint con la búsqueda? Cada palabra debe estar en el nombre, la descripción o los
/// nombres del icono y de la dimensión (`extra`).
pub fn matches(w: &Waypoint, query: &str, extra: &str) -> bool {
    let hay = fold(&format!("{} {} {extra}", w.name, w.description));
    fold(query).split_whitespace().all(|word| hay.contains(word))
}

/// Las filas del panel: sin búsqueda, los waypoints de la dimensión que se ve; con búsqueda, los de
/// todas (primero los de la dimensión que se ve). Dentro, por distancia a `from` si está en esa
/// dimensión, si no por nombre.
pub fn list_rows(
    book: &Book,
    query: &str,
    viewed: &str,
    from: Option<([f64; 3], &str)>,
    extra: impl Fn(&Waypoint) -> String,
) -> Vec<u32> {
    let q = query.trim();
    let mut rows: Vec<&Waypoint> = book
        .list
        .iter()
        .filter(|w| if q.is_empty() { w.dimension == viewed } else { matches(w, q, &extra(w)) })
        .collect();
    let dist = |w: &Waypoint| match from {
        Some((p, d)) if d == w.dimension => distance(p, w.pos),
        _ => f64::MAX,
    };
    rows.sort_by(|a, b| {
        (a.dimension != viewed)
            .cmp(&(b.dimension != viewed))
            .then(dist(a).total_cmp(&dist(b)))
            .then_with(|| fold(&a.name).cmp(&fold(&b.name)))
    });
    rows.into_iter().map(|w| w.id).collect()
}

// ---------------------------------------------------------------------------------------------
// Nombres de archivo.

pub fn sanitize(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '_' })
        .take(80)
        .collect();
    if out.is_empty() {
        out.push('_');
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Navegación.

/// Centro del bloque.
pub fn center(pos: [i32; 3]) -> [f64; 3] {
    [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5]
}

/// Distancia horizontal en bloques.
pub fn distance(from: [f64; 3], to: [i32; 3]) -> f64 {
    let c = center(to);
    ((c[0] - from[0]).powi(2) + (c[2] - from[2]).powi(2)).sqrt()
}

/// Rumbo al punto en grados con el convenio de Minecraft (0 = sur, 90 = oeste, 180 = norte, 270 = este).
pub fn bearing(from: [f64; 3], to: [i32; 3]) -> f32 {
    let c = center(to);
    let (dx, dz) = (c[0] - from[0], c[2] - from[2]);
    let deg = (-dx).atan2(dz).to_degrees() as f32;
    deg.rem_euclid(360.0)
}

/// Ángulo relativo a donde mira el jugador, en (-180, 180]: 0 es delante, positivo a la derecha.
pub fn relative_angle(yaw: f32, bearing: f32) -> f32 {
    let mut a = (bearing - yaw).rem_euclid(360.0);
    if a > 180.0 {
        a -= 360.0;
    }
    a
}

/// Punto cardinal de un rumbo de Minecraft: el final de su clave de texto (`world_map_waypoints.dir.ne`).
pub fn compass_point(bearing: f32) -> &'static str {
    const NAMES: [&str; 8] = ["s", "sw", "w", "nw", "n", "ne", "e", "se"];
    NAMES[(((bearing.rem_euclid(360.0) + 22.5) / 45.0) as usize) % 8]
}

pub fn format_distance(d: f64) -> String {
    if d >= 10_000.0 {
        format!("{:.1} km", d / 1000.0)
    } else {
        format!("{} m", d.round() as i64)
    }
}

// ---------------------------------------------------------------------------------------------
// Archivo: bloques `clave=valor` separados por líneas en blanco.

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn encode(book: &Book) -> String {
    let mut out = String::from("# World Map & Waypoints\n");
    out.push_str(&format!("next_id={}\n", book.next_id));
    if let Some(t) = book.target {
        out.push_str(&format!("target={t}\n"));
    }
    for w in &book.list {
        out.push('\n');
        out.push_str(&format!("id={}\n", w.id));
        out.push_str(&format!("name={}\n", escape(&w.name)));
        out.push_str(&format!("color={:08X}\n", w.color));
        out.push_str(&format!("icon={}\n", ICONS.get(usize::from(w.icon)).map_or("flag", |i| *i)));
        out.push_str(&format!("pos={} {} {}\n", w.pos[0], w.pos[1], w.pos[2]));
        out.push_str(&format!("dimension={}\n", escape(&w.dimension)));
        if !w.description.is_empty() {
            out.push_str(&format!("description={}\n", escape(&w.description)));
        }
        out.push_str(&format!("visible={}\nhud={}\n", w.visible, w.hud));
        if w.death {
            out.push_str("death=true\n");
        }
    }
    out
}

pub fn decode(text: &str) -> Book {
    decode_checked(text).0
}

/// Además dice si el archivo está entero: `false` si había marcadores que no se entienden o si no parece
/// un archivo de marcadores.
pub fn decode_checked(text: &str) -> (Book, bool) {
    let mut written = 0;
    let mut book = Book::default();
    let mut cur: Option<Waypoint> = None;
    let flush = |cur: &mut Option<Waypoint>, book: &mut Book| {
        if let Some(w) = cur.take()
            && !w.dimension.is_empty()
            && book.get(w.id).is_none()
        {
            book.list.push(w);
        }
    };
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with('#') {
            continue;
        }
        if line.trim().is_empty() {
            flush(&mut cur, &mut book);
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        if k == "id" {
            written += 1;
            flush(&mut cur, &mut book);
            if let Ok(id) = v.parse() {
                cur = Some(Waypoint::new(id, "", [0, 0, 0], ""));
            }
            continue;
        }
        let Some(w) = cur.as_mut() else {
            match k {
                "next_id" => book.next_id = v.parse().unwrap_or(0),
                "target" => book.target = v.parse().ok(),
                _ => {}
            }
            continue;
        };
        match k {
            "name" => w.name = unescape(v),
            "color" => w.color = u32::from_str_radix(v, 16).unwrap_or(COLORS[6]) | 0xFF00_0000,
            "icon" => w.icon = ICONS.iter().position(|i| *i == v).map_or(15, |p| p as u8),
            "pos" => {
                let n: Vec<i32> = v.split_whitespace().filter_map(|p| p.parse().ok()).collect();
                if let [x, y, z] = n[..] {
                    w.pos = [x, y, z];
                }
            }
            "dimension" => w.dimension = unescape(v),
            "description" => w.description = unescape(v),
            "visible" => w.visible = v == "true",
            "hud" => w.hud = v == "true",
            "death" => w.death = v == "true",
            _ => {}
        }
    }
    flush(&mut cur, &mut book);
    if book.target.is_some_and(|t| book.get(t).is_none()) {
        book.target = None;
    }
    let known = written > 0 || text.trim().is_empty() || text.contains("next_id=");
    let whole = known && written == book.list.len();
    (book, whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arriving_needs_a_journey() {
        let mut b = Book::default();
        b.upsert(Waypoint::new(1, "Casa", [0, 64, 0], "o"));
        b.upsert(Waypoint::new(2, "Mina", [100, 20, 0], "o"));
        let mut a = Arrival::default();
        assert_eq!(a.step(&b, "o", [0.0, 64.0, 0.0]), None);
        b.target = Some(1);
        // Elegido estando al lado: aún no se ha viajado.
        assert_eq!(a.step(&b, "o", [1.0, 64.0, 0.0]), None);
        assert_eq!(a.step(&b, "o", [40.0, 64.0, 0.0]), None);
        assert_eq!(a.step(&b, "o", [10.0, 64.0, 0.0]), None);
        assert_eq!(a.step(&b, "o", [2.0, 66.0, 1.0]), Some(1));
        // Pasar por encima de una mina no es llegar a ella.
        b.target = Some(2);
        assert_eq!(a.step(&b, "o", [100.0, 70.0, 0.0]), None);
        assert_eq!(a.step(&b, "o", [100.0, 21.0, 0.0]), Some(2));
        // Venir de otra dimensión también es viajar.
        b.target = Some(1);
        assert_eq!(a.step(&b, "n", [0.0, 64.0, 0.0]), None);
        assert_eq!(a.step(&b, "o", [0.0, 64.0, 0.0]), Some(1));
    }

    #[test]
    fn the_death_being_followed_is_not_dropped() {
        let mut b = Book::default();
        let first = b.add_death([0; 3], "o", "1");
        b.target = Some(first);
        for i in 0..8 {
            b.add_death([i; 3], "o", "x");
        }
        assert!(b.get(first).is_some());
        assert_eq!(b.target, Some(first));
        assert_eq!(b.list.len(), MAX_DEATHS + 1);
    }

    #[test]
    fn a_damaged_file_is_noticed() {
        let mut b = Book::default();
        b.add_death([0; 3], "o", "1");
        let text = encode(&b);
        assert!(decode_checked(&text).1);
        assert!(decode_checked(&encode(&Book::default())).1);
        assert!(!decode_checked(&format!("{text}\nid=9\nname=sin dimension\n")).1);
        assert!(!decode_checked("\0\0\0\0").1);
    }

    #[test]
    fn two_books_are_joined_without_clashes() {
        let mut a = Book::default();
        a.upsert(Waypoint::new(1, "a", [0; 3], "o"));
        let mut b = Book { target: Some(1), ..Book::default() };
        b.upsert(Waypoint::new(1, "b", [1; 3], "o"));
        a.absorb(b);
        assert_eq!(a.list.len(), 2);
        assert_eq!(a.get(a.target.unwrap()).unwrap().name, "b");
    }

    fn sample() -> Book {
        let mut b = Book::default();
        let id = b.fresh_id();
        let mut w = Waypoint::new(id, "Base principal", [10, 64, -20], "minecraft:overworld");
        w.icon = 0;
        w.description = "Casa con\nhuerto = sí \\ ok".into();
        b.upsert(w);
        let id2 = b.fresh_id();
        let mut n = Waypoint::new(id2, "Portal al Nether", [1, 70, 2], "minecraft:the_nether");
        n.icon = 3;
        n.hud = false;
        n.color = COLORS[9];
        b.upsert(n);
        b.target = Some(id);
        b
    }

    #[test]
    fn the_file_round_trips() {
        let b = sample();
        let text = encode(&b);
        assert_eq!(decode(&text), b);
    }

    #[test]
    fn bad_lines_are_ignored() {
        let b = decode("next_id=x\nbasura\n\nid=3\nname=A\npos=1 2\n\nid=4\nname=B\ndimension=minecraft:overworld\ntarget=9\n");
        assert_eq!(b.list.len(), 1, "sin dimensión no se carga");
        assert_eq!(b.list[0].name, "B");
        assert_eq!(b.target, None);
    }

    #[test]
    fn ids_are_fresh_after_loading() {
        let mut b = decode(&encode(&sample()));
        b.next_id = 0;
        let id = b.fresh_id();
        assert!(b.list.iter().all(|w| w.id != id));
    }

    #[test]
    fn only_the_last_deaths_are_kept() {
        let mut b = sample();
        for i in 0..7 {
            b.add_death([i, 64, 0], "minecraft:overworld", "Muerte");
        }
        let deaths: Vec<i32> = b.list.iter().filter(|w| w.death).map(|w| w.pos[0]).collect();
        assert_eq!(deaths, vec![2, 3, 4, 5, 6]);
        assert_eq!(b.list.iter().filter(|w| !w.death).count(), 2);
    }

    #[test]
    fn a_target_in_another_dimension_is_not_navigable() {
        let mut b = sample();
        assert!(b.active_target("minecraft:overworld").is_some());
        assert!(b.active_target("minecraft:the_nether").is_none());
        b.target = Some(2);
        assert!(b.active_target("minecraft:overworld").is_none());
        b.remove(2);
        assert_eq!(b.target, None);
    }

    #[test]
    fn search_and_rows() {
        let b = sample();
        assert!(matches(b.get(1).unwrap(), "base", ""));
        assert!(matches(b.get(2).unwrap(), "nether portal", ""));
        assert!(matches(b.get(1).unwrap(), "HUERTO", ""));
        assert!(!matches(b.get(1).unwrap(), "mina", ""));
        assert!(matches(b.get(1).unwrap(), "mina", "Mina"), "también por el nombre del icono");
        // Sin búsqueda: solo la dimensión que se ve.
        assert_eq!(list_rows(&b, "", "minecraft:overworld", None, |_| String::new()), vec![1]);
        // Con búsqueda: todas, primero la que se ve.
        assert_eq!(list_rows(&b, "o", "minecraft:the_nether", None, |_| String::new()), vec![2, 1]);
    }

    #[test]
    fn bearings_follow_minecraft_yaw() {
        let me = [0.5, 64.0, 0.5];
        assert_eq!(bearing(me, [0, 64, 10]).round(), 0.0, "sur");
        assert_eq!(bearing(me, [-10, 64, 0]).round(), 90.0, "oeste");
        assert_eq!(bearing(me, [0, 64, -10]).round(), 180.0, "norte");
        assert_eq!(bearing(me, [10, 64, 0]).round(), 270.0, "este");
        assert_eq!(relative_angle(0.0, 270.0), -90.0, "mirando al sur, el este queda a la izquierda");
        assert_eq!(relative_angle(350.0, 10.0), 20.0);
        assert_eq!(compass_point(180.0), "n");
        assert_eq!(compass_point(300.0), "se");
        assert_eq!(compass_point(275.0), "e");
        assert_eq!(distance(me, [3, 0, 4]).round(), 5.0);
        assert_eq!(format_distance(12_345.0), "12.3 km");
        assert_eq!(format_distance(42.4), "42 m");
    }

    #[test]
    fn folders_are_safe() {
        assert_eq!(sanitize("play.example.com:25565"), "play_example_com_25565");
        assert_eq!(sanitize(""), "_");
    }
}
