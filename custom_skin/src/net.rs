//! Los mensajes entre cliente y servidor.
//!
//! - `custom_skin:upload` (cliente → servidor): la skin del jugador, o ninguna si la desactiva.
//! - `custom_skin:skin` (servidor → clientes): la skin de un jugador, o ninguna (volver a la normal).
//!
//! Ambos son opcionales: un servidor o cliente sin el mod sigue pudiendo conectarse.

use crate::skin::SKIN_BYTES;
use mod_api::{PayloadCodec, PayloadDecodeError, PayloadReader, PayloadWriter};

pub const CH_UPLOAD: &str = "custom_skin:upload";
pub const CH_SKIN: &str = "custom_skin:skin";

/// Exactamente 64×64 RGBA. El `Vec<u8>` genérico del codec admite 4096 entradas como mucho, así
/// que estos 16384 bytes van como un bloque de bytes con su propio límite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels(pub Vec<u8>);

impl PayloadCodec for Pixels {
    fn encode(&self, out: &mut PayloadWriter) {
        out.bytes(&self.0, SKIN_BYTES);
    }

    fn decode(input: &mut PayloadReader<'_>) -> Result<Self, PayloadDecodeError> {
        let bytes = input.bytes(SKIN_BYTES)?;
        if bytes.len() != SKIN_BYTES {
            return Err(PayloadDecodeError::InvalidValue);
        }
        Ok(Self(bytes.to_vec()))
    }

    fn schema(_: &mut Vec<std::any::TypeId>) -> u64 {
        mod_api::payload_schema_leaf("custom_skin:pixels/1")
    }
}

/// Cliente → servidor: «esta es mi skin» (`None`: no uso skin personalizada).
#[derive(PayloadCodec, Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    pub pixels: Option<Pixels>,
    pub slim: bool,
}

/// Servidor → clientes: la skin del jugador `uuid` (`None`: que vuelva a su skin normal).
#[derive(PayloadCodec, Clone, Debug, PartialEq, Eq)]
pub struct PlayerSkin {
    pub uuid_hi: i64,
    pub uuid_lo: i64,
    pub pixels: Option<Pixels>,
    pub slim: bool,
}

impl PlayerSkin {
    pub fn new(uuid: u128, pixels: Option<Pixels>, slim: bool) -> Self {
        Self { uuid_hi: (uuid >> 64) as u64 as i64, uuid_lo: uuid as u64 as i64, pixels, slim }
    }

    pub fn uuid(&self) -> u128 {
        (u128::from(self.uuid_hi as u64) << 64) | u128::from(self.uuid_lo as u64)
    }
}
