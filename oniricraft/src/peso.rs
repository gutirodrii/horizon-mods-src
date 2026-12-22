//! El Peso Onírico (sección 5): las secuelas en la vigilia de morir en un sueño.
use crate::history::DAY_TICKS;

/// Escalones del Peso, de menos a más. Cada uno incluye los efectos de los anteriores.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Peso {
    #[default]
    Ninguno,
    /// Niebla espesa en cualquier bioma.
    Niebla,
    /// Además, figuras de mobs del sueño que observan desde lejos.
    Sombras,
    /// Además, sonidos del sueño en el mundo real.
    Ecos,
    /// Además, no se puede dormir la noche siguiente.
    Insomnio,
}

/// Cuánto dura el Peso si no se quema Incienso: un día completo.
pub const DURATION: i64 = DAY_TICKS;

impl Peso {
    /// El Peso que deja morir con la lucidez `level` (tabla de la sección 5).
    pub fn from_lucidity(level: u8) -> Peso {
        match level {
            0 | 1 => Peso::Niebla,
            2 => Peso::Sombras,
            3 | 4 => Peso::Ecos,
            _ => Peso::Insomnio,
        }
    }

    pub fn index(self) -> u8 {
        self as u8
    }

    pub fn from_index(i: u8) -> Peso {
        match i {
            1 => Peso::Niebla,
            2 => Peso::Sombras,
            3 => Peso::Ecos,
            4 => Peso::Insomnio,
            _ => Peso::Ninguno,
        }
    }

    pub fn fog(self) -> bool {
        self >= Peso::Niebla
    }

    pub fn shadows(self) -> bool {
        self >= Peso::Sombras
    }

    pub fn echoes(self) -> bool {
        self >= Peso::Ecos
    }

    pub fn insomnia(self) -> bool {
        self >= Peso::Insomnio
    }

    pub fn name(self) -> &'static str {
        match self {
            Peso::Ninguno => "Ninguno",
            Peso::Niebla => "Niebla persistente",
            Peso::Sombras => "Niebla y Sombras",
            Peso::Ecos => "Niebla, Sombras y Ecos",
            Peso::Insomnio => "Insomnio",
        }
    }

    /// Aviso al despertar tras morir.
    pub fn warning(self) -> &'static str {
        match self {
            Peso::Ninguno => "",
            Peso::Niebla => "Despiertas con la cabeza nublada: una niebla espesa te seguirá durante un día.",
            Peso::Sombras => "La niebla no se va... y algo te observa desde lejos. No atacan. Jamás. ¿Verdad?",
            Peso::Ecos => "Niebla, sombras... y ahora oyes el sueño despierto.",
            Peso::Insomnio => "El sueño no te quiere de vuelta todavía: no podrás dormir la próxima noche.",
        }
    }
}

/// Peso activo en `now` (tiempo de juego), dado el guardado y su caducidad.
pub fn active(peso: Peso, until: i64, now: i64) -> Peso {
    if now < until { peso } else { Peso::Ninguno }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_of_section_five() {
        assert_eq!(Peso::from_lucidity(0), Peso::Niebla);
        assert_eq!(Peso::from_lucidity(1), Peso::Niebla);
        assert_eq!(Peso::from_lucidity(2), Peso::Sombras);
        assert_eq!(Peso::from_lucidity(3), Peso::Ecos);
        assert_eq!(Peso::from_lucidity(4), Peso::Ecos);
        assert_eq!(Peso::from_lucidity(5), Peso::Insomnio);
    }

    #[test]
    fn effects_accumulate() {
        assert!(Peso::Niebla.fog() && !Peso::Niebla.shadows());
        assert!(Peso::Ecos.fog() && Peso::Ecos.shadows() && Peso::Ecos.echoes() && !Peso::Ecos.insomnia());
        assert!(Peso::Insomnio.insomnia());
        assert!(!Peso::Ninguno.fog());
    }

    #[test]
    fn expires() {
        assert_eq!(active(Peso::Ecos, 100, 99), Peso::Ecos);
        assert_eq!(active(Peso::Ecos, 100, 100), Peso::Ninguno);
        for i in 0..5 {
            assert_eq!(Peso::from_index(i).index(), i);
        }
    }
}
