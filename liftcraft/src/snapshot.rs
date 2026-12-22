//! Instantánea de la cabina durante un viaje fluido.
//!
//! Mientras la cabina se desliza como entidades de visualización, sus bloques no existen en el
//! mundo. La instantánea los guarda como texto (en la entidad de bloque del motor, que se queda
//! en su sitio) para poder devolverlos al llegar o si el servidor se detiene a medias.
//! Pura: no toca el mundo.

/// Clase de bloque del ascensor que puede formar parte de la cabina.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Platform,
    Core,
    Glass,
    Selector,
    Door,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Platform, Kind::Core, Kind::Glass, Kind::Selector, Kind::Door];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Platform => "platform",
            Kind::Core => "core",
            Kind::Glass => "glass",
            Kind::Selector => "selector",
            Kind::Door => "door",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Identificador del bloque.
    pub fn block_id(self) -> &'static str {
        match self {
            Kind::Platform => "liftcraft:elevator_platform",
            Kind::Core => "liftcraft:elevator_core",
            Kind::Glass => "liftcraft:elevator_glass",
            Kind::Selector => "liftcraft:floor_selector",
            Kind::Door => "liftcraft:elevator_door",
        }
    }

    /// Propiedades de estado que tiene este bloque.
    pub fn properties(self) -> &'static [&'static str] {
        match self {
            Kind::Selector => &["facing", "status"],
            Kind::Door => &["facing", "open"],
            _ => &[],
        }
    }
}

/// Un bloque de la cabina, con su posición respecto al motor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub rel: [i32; 3],
    pub kind: Kind,
    pub props: Vec<(String, String)>,
}

/// Texto de la instantánea: una línea por bloque, `dx dy dz clase prop=valor,prop=valor`.
pub fn encode(cells: &[Cell]) -> String {
    let mut out = String::new();
    for c in cells {
        let props: Vec<String> = c.props.iter().map(|(k, v)| format!("{k}={v}")).collect();
        out.push_str(&format!("{} {} {} {} {}\n", c.rel[0], c.rel[1], c.rel[2], c.kind.name(), props.join(",")));
    }
    out
}

/// Lee una instantánea; las líneas que no se entienden se ignoran.
pub fn decode(text: &str) -> Vec<Cell> {
    text.lines()
        .filter_map(|line| {
            let mut it = line.splitn(5, ' ');
            let rel = [it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?];
            let kind = Kind::from_name(it.next()?)?;
            let props = it
                .next()
                .unwrap_or("")
                .split(',')
                .filter_map(|p| p.split_once('='))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect();
            Some(Cell { rel, kind, props })
        })
        .collect()
}

/// Posición absoluta de una celda para un motor en `origin`.
pub fn place(origin: [i32; 3], rel: [i32; 3]) -> [i32; 3] {
    [origin[0] + rel[0], origin[1] + rel[1], origin[2] + rel[2]]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(rel: [i32; 3], kind: Kind, props: &[(&str, &str)]) -> Cell {
        Cell { rel, kind, props: props.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect() }
    }

    #[test]
    fn roundtrip_keeps_every_block() {
        let cells = vec![
            cell([0, 0, 0], Kind::Core, &[]),
            cell([1, 0, -1], Kind::Platform, &[]),
            cell([-1, 1, 0], Kind::Selector, &[("facing", "north"), ("status", "idle")]),
            cell([2, 2, 3], Kind::Door, &[("facing", "east"), ("open", "false")]),
            cell([0, 1, 1], Kind::Glass, &[]),
        ];
        assert_eq!(decode(&encode(&cells)), cells);
    }

    #[test]
    fn decode_skips_garbage_lines() {
        let text = "0 0 0 core \nbasura\n1 x 2 glass \n3 1 0 elevator_wall \n0 1 0 glass \n";
        let cells = decode(text);
        assert_eq!(cells, vec![cell([0, 0, 0], Kind::Core, &[]), cell([0, 1, 0], Kind::Glass, &[])]);
    }

    #[test]
    fn empty_snapshot_is_empty() {
        assert!(decode("").is_empty());
        assert_eq!(encode(&[]), "");
    }

    #[test]
    fn every_kind_has_a_distinct_name_and_block() {
        for (i, a) in Kind::ALL.iter().enumerate() {
            assert_eq!(Kind::from_name(a.name()), Some(*a));
            for b in &Kind::ALL[i + 1..] {
                assert_ne!(a.name(), b.name());
                assert_ne!(a.block_id(), b.block_id());
            }
        }
    }

    #[test]
    fn place_adds_the_offset() {
        assert_eq!(place([10, 64, -3], [1, 2, -1]), [11, 66, -4]);
    }
}
