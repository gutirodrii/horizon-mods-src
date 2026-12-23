//! Compresor pequeño (LZ77 por bytes, al estilo de LZ4) para los archivos de región. Las regiones son
//! planos de datos muy repetidos (biomas, alturas, agua) y así ocupan una fracción. Puro.

const MIN_MATCH: usize = 4;
const HASH_BITS: u32 = 15;
const MAX_OFFSET: usize = 0xFFFF;

fn hash(b: &[u8]) -> usize {
    (u32::from_le_bytes([b[0], b[1], b[2], b[3]]).wrapping_mul(2_654_435_761) >> (32 - HASH_BITS)) as usize
}

/// Longitud larga: bytes de 255 y un resto.
fn put_len(out: &mut Vec<u8>, mut n: usize) {
    while n >= 255 {
        out.push(255);
        n -= 255;
    }
    out.push(n as u8);
}

fn put_sequence(out: &mut Vec<u8>, literals: &[u8], found: Option<(usize, usize)>) {
    let lit = literals.len();
    let extra = found.map_or(0, |(_, len)| len - MIN_MATCH);
    out.push(((lit.min(15) as u8) << 4) | extra.min(15) as u8);
    if lit >= 15 {
        put_len(out, lit - 15);
    }
    out.extend_from_slice(literals);
    if let Some((offset, _)) = found {
        out.extend_from_slice(&(offset as u16).to_le_bytes());
        if extra >= 15 {
            put_len(out, extra - 15);
        }
    }
}

pub fn compress(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 3 + 16);
    let mut table = vec![0u32; 1 << HASH_BITS]; // posición + 1
    let (mut at, mut anchor) = (0usize, 0usize);
    while at + MIN_MATCH <= data.len() {
        let slot = &mut table[hash(&data[at..])];
        let candidate = *slot as usize;
        *slot = at as u32 + 1;
        if candidate > 0 {
            let from = candidate - 1;
            if at - from <= MAX_OFFSET && data[from..from + MIN_MATCH] == data[at..at + MIN_MATCH] {
                let len = MIN_MATCH + data[at + MIN_MATCH..].iter().zip(&data[from + MIN_MATCH..]).take_while(|(a, b)| a == b).count();
                put_sequence(&mut out, &data[anchor..at], Some((at - from, len)));
                at += len;
                anchor = at;
                continue;
            }
        }
        // Tras muchos bytes sin repetición se avanza más deprisa.
        at += 1 + ((at - anchor) >> 7);
    }
    put_sequence(&mut out, &data[anchor..], None);
    out
}

/// Deshace `compress`. `None` si los datos no cuadran con `len` bytes: nunca lee ni escribe fuera.
pub fn decompress(data: &[u8], len: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(len);
    let mut at = 0usize;
    let long = |at: &mut usize, base: usize| -> Option<usize> {
        let mut n = base;
        if base == 15 {
            loop {
                let b = *data.get(*at)?;
                *at += 1;
                n = n.checked_add(usize::from(b))?;
                if b != 255 {
                    break;
                }
            }
        }
        Some(n)
    };
    while at < data.len() {
        let token = data[at];
        at += 1;
        let lit = long(&mut at, usize::from(token >> 4))?;
        out.extend_from_slice(data.get(at..at.checked_add(lit)?)?);
        at += lit;
        if at == data.len() {
            break;
        }
        let offset = usize::from(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]));
        at += 2;
        let n = long(&mut at, usize::from(token & 15))? + MIN_MATCH;
        if offset == 0 || offset > out.len() || out.len() + n > len {
            return None;
        }
        let start = out.len() - offset;
        for i in 0..n {
            out.push(out[start + i]);
        }
    }
    (out.len() == len).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, spread: u32) -> Vec<u8> {
        let mut x = 0x1234_5678u32;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x % spread) as u8
            })
            .collect()
    }

    #[test]
    fn everything_comes_back_the_same() {
        for data in [vec![], vec![1], vec![7; 3], vec![9; 100_000], noise(70_000, 256), noise(70_000, 3), b"abcabcabcabcabcabcd".to_vec()] {
            assert_eq!(decompress(&compress(&data), data.len()).as_deref(), Some(&data[..]));
        }
        assert!(compress(&vec![9; 100_000]).len() < 600);
    }

    #[test]
    fn damaged_data_is_refused_without_panicking() {
        let data = noise(5000, 4);
        let packed = compress(&data);
        assert_eq!(decompress(&packed, data.len() + 1), None);
        for cut in 0..packed.len().min(400) {
            let _ = decompress(&packed[..cut], data.len());
            let mut bad = packed.clone();
            bad[cut] ^= 0x5A;
            let _ = decompress(&bad, data.len());
        }
    }
}
