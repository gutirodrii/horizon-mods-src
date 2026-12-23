//! Mensajes entre cliente y servidor. Solo sirven para las estructuras: el mapa y los waypoints
//! viven en el cliente y funcionan aunque el servidor no tenga el mod.
use crate::structures::Structure;
use mod_api::VarInt;

pub const CH_HELLO: &str = "world_map_waypoints:hello";
pub const CH_STRUCTURES: &str = "world_map_waypoints:structures";

/// El cliente avisa de que tiene el mod y de su radio de exploración (en chunks).
#[derive(mod_api::PayloadCodec)]
pub struct HelloMsg {
    pub radius: VarInt,
}

/// Trozos de estructura que el jugador ha tenido a la vista, en listas paralelas.
#[derive(mod_api::PayloadCodec)]
pub struct StructuresMsg {
    pub dimension: String,
    pub ids: Vec<String>,
    pub xs: Vec<VarInt>,
    pub ys: Vec<VarInt>,
    pub zs: Vec<VarInt>,
}

/// Estructuras como máximo en un mensaje.
pub const MAX_PER_MSG: usize = 256;

impl StructuresMsg {
    pub fn new(dimension: &str, list: &[Structure]) -> StructuresMsg {
        let list = &list[..list.len().min(MAX_PER_MSG)];
        StructuresMsg {
            dimension: dimension.to_owned(),
            ids: list.iter().map(|s| s.id.clone()).collect(),
            xs: list.iter().map(|s| VarInt(s.lo[0])).collect(),
            ys: list.iter().map(|s| VarInt(s.lo[1])).collect(),
            zs: list.iter().map(|s| VarInt(s.lo[2])).collect(),
        }
    }

    /// Las estructuras del mensaje; las listas de distinta longitud se recortan a la menor.
    pub fn structures(&self) -> Vec<Structure> {
        let n = self.ids.len().min(self.xs.len()).min(self.ys.len()).min(self.zs.len()).min(MAX_PER_MSG);
        (0..n)
            .filter(|&i| !self.ids[i].is_empty() && self.ids[i].len() < 128)
            .map(|i| Structure::at(&self.ids[i], [self.xs[i].0, self.ys[i].0, self.zs[i].0]))
            .collect()
    }
}

/// Radio de exploración: límites y valor por defecto, en chunks.
pub const RADIUS_MIN: i32 = 2;
pub const RADIUS_MAX: i32 = 16;
pub const RADIUS_DEFAULT: i32 = 8;

pub fn clamp_radius(r: i32) -> i32 {
    r.clamp(RADIUS_MIN, RADIUS_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structures_survive_the_message() {
        let list = vec![
            Structure::at("minecraft:village_plains", [10, 70, -300]),
            Structure::at("minecraft:mineshaft", [-5, -20, 4]),
        ];
        let msg = StructuresMsg::new("minecraft:overworld", &list);
        assert_eq!(msg.structures(), list);
        let mut bad = StructuresMsg::new("d", &list);
        bad.zs.pop();
        assert_eq!(bad.structures().len(), 1);
        assert_eq!(clamp_radius(50), RADIUS_MAX);
    }
}
