//! NBT mínimo para viajar en un payload: el juego no expone el NBT de red a los mods, y el
//! objeto de la basura (con sus componentes) tiene que llegar al cliente para dibujarlo.
//! Formato: un byte de tipo y la carga, recursivo, con tope de profundidad y de tamaño.
use mod_api::{Compound, Tag};

const MAX_DEPTH: usize = 32;
const MAX_BYTES: usize = 256 * 1024;

fn put_str(out: &mut Vec<u8>, text: &str) {
    out.extend((text.len() as u32).to_be_bytes());
    out.extend(text.as_bytes());
}

fn put(out: &mut Vec<u8>, tag: &Tag) -> Option<()> {
    out.push(tag.id());
    match tag {
        Tag::End => {}
        Tag::Byte(v) => out.push(*v as u8),
        Tag::Short(v) => out.extend(v.to_be_bytes()),
        Tag::Int(v) => out.extend(v.to_be_bytes()),
        Tag::Long(v) => out.extend(v.to_be_bytes()),
        Tag::Float(v) => out.extend(v.to_be_bytes()),
        Tag::Double(v) => out.extend(v.to_be_bytes()),
        Tag::ByteArray(v) => {
            out.extend((v.len() as u32).to_be_bytes());
            out.extend(v);
        }
        Tag::String(v) => put_str(out, &String::from_utf16_lossy(&v.0)),
        Tag::List(values) => {
            out.extend((values.len() as u32).to_be_bytes());
            for value in values {
                put(out, value)?;
            }
        }
        Tag::Compound(map) => put_compound(out, map)?,
        Tag::IntArray(v) => {
            out.extend((v.len() as u32).to_be_bytes());
            v.iter().for_each(|n| out.extend(n.to_be_bytes()));
        }
        Tag::LongArray(v) => {
            out.extend((v.len() as u32).to_be_bytes());
            v.iter().for_each(|n| out.extend(n.to_be_bytes()));
        }
    }
    (out.len() <= MAX_BYTES).then_some(())
}

fn put_compound(out: &mut Vec<u8>, map: &Compound) -> Option<()> {
    out.extend((map.len() as u32).to_be_bytes());
    for (key, value) in map {
        put_str(out, &String::from_utf16_lossy(&key.0));
        put(out, value)?;
    }
    Some(())
}

/// El compuesto como bytes, o `None` si es demasiado grande.
pub fn encode(item: &Compound) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    put_compound(&mut out, item)?;
    (out.len() <= MAX_BYTES).then_some(out)
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }
    fn len(&mut self) -> Option<usize> {
        let n = u32::from_be_bytes(self.array()?) as usize;
        // Nada ocupa menos de un byte: un largo mayor que lo que queda es un paquete roto.
        (n <= self.0.len()).then_some(n)
    }
    fn string(&mut self) -> Option<String> {
        let n = self.len()?;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    fn tag(&mut self, depth: usize) -> Option<Tag> {
        if depth > MAX_DEPTH {
            return None;
        }
        let id = self.array::<1>()?[0];
        self.payload(id, depth)
    }
    fn payload(&mut self, id: u8, depth: usize) -> Option<Tag> {
        Some(match id {
            0 => Tag::End,
            1 => Tag::Byte(self.array::<1>()?[0] as i8),
            2 => Tag::Short(i16::from_be_bytes(self.array()?)),
            3 => Tag::Int(i32::from_be_bytes(self.array()?)),
            4 => Tag::Long(i64::from_be_bytes(self.array()?)),
            5 => Tag::Float(u32::from_be_bytes(self.array()?)),
            6 => Tag::Double(u64::from_be_bytes(self.array()?)),
            7 => {
                let n = self.len()?;
                Tag::ByteArray(self.take(n)?.to_vec())
            }
            8 => Tag::String(self.string()?.as_str().into()),
            9 => {
                let n = self.len()?;
                Tag::List((0..n).map(|_| self.tag(depth + 1)).collect::<Option<_>>()?)
            }
            10 => Tag::Compound(self.compound(depth + 1)?),
            11 => {
                let n = self.len()?;
                Tag::IntArray((0..n).map(|_| Some(i32::from_be_bytes(self.array()?))).collect::<Option<_>>()?)
            }
            12 => {
                let n = self.len()?;
                Tag::LongArray((0..n).map(|_| Some(i64::from_be_bytes(self.array()?))).collect::<Option<_>>()?)
            }
            _ => return None,
        })
    }
    fn compound(&mut self, depth: usize) -> Option<Compound> {
        if depth > MAX_DEPTH {
            return None;
        }
        let n = self.len()?;
        let mut map = Compound::new();
        for _ in 0..n {
            let key = self.string()?;
            let value = self.tag(depth + 1)?;
            map.insert(key.as_str().into(), value);
        }
        Some(map)
    }
}

/// Los bytes de `encode` de vuelta a compuesto; `None` ante cualquier dato roto.
pub fn decode(bytes: &[u8]) -> Option<Compound> {
    let mut reader = Reader(bytes);
    let map = reader.compound(0)?;
    reader.0.is_empty().then_some(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item() -> Compound {
        Compound::from_iter([
            ("id".into(), Tag::String("minecraft:diamond_pickaxe".into())),
            ("count".into(), Tag::Int(1)),
            (
                "components".into(),
                Tag::Compound(Compound::from_iter([
                    ("minecraft:damage".into(), Tag::Int(7)),
                    (
                        "minecraft:enchantments".into(),
                        Tag::Compound(Compound::from_iter([("minecraft:efficiency".into(), Tag::Int(5))])),
                    ),
                    ("lore".into(), Tag::List(vec![Tag::String("ñandú".into()), Tag::String("x".into())])),
                    ("b".into(), Tag::Byte(-3)),
                    ("l".into(), Tag::Long(-1 << 40)),
                    ("f".into(), Tag::Float(0x3f80_0000)),
                    ("d".into(), Tag::Double(0x3ff0_0000_0000_0000)),
                    ("ia".into(), Tag::IntArray(vec![1, -2, 3])),
                    ("la".into(), Tag::LongArray(vec![9, -9])),
                    ("ba".into(), Tag::ByteArray(vec![1, 2, 3])),
                ])),
            ),
        ])
    }

    #[test]
    fn roundtrip_keeps_every_tag_kind() {
        let bytes = encode(&item()).unwrap();
        assert_eq!(decode(&bytes), Some(item()));
    }

    #[test]
    fn empty_compound_roundtrips() {
        assert_eq!(decode(&encode(&Compound::new()).unwrap()), Some(Compound::new()));
    }

    #[test]
    fn broken_input_is_refused_not_panicked() {
        let bytes = encode(&item()).unwrap();
        for cut in 0..bytes.len() {
            assert_eq!(decode(&bytes[..cut]), None, "cortado en {cut}");
        }
        let mut extra = bytes.clone();
        extra.push(0);
        assert_eq!(decode(&extra), None, "bytes sobrantes");
        // Un largo enorme no reserva memoria: se rechaza.
        assert_eq!(decode(&[0xFF, 0xFF, 0xFF, 0xFF]), None);
        assert_eq!(decode(&[0, 0, 0, 1, 0, 0, 0, 1, b'a', 99]), None, "tipo desconocido");
    }

    #[test]
    fn nesting_is_capped() {
        let mut tag = Tag::Int(1);
        for _ in 0..(MAX_DEPTH + 8) {
            tag = Tag::Compound(Compound::from_iter([("a".into(), tag)]));
        }
        let Tag::Compound(root) = tag else { unreachable!() };
        let bytes = encode(&root).unwrap();
        assert_eq!(decode(&bytes), None);
    }
}
