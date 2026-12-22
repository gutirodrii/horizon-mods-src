//! Tests del mod. Los PNG de `fixtures/` los genera `tools/gen_fixtures.py` con zlib real.

use crate::net::{Pixels, PlayerSkin, Upload};
use crate::skin::{self, SKIN_BYTES};
use crate::state::{Client, Skin, Source};
use crate::{png, settings};
use mod_api::{PayloadDecodeError, decode_payload, encode_payload};

const RGBA64: &[u8] = include_bytes!("fixtures/rgba64.png");
const RGB64X32: &[u8] = include_bytes!("fixtures/rgb64x32.png");
const RGBA16_128: &[u8] = include_bytes!("fixtures/rgba16_128.png");
const PALETTE4: &[u8] = include_bytes!("fixtures/palette4.png");

/// El mismo patrón que `pixel` en tools/gen_fixtures.py.
fn pixel(x: usize, y: usize) -> [u8; 4] {
    [
        ((x * 7 + y * 3) & 255) as u8,
        ((x * y) & 255) as u8,
        (((x ^ y) * 5) & 255) as u8,
        if (x + y) % 5 == 0 { 0 } else { 255 },
    ]
}

fn at(img: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    img[(y * width + x) * 4..][..4].try_into().unwrap()
}

// ---- PNG ---------------------------------------------------------------------------------

#[test]
fn decodes_rgba_with_dynamic_huffman_and_every_filter() {
    let img = png::decode(RGBA64).unwrap();
    assert_eq!((img.width, img.height), (64, 64));
    for y in 0..64 {
        for x in 0..64 {
            assert_eq!(at(&img.rgba, 64, x, y), pixel(x, y), "píxel {x},{y}");
        }
    }
}

#[test]
fn decodes_rgb_with_fixed_huffman() {
    let img = png::decode(RGB64X32).unwrap();
    assert_eq!((img.width, img.height), (64, 32));
    for y in 0..32 {
        for x in 0..64 {
            let p = pixel(x, y);
            assert_eq!(at(&img.rgba, 64, x, y), [p[0], p[1], p[2], 255], "píxel {x},{y}");
        }
    }
}

#[test]
fn decodes_sixteen_bit_by_keeping_the_high_byte() {
    let img = png::decode(RGBA16_128).unwrap();
    assert_eq!((img.width, img.height), (128, 128));
    for y in 0..128 {
        for x in 0..128 {
            assert_eq!(at(&img.rgba, 128, x, y), pixel(x / 2, y / 2), "píxel {x},{y}");
        }
    }
}

#[test]
fn decodes_a_four_bit_palette_with_transparency_from_stored_blocks() {
    let img = png::decode(PALETTE4).unwrap();
    assert_eq!((img.width, img.height), (8, 2));
    for y in 0..2 {
        for x in 0..8 {
            let i = (x + y * 8) % 16;
            let alpha = match i {
                0 => 0,
                1 => 128,
                _ => 255,
            };
            let expected = [(i * 16) as u8, (255 - i * 16) as u8, (i * 3) as u8, alpha];
            assert_eq!(at(&img.rgba, 8, x, y), expected, "píxel {x},{y}");
        }
    }
}

#[test]
fn refuses_what_is_not_a_good_png() {
    assert!(png::decode(b"hola").is_err());
    assert!(png::decode(&RGBA64[..RGBA64.len() / 2]).is_err(), "cortado");
    let mut corrupt = RGBA64.to_vec();
    let mid = corrupt.len() / 2;
    corrupt[mid] ^= 0x55;
    assert!(png::decode(&corrupt).is_err(), "CRC");
}

#[test]
fn checksums_match_known_values() {
    assert_eq!(png::crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(png::adler32(b"Wikipedia"), 0x11E6_0398);
}

// ---- Skin ----------------------------------------------------------------------------------

#[test]
fn a_64x64_skin_keeps_its_pixels_but_loses_base_transparency() {
    let skin = skin::from_png(RGBA64).unwrap();
    assert_eq!(skin.len(), SKIN_BYTES);
    // Capa de sombrero (32..64, 0..16): conserva su alfa.
    assert_eq!(at(&skin, 64, 35, 0), pixel(35, 0));
    // Cabeza (0..32, 0..16): siempre opaca.
    assert_eq!(at(&skin, 64, 0, 0)[3], 255);
    assert_eq!(at(&skin, 64, 5, 0), [pixel(5, 0)[0], pixel(5, 0)[1], pixel(5, 0)[2], 255]);
    // Capa exterior del cuerpo (0..64, 32..48): conserva su alfa.
    assert_eq!(at(&skin, 64, 3, 32), pixel(3, 32));
}

#[test]
fn a_64x32_skin_gets_mirrored_left_limbs() {
    let skin = skin::from_png(RGB64X32).unwrap();
    assert_eq!(skin.len(), SKIN_BYTES);
    // Pierna izquierda (16..32, 48..64) = pierna derecha (0..16, 16..32) en espejo, p. ej. la cara
    // frontal: origen (4,20) de 4×12, destino (20,52) con x invertida.
    for y in 0..12 {
        for x in 0..4 {
            let src = at(&skin, 64, 4 + x, 20 + y);
            let dst = at(&skin, 64, 20 + 3 - x, 52 + y);
            assert_eq!(src, dst, "pierna {x},{y}");
        }
    }
    // Brazo izquierdo (32..48, 48..64) desde el derecho (40..56, 16..32).
    for y in 0..12 {
        for x in 0..4 {
            assert_eq!(at(&skin, 64, 44 + x, 20 + y), at(&skin, 64, 36 + 3 - x, 52 + y), "brazo {x},{y}");
        }
    }
}

#[test]
fn an_hd_skin_is_scaled_down() {
    let hd = skin::from_png(RGBA16_128).unwrap();
    let plain = skin::from_png(RGBA64).unwrap();
    assert_eq!(hd, plain);
}

#[test]
fn odd_sizes_are_refused() {
    let err = skin::from_image(8, 2, &[0; 8 * 2 * 4]).unwrap_err();
    assert!(err.contains("8x2"), "{err}");
    assert!(skin::from_image(96, 96, &vec![0; 96 * 96 * 4]).is_err());
    assert!(skin::from_image(64, 48, &vec![0; 64 * 48 * 4]).is_err());
}

#[test]
fn the_notch_hack_clears_an_opaque_legacy_hat() {
    let mut rgba = vec![255u8; 64 * 32 * 4];
    rgba[0] = 7;
    let skin = skin::process_legacy(32, &rgba);
    assert_eq!(at(&skin, 64, 40, 4)[3], 0, "sombrero vaciado");
    assert_eq!(at(&skin, 64, 0, 0), [7, 255, 255, 255]);
}

// ---- Configuración ---------------------------------------------------------------------------

#[test]
fn the_default_config_names_no_skin() {
    assert_eq!(skin::parse_config_path(skin::CONFIG_DEFAULT), Ok(None));
}

#[test]
fn config_paths_are_read_in_every_quoting() {
    let read = |t: &str| skin::parse_config_path(t).unwrap();
    assert_eq!(read(r#"path = "C:/skins/yo.png""#), Some("C:/skins/yo.png".into()));
    assert_eq!(read(r"path = 'C:\skins\yo.png' # comentario"), Some(r"C:\skins\yo.png".into()));
    assert_eq!(read(r#"path = "C:\\skins\\yo.png""#), Some(r"C:\skins\yo.png".into()));
    // Escapes desconocidos se quedan tal cual: una ruta de Windows con comillas dobles funciona.
    assert_eq!(read(r#"path = "C:\Users\yo\skin.png""#), Some(r"C:\Users\yo\skin.png".into()));
    assert_eq!(read("# path = \"no\"\nother = 1\n  path=\"  skin.png  \"\n"), Some("skin.png".into()));
    assert_eq!(read("path = \"   \""), None);
}

#[test]
fn bad_config_lines_say_why() {
    let err = skin::parse_config_path("\npath = C:/skin.png").unwrap_err();
    assert!(err.contains("línea 2") && err.contains("comillas"), "{err}");
    assert!(skin::parse_config_path("path = \"sin cierre").is_err());
    assert!(skin::parse_config_path("path = \"a.png\" basura").is_err());
}

#[test]
fn load_source_reads_the_png_the_config_names() {
    let dir = std::env::temp_dir().join(format!("custom_skin_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("skin.png");
    std::fs::write(&file, RGBA64).unwrap();
    let config = format!("path = '{}'", file.display());
    match crate::load_source(&config) {
        Source::Loaded(rgba) => assert_eq!(&*rgba, skin::from_png(RGBA64).unwrap().as_slice()),
        other => panic!("{other:?}"),
    }
    let missing = format!("path = '{}'", dir.join("no_existe.png").display());
    assert!(matches!(crate::load_source(&missing), Source::Failed(..)));
    assert_eq!(crate::load_source(skin::CONFIG_DEFAULT), Source::NotConfigured);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Estado del cliente ----------------------------------------------------------------------

fn loaded_client() -> Client {
    Client { source: Source::Loaded(skin::from_png(RGBA64).unwrap().into()), ..Client::default() }
}

#[test]
fn the_own_skin_follows_the_settings() {
    let mut c = loaded_client();
    c.refresh_own(true, false);
    let own = c.own.clone().expect("activada");
    assert!(!own.slim);
    c.refresh_own(true, false);
    assert!(std::sync::Arc::ptr_eq(&own, c.own.as_ref().unwrap()), "sin cambios no se rehace");
    c.refresh_own(true, true);
    assert!(c.own.as_ref().unwrap().slim);
    c.refresh_own(false, true);
    assert!(c.own.is_none(), "desactivada");
    let mut broken = Client { source: Source::Failed("x".into(), "y".into()), ..Client::default() };
    broken.refresh_own(true, false);
    assert!(broken.own.is_none());
}

#[test]
fn uploads_go_once_per_change_and_again_after_leaving() {
    let mut c = loaded_client();
    c.refresh_own(true, false);
    let first = c.pending_upload().expect("primera vez");
    c.sent = Some(first);
    assert_eq!(c.pending_upload(), None);
    c.refresh_own(true, true);
    let slim = c.pending_upload().expect("cambio de modelo");
    assert_ne!(slim, first);
    c.sent = Some(slim);
    c.refresh_own(false, true);
    assert_eq!(c.pending_upload(), Some(None), "desactivar avisa al servidor");
    c.sent = Some(None);
    c.leave_world();
    assert_eq!(c.pending_upload(), Some(None), "en otro mundo se vuelve a enviar");
}

#[test]
fn the_local_player_uses_the_own_skin_and_others_theirs() {
    let mut c = loaded_client();
    c.refresh_own(true, true);
    let other = Skin::new(vec![9; SKIN_BYTES], false);
    c.others.insert(2, other.clone());
    assert!(c.skin_for(1, true).unwrap().slim);
    assert_eq!(c.skin_for(2, false), Some(other));
    assert_eq!(c.skin_for(3, false), None);
    c.leave_world();
    assert_eq!(c.skin_for(2, false), None, "se olvidan al salir");
}

#[test]
fn atlas_locations_change_with_the_pixels() {
    let a = Skin::new(vec![1; SKIN_BYTES], false);
    let b = Skin::new(vec![2; SKIN_BYTES], false);
    assert_ne!(a.location(5), b.location(5));
    assert_ne!(a.location(5), a.location(6));
    assert!(a.location(5).starts_with("custom_skin/"));
}

// ---- Red ---------------------------------------------------------------------------------

#[test]
fn messages_round_trip() {
    let upload = Upload { pixels: Some(Pixels((0..SKIN_BYTES).map(|i| i as u8).collect())), slim: true };
    let body = encode_payload(&upload, 1 << 20).unwrap();
    assert!(body.len() < 32767, "cabe en un paquete al servidor: {}", body.len());
    assert_eq!(decode_payload::<Upload>(&body).unwrap(), upload);

    let uuid = 0x0123_4567_89ab_cdef_fedc_ba98_7654_3210_u128;
    let msg = PlayerSkin::new(uuid, None, false);
    assert_eq!(msg.uuid(), uuid);
    let body = encode_payload(&msg, 1 << 20).unwrap();
    let back = decode_payload::<PlayerSkin>(&body).unwrap();
    assert_eq!(back.uuid(), uuid);
    assert_eq!(back, msg);
}

#[test]
fn pixels_of_the_wrong_size_are_refused() {
    let short = Upload { pixels: Some(Pixels(vec![0; 10])), slim: false };
    let body = encode_payload(&short, 1 << 20).unwrap();
    assert_eq!(decode_payload::<Upload>(&body), Err(PayloadDecodeError::InvalidValue));
}

#[test]
fn every_setting_is_one_the_game_takes() {
    for setting in settings() {
        setting.check().unwrap();
    }
}

#[test]
fn every_setting_label_is_translated() {
    for lang in [
        include_str!("../../assets/custom_skin/lang/es_es.json"),
        include_str!("../../assets/custom_skin/lang/en_us.json"),
    ] {
        for key in [
            "custom_skin.setting.enabled",
            "custom_skin.setting.enabled.tooltip",
            "custom_skin.setting.model",
            "custom_skin.setting.model.tooltip",
            "custom_skin.setting.model.classic",
            "custom_skin.setting.model.slim",
        ] {
            assert!(lang.contains(&format!("\"{key}\"")), "falta {key}");
        }
    }
}
