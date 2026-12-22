//! Orientación de los paneles (pura).

/// Orientación cardinal hacia la que mira el frente de un panel colocado por alguien que mira
/// con ese `yaw` (en grados, 0 = sur, 90 = oeste, 180 = norte, 270 = este): el panel mira hacia él.
pub fn facing_toward_player(yaw: f32) -> &'static str {
    let y = f64::from(yaw).rem_euclid(360.0);
    match ((y + 45.0) / 90.0) as i32 % 4 {
        0 => "north", // el jugador mira al sur, el panel mira al norte
        1 => "east",  // mira al oeste
        2 => "south", // mira al norte
        _ => "west",  // mira al este
    }
}

/// Normaliza el nombre de la cara pulsada: solo las cuatro horizontales valen.
pub fn horizontal_face(face: &str) -> Option<&'static str> {
    match face {
        "north" => Some("north"),
        "south" => Some("south"),
        "east" => Some("east"),
        "west" => Some("west"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_faces_the_player() {
        assert_eq!(facing_toward_player(0.0), "north");
        assert_eq!(facing_toward_player(90.0), "east");
        assert_eq!(facing_toward_player(180.0), "south");
        assert_eq!(facing_toward_player(270.0), "west");
        assert_eq!(facing_toward_player(-90.0), "west");
        assert_eq!(facing_toward_player(360.0 + 44.0), "north");
        assert_eq!(facing_toward_player(46.0), "east");
    }

    #[test]
    fn only_horizontal_faces_count() {
        assert_eq!(horizontal_face("north"), Some("north"));
        assert_eq!(horizontal_face("up"), None);
        assert_eq!(horizontal_face("down"), None);
    }
}
