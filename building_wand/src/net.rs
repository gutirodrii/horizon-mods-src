//! Lo que viaja por la red: el cliente pide una construcción y el servidor la valida y la hace.
use crate::shape::{Mode, Plane, Shape};
use mod_api::PayloadCodec;

/// Canal de la petición de construir.
pub const BUILD_CHANNEL: &str = "building_wand:build";

/// «Construye esto»: el modo, los dos puntos, el plano de la pared, el material y si se reemplaza.
/// El servidor no se fía: recalcula todo con sus límites.
#[derive(PayloadCodec, Clone, Debug, PartialEq, Eq)]
pub struct BuildRequest {
    pub mode: i32,
    pub plane: i32,
    pub ax: i32,
    pub ay: i32,
    pub az: i32,
    pub bx: i32,
    pub by: i32,
    pub bz: i32,
    /// Id del objeto-bloque del material (`minecraft:stone`).
    pub item: String,
    pub replace: bool,
}

impl BuildRequest {
    pub fn new(shape: &Shape, item: &str, replace: bool) -> Self {
        Self {
            mode: shape.mode.code(),
            plane: shape.plane.code(),
            ax: shape.a[0],
            ay: shape.a[1],
            az: shape.a[2],
            bx: shape.b[0],
            by: shape.b[1],
            bz: shape.b[2],
            item: item.to_owned(),
            replace,
        }
    }

    /// La forma pedida, o `None` si el modo no existe.
    pub fn shape(&self) -> Option<Shape> {
        Some(Shape::new(
            Mode::from_code(self.mode)?,
            [self.ax, self.ay, self.az],
            [self.bx, self.by, self.bz],
            Plane::from_code(self.plane),
        ))
    }
}

/// Largo máximo del id de material que se acepta.
pub const MAX_ID_LEN: usize = 128;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_round_trip() {
        let shape = Shape::new(Mode::Wall, [1, 64, -3], [5, 66, -3], Plane::X);
        let req = BuildRequest::new(&shape, "minecraft:stone", true);
        let bytes = mod_api::encode_payload(&req, 512).unwrap();
        let back: BuildRequest = mod_api::decode_payload(&bytes).unwrap();
        assert_eq!(back, req);
        assert_eq!(back.shape(), Some(shape));
        assert!(back.replace);
    }

    #[test]
    fn unknown_mode_is_refused() {
        let mut req = BuildRequest::new(
            &Shape::new(Mode::Line, [0; 3], [1, 0, 0], Plane::Z),
            "minecraft:dirt",
            false,
        );
        req.mode = 77;
        assert_eq!(req.shape(), None);
    }
}
