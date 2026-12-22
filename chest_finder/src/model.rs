//! Datos compartidos entre servidor y cliente: tipos de contenedor, la instantánea de lo que hay
//! en ellos y su forma en la red. Sin llamadas al juego: todo es puro y se prueba aquí.
use mod_api::VarInt;

/// Radio de búsqueda: límites y valor predeterminado, en bloques.
pub const RADIUS_MIN: i32 = 8;
pub const RADIUS_MAX: i32 = 64;
pub const RADIUS_DEFAULT: i32 = 32;
/// Contenedores como máximo en una respuesta (los más cercanos); el resto se marca como recortado.
pub const MAX_CONTAINERS: usize = 400;
/// Tipos de objeto distintos como máximo por contenedor (un cofre doble tiene 54 huecos).
pub const MAX_LINES: usize = 64;

pub fn clamp_radius(r: i32) -> i32 {
    r.clamp(RADIUS_MIN, RADIUS_MAX)
}

/// Tipos de contenedor compatibles. Los dobles son un único contenedor de dos mitades.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ContainerKind {
    Chest,
    TrappedChest,
    DoubleChest,
    DoubleTrappedChest,
    Barrel,
    ShulkerBox,
}

impl ContainerKind {
    pub fn code(self) -> i32 {
        match self {
            Self::Chest => 0,
            Self::TrappedChest => 1,
            Self::DoubleChest => 2,
            Self::DoubleTrappedChest => 3,
            Self::Barrel => 4,
            Self::ShulkerBox => 5,
        }
    }

    pub fn from_code(code: i32) -> Option<Self> {
        Some(match code {
            0 => Self::Chest,
            1 => Self::TrappedChest,
            2 => Self::DoubleChest,
            3 => Self::DoubleTrappedChest,
            4 => Self::Barrel,
            5 => Self::ShulkerBox,
            _ => return None,
        })
    }

    pub fn is_double(self) -> bool {
        matches!(self, Self::DoubleChest | Self::DoubleTrappedChest)
    }

    /// Nombre corto para la interfaz.
    pub fn label(self) -> &'static str {
        match self {
            Self::Chest => "Cofre",
            Self::TrappedChest => "Cofre trampa",
            Self::DoubleChest => "Cofre doble",
            Self::DoubleTrappedChest => "Cofre trampa doble",
            Self::Barrel => "Barril",
            Self::ShulkerBox => "Shulker Box",
        }
    }

    /// Objeto cuyo icono representa al contenedor.
    pub fn icon_id(self) -> &'static str {
        match self {
            Self::Chest | Self::DoubleChest => "minecraft:chest",
            Self::TrappedChest | Self::DoubleTrappedChest => "minecraft:trapped_chest",
            Self::Barrel => "minecraft:barrel",
            Self::ShulkerBox => "minecraft:shulker_box",
        }
    }

    /// El contenedor sencillo que corresponde a un tipo de entidad de bloque; `None` si no se busca en él.
    /// Las shulker de cualquier color comparten `minecraft:shulker_box`.
    pub fn from_block_entity(id: &str) -> Option<Self> {
        Some(match id {
            "minecraft:chest" => Self::Chest,
            "minecraft:trapped_chest" => Self::TrappedChest,
            "minecraft:barrel" => Self::Barrel,
            "minecraft:shulker_box" => Self::ShulkerBox,
            _ => return None,
        })
    }

    /// La versión doble de un cofre (los demás no tienen).
    pub fn doubled(self) -> Self {
        match self {
            Self::Chest => Self::DoubleChest,
            Self::TrappedChest => Self::DoubleTrappedChest,
            other => other,
        }
    }
}

/// Un tipo de objeto dentro de un contenedor: cuántos hay sueltos y cuántos dentro de shulkers guardadas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// Índice en `Snapshot::items`.
    pub item: u32,
    pub direct: u32,
    pub nested: u32,
}

impl Line {
    pub fn total(&self) -> u64 {
        u64::from(self.direct) + u64::from(self.nested)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    pub kind: ContainerKind,
    /// Posición del bloque (la mitad izquierda en un cofre doble).
    pub pos: [i32; 3],
    /// La otra mitad de un cofre doble.
    pub pos2: Option<[i32; 3]>,
    pub lines: Vec<Line>,
}

impl Container {
    /// Centro del contenedor en el mundo (el punto medio de las dos mitades en un doble).
    pub fn center(&self) -> [f64; 3] {
        let c = |p: [i32; 3]| [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5, f64::from(p[2]) + 0.5];
        let a = c(self.pos);
        match self.pos2 {
            Some(p) => {
                let b = c(p);
                [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0]
            }
            None => a,
        }
    }

    pub fn distance_to(&self, from: [f64; 3]) -> f64 {
        let c = self.center();
        ((c[0] - from[0]).powi(2) + (c[1] - from[1]).powi(2) + (c[2] - from[2]).powi(2)).sqrt()
    }

    /// Caja que lo envuelve: `[min x, y, z, max x, y, z]`.
    pub fn bounds(&self) -> [f64; 6] {
        let a = self.pos.map(f64::from);
        let b = self.pos2.unwrap_or(self.pos).map(f64::from);
        [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2]), a[0].max(b[0]) + 1.0, a[1].max(b[1]) + 1.0, a[2].max(b[2]) + 1.0]
    }

    /// Dos contenedores son el mismo si ocupan los mismos bloques.
    pub fn same_place(&self, other: &Container) -> bool {
        self.pos == other.pos
    }
}

/// Lo que el servidor vio en un momento, en la dimensión del jugador.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub dimension: String,
    pub radius: i32,
    /// Había más contenedores de los que caben en la respuesta.
    pub truncated: bool,
    /// Ids de objeto (`minecraft:diamond`) a los que apuntan las líneas.
    pub items: Vec<String>,
    pub containers: Vec<Container>,
}

/// La instantánea en la red: listas planas de enteros, sin estructuras anidadas.
#[derive(mod_api::PayloadCodec)]
pub struct SnapshotMsg {
    pub dimension: String,
    pub radius: VarInt,
    pub truncated: bool,
    pub items: Vec<String>,
    /// Un código `ContainerKind::code` por contenedor.
    pub kinds: Vec<VarInt>,
    /// Seis por contenedor: x, y, z de la primera mitad y de la segunda (ceros si no es doble).
    pub coords: Vec<VarInt>,
    /// Cuántas líneas tiene cada contenedor.
    pub line_counts: Vec<VarInt>,
    /// Tres por línea: índice de objeto, sueltos, dentro de shulker.
    pub lines: Vec<VarInt>,
}

/// Petición del cliente: el radio que quiere (el servidor lo acota).
#[derive(mod_api::PayloadCodec)]
pub struct RequestMsg {
    pub radius: VarInt,
}

fn vi(n: u32) -> VarInt {
    VarInt(i32::try_from(n).unwrap_or(i32::MAX))
}

impl Snapshot {
    pub fn to_wire(&self) -> SnapshotMsg {
        let mut kinds = Vec::with_capacity(self.containers.len());
        let mut coords = Vec::with_capacity(self.containers.len() * 6);
        let mut line_counts = Vec::with_capacity(self.containers.len());
        let mut lines = Vec::new();
        for c in &self.containers {
            kinds.push(VarInt(c.kind.code()));
            coords.extend(c.pos.map(VarInt));
            coords.extend(c.pos2.unwrap_or([0; 3]).map(VarInt));
            line_counts.push(VarInt(c.lines.len() as i32));
            for l in &c.lines {
                lines.extend([vi(l.item), vi(l.direct), vi(l.nested)]);
            }
        }
        SnapshotMsg {
            dimension: self.dimension.clone(),
            radius: VarInt(self.radius),
            truncated: self.truncated,
            items: self.items.clone(),
            kinds,
            coords,
            line_counts,
            lines,
        }
    }

    /// Como `to_wire`, pero si no cabe en `limit` bytes quita los contenedores más lejanos
    /// (van ordenados por distancia) hasta que quepa, y marca la instantánea como recortada.
    pub fn to_wire_within(&mut self, limit: usize) -> SnapshotMsg {
        loop {
            let msg = self.to_wire();
            if self.containers.is_empty() || mod_api::encode_payload(&msg, limit).is_ok() {
                return msg;
            }
            self.containers.truncate(self.containers.len() / 2);
            self.truncated = true;
        }
    }

    /// Reconstruye la instantánea; `None` si las listas no cuadran entre sí.
    pub fn from_wire(msg: &SnapshotMsg) -> Option<Snapshot> {
        let n = msg.kinds.len();
        if msg.coords.len() != n * 6 || msg.line_counts.len() != n {
            return None;
        }
        let mut cursor = 0usize;
        let mut containers = Vec::with_capacity(n);
        for i in 0..n {
            let kind = ContainerKind::from_code(msg.kinds[i].0)?;
            let c = &msg.coords[i * 6..i * 6 + 6];
            let pos = [c[0].0, c[1].0, c[2].0];
            let pos2 = kind.is_double().then_some([c[3].0, c[4].0, c[5].0]);
            let count = usize::try_from(msg.line_counts[i].0).ok()?;
            let raw = msg.lines.get(cursor..cursor.checked_add(count.checked_mul(3)?)?)?;
            cursor += count * 3;
            let mut lines = Vec::with_capacity(count);
            for l in raw.chunks_exact(3) {
                let item = u32::try_from(l[0].0).ok()?;
                if item as usize >= msg.items.len() {
                    return None;
                }
                lines.push(Line { item, direct: l[1].0.max(0) as u32, nested: l[2].0.max(0) as u32 });
            }
            containers.push(Container { kind, pos, pos2, lines });
        }
        if cursor != msg.lines.len() {
            return None;
        }
        Some(Snapshot {
            dimension: msg.dimension.clone(),
            radius: clamp_radius(msg.radius.0),
            truncated: msg.truncated,
            items: msg.items.clone(),
            containers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Snapshot {
        Snapshot {
            dimension: "minecraft:overworld".into(),
            radius: 32,
            truncated: false,
            items: vec!["minecraft:diamond".into(), "minecraft:stick".into()],
            containers: vec![
                Container {
                    kind: ContainerKind::DoubleChest,
                    pos: [10, 64, -3],
                    pos2: Some([11, 64, -3]),
                    lines: vec![Line { item: 0, direct: 12, nested: 0 }, Line { item: 1, direct: 3, nested: 64 }],
                },
                Container { kind: ContainerKind::Barrel, pos: [0, 70, 0], pos2: None, lines: vec![] },
            ],
        }
    }

    #[test]
    fn wire_roundtrip_keeps_everything() {
        let s = sample();
        assert_eq!(Snapshot::from_wire(&s.to_wire()), Some(s));
    }

    #[test]
    fn wire_with_inconsistent_lists_is_refused() {
        let mut m = sample().to_wire();
        m.lines.pop();
        assert_eq!(Snapshot::from_wire(&m), None);
        let mut m = sample().to_wire();
        m.lines[0] = VarInt(99); // objeto fuera de la tabla
        assert_eq!(Snapshot::from_wire(&m), None);
        let mut m = sample().to_wire();
        m.kinds[0] = VarInt(77);
        assert_eq!(Snapshot::from_wire(&m), None);
        let mut m = sample().to_wire();
        m.coords.pop();
        assert_eq!(Snapshot::from_wire(&m), None);
    }

    #[test]
    fn negative_wire_counts_do_not_panic() {
        let mut m = sample().to_wire();
        m.line_counts[0] = VarInt(-1);
        assert_eq!(Snapshot::from_wire(&m), None);
    }

    #[test]
    fn wire_roundtrip_through_the_codec() {
        let msg = sample().to_wire();
        let bytes = mod_api::encode_payload(&msg, 4096).expect("cabe");
        let back: SnapshotMsg = mod_api::decode_payload(&bytes).expect("decodifica");
        assert_eq!(Snapshot::from_wire(&back), Some(sample()));
    }

    #[test]
    fn radius_is_clamped_to_the_allowed_range() {
        assert_eq!(clamp_radius(0), RADIUS_MIN);
        assert_eq!(clamp_radius(32), 32);
        assert_eq!(clamp_radius(1000), RADIUS_MAX);
        assert_eq!(clamp_radius(i32::MIN), RADIUS_MIN);
    }

    #[test]
    fn double_container_has_one_center_between_halves() {
        let c = &sample().containers[0];
        assert_eq!(c.center(), [11.0, 64.5, -2.5]);
        assert_eq!(c.bounds(), [10.0, 64.0, -3.0, 12.0, 65.0, -2.0]);
        let single = &sample().containers[1];
        assert_eq!(single.bounds(), [0.0, 70.0, 0.0, 1.0, 71.0, 1.0]);
    }

    #[test]
    fn distance_is_measured_to_the_center() {
        let c = Container { kind: ContainerKind::Chest, pos: [3, 0, 4], pos2: None, lines: vec![] };
        let d = c.distance_to([0.5, 0.5, 0.5]);
        assert!((d - 5.0).abs() < 1e-9, "{d}");
    }

    #[test]
    fn kinds_map_block_entities_and_codes() {
        for k in [
            ContainerKind::Chest,
            ContainerKind::TrappedChest,
            ContainerKind::DoubleChest,
            ContainerKind::DoubleTrappedChest,
            ContainerKind::Barrel,
            ContainerKind::ShulkerBox,
        ] {
            assert_eq!(ContainerKind::from_code(k.code()), Some(k));
        }
        assert_eq!(ContainerKind::from_block_entity("minecraft:ender_chest"), None);
        assert_eq!(ContainerKind::from_block_entity("minecraft:hopper"), None);
        assert_eq!(ContainerKind::Chest.doubled(), ContainerKind::DoubleChest);
        assert_eq!(ContainerKind::Barrel.doubled(), ContainerKind::Barrel);
    }
}
