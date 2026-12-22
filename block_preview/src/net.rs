//! Lo que viaja por la red: en modo manual el cliente avisa al servidor de cómo ha previsualizado el
//! bloque, y el servidor lo aplica cuando el jugador lo coloca de verdad.
//!
//! El canal es opcional: contra un servidor sin el mod la previsualización funciona igual y solo la
//! rotación manual no llega a la colocación definitiva.
use mod_api::{PayloadCodec, ToServer};
use std::sync::OnceLock;

/// Canal de los avisos del cliente.
pub const MANUAL_CHANNEL: &str = "block_preview:manual";

/// Una propiedad de bloque y su valor (`facing` = `east`).
#[derive(PayloadCodec, Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub value: String,
}

/// Una de las posiciones que ocupa el bloque que se previsualiza.
#[derive(PayloadCodec, Clone, Debug, PartialEq, Eq)]
pub struct PartMsg {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Id del bloque esperado (`minecraft:oak_door`).
    pub block: String,
    pub props: Vec<Entry>,
}

impl PartMsg {
    pub fn pos(&self) -> [i32; 3] {
        [self.x, self.y, self.z]
    }
}

/// «Voy a colocar esto, orientado así»: las partes del bloque con sus propiedades de orientación.
#[derive(PayloadCodec, Clone, Debug, PartialEq, Eq, Default)]
pub struct Manual {
    pub parts: Vec<PartMsg>,
}

/// Ficha del canal, para enviar.
pub static MANUAL: OnceLock<ToServer<Manual>> = OnceLock::new();

/// Propiedades que una colocación manual puede cambiar. El resto lo decide el juego: así un cliente
/// no puede usar el canal para escribir cualquier estado.
pub const ORIENTATION: &[&str] = &[
    "facing", "axis", "half", "type", "hinge", "rotation", "face", "shape", "hanging",
];

/// Partes y propiedades que se aceptan como mucho en un aviso.
pub const MAX_PARTS: usize = 4;
pub const MAX_PROPS: usize = 12;

/// Deja solo lo que el servidor aceptará: pocas partes y solo propiedades de orientación.
pub fn sanitize(manual: Manual) -> Manual {
    let parts = manual
        .parts
        .into_iter()
        .take(MAX_PARTS)
        .map(|mut p| {
            p.props.retain(|e| ORIENTATION.contains(&e.name.as_str()));
            p.props.truncate(MAX_PROPS);
            p
        })
        .collect();
    Manual { parts }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(y: i32, props: &[(&str, &str)]) -> PartMsg {
        PartMsg {
            x: 3,
            y,
            z: -4,
            block: "minecraft:oak_door".into(),
            props: props
                .iter()
                .map(|(n, v)| Entry {
                    name: (*n).into(),
                    value: (*v).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn manual_round_trip() {
        let sent = Manual {
            parts: vec![
                part(64, &[("facing", "east"), ("hinge", "right")]),
                part(65, &[("facing", "east")]),
            ],
        };
        let bytes = mod_api::encode_payload(&sent, 512).unwrap();
        let back: Manual = mod_api::decode_payload(&bytes).unwrap();
        assert_eq!(back, sent);
        assert_eq!(back.parts[0].pos(), [3, 64, -4]);
    }

    #[test]
    fn sanitize_drops_foreign_properties_and_extra_parts() {
        let manual = Manual {
            parts: vec![
                part(
                    1,
                    &[
                        ("facing", "east"),
                        ("open", "true"),
                        ("powered", "true"),
                        ("half", "upper"),
                    ],
                ),
                part(2, &[]),
                part(3, &[]),
                part(4, &[]),
                part(5, &[]),
            ],
        };
        let clean = sanitize(manual);
        assert_eq!(clean.parts.len(), MAX_PARTS);
        let names: Vec<&str> = clean.parts[0]
            .props
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, ["facing", "half"]);
    }
}
