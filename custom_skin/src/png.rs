//! Decodificador PNG mínimo (sin dependencias): lo justo para leer skins.
//!
//! Admite todos los tipos de color de PNG (gris, RGB, paleta, gris+alfa, RGBA) con profundidades
//! de 1, 2, 4, 8 y 16 bits, transparencia `tRNS` y los cinco filtros. No admite PNG entrelazados
//! (Adam7): ningún editor de skins los guarda así por defecto.

/// Lado máximo que aceptamos: una skin HD llega a 1024; dejamos margen sin permitir imágenes absurdas.
pub const MAX_SIDE: u32 = 4096;

/// Imagen decodificada: `rgba` son `width * height * 4` bytes, fila a fila.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Decodifica un PNG completo a RGBA de 8 bits por canal.
pub fn decode(bytes: &[u8]) -> Result<Image, String> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 8 || bytes[..8] != SIGNATURE {
        return Err("no es un archivo PNG".into());
    }
    let mut header: Option<Header> = None;
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut trns: Option<Vec<u8>> = None;
    let mut idat = Vec::new();
    let mut pos = 8;
    let mut ended = false;
    while pos < bytes.len() {
        if bytes.len() - pos < 12 {
            return Err("PNG cortado".into());
        }
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = bytes[pos + 4..pos + 8].try_into().unwrap();
        let data_end = pos.checked_add(8 + len).filter(|&e| e + 4 <= bytes.len());
        let Some(data_end) = data_end else {
            return Err("PNG cortado".into());
        };
        let data = &bytes[pos + 8..data_end];
        let crc = u32::from_be_bytes(bytes[data_end..data_end + 4].try_into().unwrap());
        if crc32(&bytes[pos + 4..data_end]) != crc {
            return Err(format!("PNG dañado (CRC del bloque {})", String::from_utf8_lossy(&kind)));
        }
        pos = data_end + 4;
        match &kind {
            b"IHDR" => header = Some(Header::parse(data)?),
            b"PLTE" => {
                if data.len() % 3 != 0 || data.len() > 256 * 3 {
                    return Err("paleta PNG no válida".into());
                }
                palette = data.chunks(3).map(|c| [c[0], c[1], c[2], 255]).collect();
            }
            b"tRNS" => trns = Some(data.to_vec()),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => {
                ended = true;
                break;
            }
            // Bloques críticos desconocidos (mayúscula inicial) no se pueden ignorar.
            _ if kind[0].is_ascii_uppercase() => {
                return Err(format!("bloque PNG no admitido: {}", String::from_utf8_lossy(&kind)));
            }
            _ => {}
        }
    }
    let header = header.ok_or("al PNG le falta la cabecera IHDR")?;
    if !ended {
        return Err("PNG cortado (falta IEND)".into());
    }
    if header.color == 3 {
        if palette.is_empty() {
            return Err("PNG con paleta sin bloque PLTE".into());
        }
        if let Some(alpha) = &trns {
            for (entry, a) in palette.iter_mut().zip(alpha) {
                entry[3] = *a;
            }
        }
    }
    let stride = header.stride();
    let expected = (stride + 1) * header.height as usize;
    let mut raw = inflate_zlib(&idat, expected)?;
    if raw.len() != expected {
        return Err("los datos de imagen del PNG no tienen el tamaño esperado".into());
    }
    unfilter(&mut raw, stride, header.filter_bpp())?;
    Ok(Image {
        width: header.width,
        height: header.height,
        rgba: to_rgba(&header, &raw, stride, &palette, trns.as_deref()),
    })
}

struct Header {
    width: u32,
    height: u32,
    depth: u8,
    color: u8,
}

impl Header {
    fn parse(d: &[u8]) -> Result<Self, String> {
        if d.len() != 13 {
            return Err("cabecera PNG no válida".into());
        }
        let width = u32::from_be_bytes(d[0..4].try_into().unwrap());
        let height = u32::from_be_bytes(d[4..8].try_into().unwrap());
        let (depth, color) = (d[8], d[9]);
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(format!("tamaño de imagen no admitido: {width}x{height}"));
        }
        let ok = match color {
            0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
            3 => matches!(depth, 1 | 2 | 4 | 8),
            2 | 4 | 6 => matches!(depth, 8 | 16),
            _ => false,
        };
        if !ok {
            return Err(format!("formato PNG no válido (color {color}, {depth} bits)"));
        }
        if d[10] != 0 || d[11] != 0 {
            return Err("método de compresión o filtro PNG desconocido".into());
        }
        if d[12] != 0 {
            return Err("PNG entrelazado: vuelve a guardarlo sin entrelazado".into());
        }
        Ok(Self { width, height, depth, color })
    }

    fn channels(&self) -> usize {
        match self.color {
            0 | 3 => 1,
            4 => 2,
            2 => 3,
            _ => 4,
        }
    }

    /// Bytes de una fila sin el byte de filtro.
    fn stride(&self) -> usize {
        (self.width as usize * self.channels() * self.depth as usize).div_ceil(8)
    }

    /// Bytes por píxel completo para los filtros (mínimo 1).
    fn filter_bpp(&self) -> usize {
        (self.channels() * self.depth as usize).div_ceil(8)
    }
}

fn unfilter(raw: &mut [u8], stride: usize, bpp: usize) -> Result<(), String> {
    let row_len = stride + 1;
    let rows = raw.len() / row_len;
    for y in 0..rows {
        let (before, rest) = raw.split_at_mut(y * row_len);
        let prev: &[u8] = if y == 0 { &[] } else { &before[(y - 1) * row_len + 1..] };
        let filter = rest[0];
        let row = &mut rest[1..row_len];
        let up = |i: usize| if prev.is_empty() { 0 } else { prev[i] };
        match filter {
            0 => {}
            1 => {
                for i in bpp..stride {
                    row[i] = row[i].wrapping_add(row[i - bpp]);
                }
            }
            2 => {
                for i in 0..stride {
                    row[i] = row[i].wrapping_add(up(i));
                }
            }
            3 => {
                for i in 0..stride {
                    let left = if i >= bpp { row[i - bpp] as u16 } else { 0 };
                    row[i] = row[i].wrapping_add(((left + up(i) as u16) / 2) as u8);
                }
            }
            4 => {
                for i in 0..stride {
                    let a = if i >= bpp { row[i - bpp] } else { 0 };
                    let c = if i >= bpp { up(i - bpp) } else { 0 };
                    row[i] = row[i].wrapping_add(paeth(a, up(i), c));
                }
            }
            other => return Err(format!("filtro PNG desconocido: {other}")),
        }
    }
    Ok(())
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let (pa, pb, pc) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - c as i16).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn to_rgba(h: &Header, raw: &[u8], stride: usize, palette: &[[u8; 4]], trns: Option<&[u8]>) -> Vec<u8> {
    let (w, ht) = (h.width as usize, h.height as usize);
    let mut out = Vec::with_capacity(w * ht * 4);
    let depth = h.depth as usize;
    // Valor de una muestra (a su profundidad nativa) en la fila `row`, posición `i`.
    let sample = |row: &[u8], i: usize| -> u16 {
        match depth {
            16 => u16::from_be_bytes([row[i * 2], row[i * 2 + 1]]),
            8 => row[i] as u16,
            _ => {
                let bit = i * depth;
                let shift = 8 - depth - bit % 8;
                ((row[bit / 8] >> shift) & ((1u8 << depth) - 1)) as u16
            }
        }
    };
    // A 8 bits: los de 16 se quedan con el byte alto; los de menos de 8 se escalan.
    let to8 = |v: u16| -> u8 {
        match depth {
            16 => (v >> 8) as u8,
            8 => v as u8,
            _ => (v as u32 * 255 / ((1u32 << depth) - 1)) as u8,
        }
    };
    let trns16 = |i: usize| trns.filter(|t| t.len() >= i * 2 + 2).map(|t| u16::from_be_bytes([t[i * 2], t[i * 2 + 1]]));
    for y in 0..ht {
        let row = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..w {
            let px = match h.color {
                0 => {
                    let v = sample(row, x);
                    let a = if trns16(0) == Some(v) { 0 } else { 255 };
                    let g = to8(v);
                    [g, g, g, a]
                }
                2 => {
                    let (r, g, b) = (sample(row, x * 3), sample(row, x * 3 + 1), sample(row, x * 3 + 2));
                    let key = (trns16(0), trns16(1), trns16(2));
                    let a = if key == (Some(r), Some(g), Some(b)) { 0 } else { 255 };
                    [to8(r), to8(g), to8(b), a]
                }
                3 => palette.get(sample(row, x) as usize).copied().unwrap_or([0, 0, 0, 255]),
                4 => {
                    let g = to8(sample(row, x * 2));
                    [g, g, g, to8(sample(row, x * 2 + 1))]
                }
                _ => [
                    to8(sample(row, x * 4)),
                    to8(sample(row, x * 4 + 1)),
                    to8(sample(row, x * 4 + 2)),
                    to8(sample(row, x * 4 + 3)),
                ],
            };
            out.extend_from_slice(&px);
        }
    }
    out
}

/// CRC-32 de PNG/zlib (polinomio 0xEDB88320).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// Adler-32 de zlib.
pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

// ---------------------------------------------------------------------------------------------
// Inflate (RFC 1950/1951), al estilo de `puff` de zlib: sencillo y sin tablas grandes.
// ---------------------------------------------------------------------------------------------

/// Descomprime un flujo zlib sin pasar de `limit` bytes de salida.
pub fn inflate_zlib(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    if data.len() < 6 {
        return Err("datos comprimidos del PNG vacíos".into());
    }
    let (cmf, flg) = (data[0], data[1]);
    if cmf & 0x0F != 8 || (u16::from(cmf) << 8 | u16::from(flg)) % 31 != 0 || flg & 0x20 != 0 {
        return Err("cabecera zlib no válida".into());
    }
    let mut bits = Bits { data: &data[2..], pos: 0, bit: 0, nbits: 0 };
    let mut out = Vec::with_capacity(limit);
    loop {
        let last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => {
                bits.align();
                let len = bits.take(16)? as usize;
                let nlen = bits.take(16)? as usize;
                if len != !nlen & 0xFFFF {
                    return Err("bloque deflate sin comprimir dañado".into());
                }
                for _ in 0..len {
                    out.push(bits.take(8)? as u8);
                }
            }
            1 => {
                let (lit, dist) = fixed_tables();
                codes(&mut bits, &mut out, &lit, &dist, limit)?;
            }
            2 => {
                let (lit, dist) = dynamic_tables(&mut bits)?;
                codes(&mut bits, &mut out, &lit, &dist, limit)?;
            }
            _ => return Err("tipo de bloque deflate no válido".into()),
        }
        if out.len() > limit {
            return Err("los datos de imagen del PNG son más grandes de lo esperado".into());
        }
        if last {
            break;
        }
    }
    bits.align();
    let rest = &bits.data[bits.pos..];
    if rest.len() >= 4 {
        let adler = u32::from_be_bytes(rest[..4].try_into().unwrap());
        if adler != adler32(&out) {
            return Err("datos comprimidos del PNG dañados (Adler-32)".into());
        }
    }
    Ok(out)
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    nbits: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Result<u32, String> {
        while self.nbits < n {
            let byte = *self.data.get(self.pos).ok_or("datos comprimidos del PNG cortados")?;
            self.pos += 1;
            self.bit |= (byte as u32) << self.nbits;
            self.nbits += 8;
        }
        let v = self.bit & ((1u64 << n) - 1) as u32;
        self.bit >>= n;
        self.nbits -= n;
        Ok(v)
    }

    fn align(&mut self) {
        self.bit = 0;
        self.nbits = 0;
    }
}

/// Código de Huffman canónico: cuántos códigos hay de cada longitud y los símbolos en orden.
struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Self, String> {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[l as usize] += 1;
        }
        // Comprueba que el código no esté sobresuscrito (sí se admiten códigos incompletos).
        let mut left: i32 = 1;
        for &c in &count[1..] {
            left = left * 2 - c as i32;
            if left < 0 {
                return Err("código Huffman del PNG no válido".into());
            }
        }
        let mut offs = [0u16; 16];
        for len in 1..15 {
            offs[len + 1] = offs[len] + count[len];
        }
        let mut symbol = vec![0u16; lengths.len()];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbol[offs[l as usize] as usize] = sym as u16;
                offs[l as usize] += 1;
            }
        }
        count[0] = 0;
        Ok(Self { count, symbol })
    }

    fn decode(&self, bits: &mut Bits<'_>) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.take(1)? as i32;
            let count = self.count[len] as i32;
            if code - count < first {
                return Ok(self.symbol[(index + (code - first)) as usize]);
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err("código Huffman del PNG no válido".into())
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
    8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

fn codes(bits: &mut Bits<'_>, out: &mut Vec<u8>, lit: &Huffman, dist: &Huffman, limit: usize) -> Result<(), String> {
    loop {
        let sym = lit.decode(bits)? as usize;
        if sym < 256 {
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let i = sym - 257;
            if i >= 29 {
                return Err("longitud deflate no válida".into());
            }
            let len = LEN_BASE[i] as usize + bits.take(LEN_EXTRA[i] as u32)? as usize;
            let d = dist.decode(bits)? as usize;
            if d >= 30 {
                return Err("distancia deflate no válida".into());
            }
            let back = DIST_BASE[d] as usize + bits.take(DIST_EXTRA[d] as u32)? as usize;
            if back > out.len() {
                return Err("distancia deflate fuera de los datos".into());
            }
            let start = out.len() - back;
            for k in 0..len {
                let b = out[start + k];
                out.push(b);
            }
        }
        if out.len() > limit {
            return Err("los datos de imagen del PNG son más grandes de lo esperado".into());
        }
    }
}

fn fixed_tables() -> (Huffman, Huffman) {
    let mut lengths = [0u8; 288];
    lengths[..144].fill(8);
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);
    lengths[280..].fill(8);
    let lit = Huffman::new(&lengths).expect("tabla fija");
    let dist = Huffman::new(&[5u8; 30]).expect("tabla fija");
    (lit, dist)
}

fn dynamic_tables(bits: &mut Bits<'_>) -> Result<(Huffman, Huffman), String> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let nlen = bits.take(5)? as usize + 257;
    let ndist = bits.take(5)? as usize + 1;
    let ncode = bits.take(4)? as usize + 4;
    if nlen > 286 || ndist > 30 {
        return Err("tabla deflate dinámica no válida".into());
    }
    let mut code_lengths = [0u8; 19];
    for &i in &ORDER[..ncode] {
        code_lengths[i] = bits.take(3)? as u8;
    }
    let lencode = Huffman::new(&code_lengths)?;
    let mut lengths = vec![0u8; nlen + ndist];
    let mut i = 0;
    while i < nlen + ndist {
        let sym = lencode.decode(bits)?;
        let (value, repeat) = match sym {
            0..=15 => (sym as u8, 1),
            16 => {
                let prev = *lengths[..i].last().ok_or("tabla deflate dinámica no válida")?;
                (prev, 3 + bits.take(2)? as usize)
            }
            17 => (0, 3 + bits.take(3)? as usize),
            _ => (0, 11 + bits.take(7)? as usize),
        };
        if i + repeat > nlen + ndist {
            return Err("tabla deflate dinámica no válida".into());
        }
        lengths[i..i + repeat].fill(value);
        i += repeat;
    }
    if lengths[256] == 0 {
        return Err("tabla deflate sin código de fin de bloque".into());
    }
    Ok((Huffman::new(&lengths[..nlen])?, Huffman::new(&lengths[nlen..])?))
}
