//! Lo que viaja por la red: el cliente pregunta por un bloque o una criatura y el servidor
//! contesta con la energía, los fluidos y lo que guarda el bloque, o con la vida de la criatura
//! (en el cliente solo se conoce la del propio jugador). Los dos canales son opcionales: contra un servidor sin
//! Waila el mod sigue funcionando y solo faltan los datos de máquinas.
use mod_api::{PayloadCodec, ToClient, ToServer, VarInt, VarLong};
use std::sync::OnceLock;

/// Canal de las preguntas del cliente.
pub const REQUEST_CHANNEL: &str = "waila:request";
/// Canal de las respuestas del servidor.
pub const INFO_CHANNEL: &str = "waila:info";

/// «¿Qué hay en este bloque?» o, con `entity`, «¿cuánta vida tiene esta criatura?».
#[derive(PayloadCodec, Clone, Debug, PartialEq)]
pub struct Request {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Id de red de la criatura (el mismo en cliente y servidor).
    pub entity: Option<VarInt>,
}

impl Request {
    pub fn at(pos: [i32; 3]) -> Self {
        Self { x: pos[0], y: pos[1], z: pos[2], entity: None }
    }
    pub fn entity(id: u32) -> Self {
        Self { x: 0, y: 0, z: 0, entity: Some(VarInt(id as i32)) }
    }
    pub fn pos(&self) -> [i32; 3] {
        [self.x, self.y, self.z]
    }
}

/// Energía guardada (FE).
#[derive(PayloadCodec, Clone, Debug, PartialEq)]
pub struct Energy {
    pub amount: VarLong,
    pub capacity: VarLong,
}

/// Un depósito de fluido: `id` es el fluido (`minecraft:water`), cantidades en mB.
#[derive(PayloadCodec, Clone, Debug, PartialEq)]
pub struct Fluid {
    pub id: String,
    pub amount: VarLong,
    pub capacity: VarLong,
}

/// Un objeto guardado (ya sumados los iguales).
#[derive(PayloadCodec, Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub count: VarLong,
}

/// Vida de una criatura, en centésimas de punto.
#[derive(PayloadCodec, Clone, Debug, PartialEq)]
pub struct Health {
    pub health: VarInt,
    pub max: VarInt,
}

impl Health {
    pub fn new(health: f32, max: f32) -> Self {
        Self { health: VarInt((health * 100.0).round() as i32), max: VarInt((max * 100.0).round() as i32) }
    }
    pub fn values(&self) -> (f32, f32) {
        (self.health.0 as f32 / 100.0, self.max.0 as f32 / 100.0)
    }
}

/// La respuesta del servidor para el bloque `x, y, z` o, con `entity`, para esa criatura.
#[derive(PayloadCodec, Clone, Debug, PartialEq, Default)]
pub struct Info {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub energy: Option<Energy>,
    pub fluids: Vec<Fluid>,
    pub items: Vec<Item>,
    /// Objetos distintos que había, aunque solo se manden los primeros.
    pub distinct_items: VarInt,
    pub entity: Option<VarInt>,
    pub health: Option<Health>,
}

impl Info {
    pub fn pos(&self) -> [i32; 3] {
        [self.x, self.y, self.z]
    }
}

/// Fichas que da el registro de los canales, para enviar.
pub static REQUEST: OnceLock<ToServer<Request>> = OnceLock::new();
pub static INFO: OnceLock<ToClient<Info>> = OnceLock::new();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_round_trip() {
        let sent = Request::at([1, -64, 300]);
        let bytes = mod_api::encode_payload(&sent, 64).unwrap();
        let back: Request = mod_api::decode_payload(&bytes).unwrap();
        assert_eq!(back, sent);
        assert_eq!(back.pos(), [1, -64, 300]);
        let sent = Request::entity(4242);
        let bytes = mod_api::encode_payload(&sent, 64).unwrap();
        assert_eq!(mod_api::decode_payload::<Request>(&bytes).unwrap(), sent);
    }

    #[test]
    fn health_round_trip() {
        let sent = Info { entity: Some(VarInt(7)), health: Some(Health::new(6.5, 8.0)), ..Info::default() };
        let bytes = mod_api::encode_payload(&sent, 256).unwrap();
        let back: Info = mod_api::decode_payload(&bytes).unwrap();
        assert_eq!(back.health.unwrap().values(), (6.5, 8.0));
    }

    #[test]
    fn info_round_trip() {
        let sent = Info {
            x: 4,
            y: 5,
            z: 6,
            energy: Some(Energy { amount: VarLong(431), capacity: VarLong(10_000) }),
            fluids: vec![Fluid {
                id: "minecraft:water".into(),
                amount: VarLong(1000),
                capacity: VarLong(4000),
            }],
            items: vec![Item { id: "minecraft:cobblestone".into(), count: VarLong(1728) }],
            distinct_items: VarInt(1),
            entity: None,
            health: None,
        };
        let bytes = mod_api::encode_payload(&sent, 4096).unwrap();
        let back: Info = mod_api::decode_payload(&bytes).unwrap();
        assert_eq!(back, sent);
    }
}
