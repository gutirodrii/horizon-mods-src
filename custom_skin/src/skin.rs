//! La skin en sí: de un PNG a los 64×64 RGBA que guarda el hueco de skin del juego, y la
//! configuración (`config/custom_skin.toml`) que dice dónde está el PNG.

use crate::png;

/// Bytes de una skin lista para el juego: 64×64 píxeles RGBA.
pub const SKIN_BYTES: usize = 64 * 64 * 4;

/// Tamaño máximo del archivo PNG que leemos.
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Texto por defecto de `config/custom_skin.toml`.
pub const CONFIG_DEFAULT: &str = r#"# custom_skin: tu skin desde un PNG local.
#
# path: ruta al PNG de la skin (64x64, el antiguo 64x32, o HD cuadrada múltiplo de 64).
#       Ruta absoluta o relativa a la carpeta del juego. Vacío = sin skin personalizada.
#       Usa barras normales o comillas simples para rutas de Windows:
#         path = "C:/Users/yo/skins/mi_skin.png"
#         path = 'C:\Users\yo\skins\mi_skin.png'
#
# El modelo (clásico o slim) y el interruptor para activarla están en
# Opciones > Mods > custom_skin.
path = ""
"#;

/// Lee la clave `path` de la configuración. `Ok(None)` si no hay ruta (vacía o ausente).
pub fn parse_config_path(text: &str) -> Result<Option<String>, String> {
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "path" {
            continue;
        }
        let value = parse_string(value.trim())
            .map_err(|e| format!("config/custom_skin.toml, línea {}: {e}", n + 1))?;
        let value = value.trim().to_owned();
        return Ok((!value.is_empty()).then_some(value));
    }
    Ok(None)
}

/// Una cadena TOML entre comillas dobles (con escapes) o simples (literal). Somos tolerantes con
/// los escapes desconocidos para que `"C:\Users\..."` funcione tal cual.
fn parse_string(value: &str) -> Result<String, String> {
    let mut chars = value.chars();
    match chars.next() {
        Some('\'') => {
            let rest = chars.as_str();
            let end = rest.find('\'').ok_or("falta la comilla de cierre")?;
            check_tail(&rest[end + 1..])?;
            Ok(rest[..end].to_owned())
        }
        Some('"') => {
            let mut out = String::new();
            let mut escaped = false;
            while let Some(c) = chars.next() {
                if escaped {
                    match c {
                        '\\' => out.push('\\'),
                        '"' => out.push('"'),
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        other => {
                            out.push('\\');
                            out.push(other);
                        }
                    }
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    check_tail(chars.as_str())?;
                    return Ok(out);
                } else {
                    out.push(c);
                }
            }
            Err("falta la comilla de cierre".into())
        }
        _ => Err("la ruta debe ir entre comillas: path = \"C:/ruta/skin.png\"".into()),
    }
}

/// Tras el valor solo puede venir un comentario.
fn check_tail(tail: &str) -> Result<(), String> {
    let tail = tail.trim();
    if tail.is_empty() || tail.starts_with('#') {
        Ok(())
    } else {
        Err(format!("texto inesperado tras la ruta: {tail}"))
    }
}

/// Lee y prepara la skin del archivo `path`.
pub fn load_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("no se puede abrir: {e}"))?;
    if meta.len() > MAX_FILE_BYTES {
        return Err("el archivo es demasiado grande (más de 8 MiB)".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("no se puede leer: {e}"))?;
    from_png(&bytes)
}

/// Decodifica un PNG y lo deja como skin de 64×64.
pub fn from_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let image = png::decode(bytes)?;
    from_image(image.width, image.height, &image.rgba)
}

/// Lleva una imagen RGBA al formato de skin del juego: 64×64 y 64×32 como el juego
/// (`process_legacy_skin`), y las HD (128×128, 256×128…) reducidas a esos tamaños.
pub fn from_image(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let wide_ok = width >= 64 && width % 64 == 0;
    let (target_h, ok) = if width == height {
        (64, wide_ok)
    } else if width == height * 2 {
        (32, wide_ok)
    } else {
        (0, false)
    };
    if !ok {
        return Err(format!(
            "la skin mide {width}x{height}; debe ser 64x64, 64x32 o una HD cuadrada múltiplo de 64"
        ));
    }
    let small = if width == 64 { rgba.to_vec() } else { downscale(width, rgba, target_h) };
    Ok(process_legacy(target_h, &small))
}

/// Reducción por vecino más cercano (esquina superior izquierda de cada bloque), como el ejemplo
/// de skins HD de la documentación.
fn downscale(width: u32, rgba: &[u8], target_h: usize) -> Vec<u8> {
    let step = (width / 64) as usize;
    let mut out = vec![0u8; 64 * target_h * 4];
    for y in 0..target_h {
        for x in 0..64 {
            let s = ((y * step) * width as usize + x * step) * 4;
            out[(y * 64 + x) * 4..][..4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    out
}

/// `SkinTextureDownloader.processLegacySkin`, igual que el juego: amplía la 64×32 copiando
/// brazo y pierna derechos a los izquierdos, y quita la transparencia de las zonas de la base.
pub fn process_legacy(height: usize, rgba: &[u8]) -> Vec<u8> {
    let legacy = height == 32;
    let mut img = vec![0u8; SKIN_BYTES];
    let n = rgba.len().min(img.len());
    img[..n].copy_from_slice(&rgba[..n]);
    let at = |x: i32, y: i32| ((y * 64 + x) * 4) as usize;
    if legacy {
        let rects = [
            (4, 16, 16, 32, 4, 4),
            (8, 16, 16, 32, 4, 4),
            (0, 20, 24, 32, 4, 12),
            (4, 20, 16, 32, 4, 12),
            (8, 20, 8, 32, 4, 12),
            (12, 20, 16, 32, 4, 12),
            (44, 16, -8, 32, 4, 4),
            (48, 16, -8, 32, 4, 4),
            (40, 20, 0, 32, 4, 12),
            (44, 20, -8, 32, 4, 12),
            (48, 20, -16, 32, 4, 12),
            (52, 20, -8, 32, 4, 12),
        ];
        for (sx, sy, ox, oy, w, h) in rects {
            for y in 0..h {
                for x in 0..w {
                    let (s, d) = (at(sx + x, sy + y), at(sx + ox + w - 1 - x, sy + oy + y));
                    let p: [u8; 4] = img[s..s + 4].try_into().unwrap();
                    img[d..d + 4].copy_from_slice(&p);
                }
            }
        }
    }
    let no_alpha = |img: &mut Vec<u8>, x0: i32, y0: i32, x1: i32, y1: i32| {
        for x in x0..x1 {
            for y in y0..y1 {
                img[at(x, y) + 3] = 255;
            }
        }
    };
    no_alpha(&mut img, 0, 0, 32, 16);
    if legacy {
        // doNotchTransparencyHack: una capa de sombrero totalmente opaca se vacía.
        let opaque = (32..64).all(|x| (0..32).all(|y| img[at(x, y) + 3] >= 128));
        if opaque {
            for x in 32..64 {
                for y in 0..32 {
                    img[at(x, y) + 3] = 0;
                }
            }
        }
    }
    no_alpha(&mut img, 0, 16, 64, 32);
    no_alpha(&mut img, 16, 48, 48, 64);
    img
}

/// Huella FNV-1a de 64 bits de los píxeles: distingue versiones de una skin en el atlas.
pub fn fingerprint(rgba: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in rgba {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}
