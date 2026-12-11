//! A small zlib/deflate compressor (LZ77 with hash chains, fixed Huffman codes),
//! used for PDF content streams.

const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn put(&mut self, v: u32, nbits: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += nbits;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }
    /// Huffman codes are defined most-significant bit first.
    fn code(&mut self, code: u32, len: u32) {
        let mut r = 0;
        for i in 0..len {
            r |= ((code >> i) & 1) << (len - 1 - i);
        }
        self.put(r, len);
    }
    fn flush(&mut self) {
        if self.n > 0 {
            self.out.push(self.acc as u8);
            self.acc = 0;
            self.n = 0;
        }
    }
}

fn lit(b: &mut Bits, sym: u32) {
    match sym {
        0..=143 => b.code(0x30 + sym, 8),
        144..=255 => b.code(0x190 + sym - 144, 9),
        256..=279 => b.code(sym - 256, 7),
        _ => b.code(0xC0 + sym - 280, 8),
    }
}

fn length(b: &mut Bits, len: usize) {
    let i = LEN_BASE.iter().rposition(|&x| x as usize <= len).unwrap();
    lit(b, 257 + i as u32);
    if LEN_EXTRA[i] > 0 {
        b.put((len - LEN_BASE[i] as usize) as u32, LEN_EXTRA[i] as u32);
    }
}

fn distance(b: &mut Bits, d: usize) {
    let i = DIST_BASE.iter().rposition(|&x| x as usize <= d).unwrap();
    b.code(i as u32, 5);
    if DIST_EXTRA[i] > 0 {
        b.put((d - DIST_BASE[i] as usize) as u32, DIST_EXTRA[i] as u32);
    }
}

fn adler32(data: &[u8]) -> u32 {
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

/// Compress into a zlib stream (RFC 1950 wrapper around one fixed-Huffman deflate block).
pub fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut b = Bits { out: vec![0x78, 0x01], acc: 0, n: 0 };
    b.put(1, 1); // final block
    b.put(1, 2); // fixed Huffman
    const WIN: usize = 32768;
    const HBITS: u32 = 15;
    let mut head = vec![usize::MAX; 1 << HBITS];
    let mut prev = vec![usize::MAX; data.len()];
    let hash = |i: usize| -> usize {
        let v = (data[i] as u32) << 16 | (data[i + 1] as u32) << 8 | data[i + 2] as u32;
        (v.wrapping_mul(2654435761) >> (32 - HBITS)) as usize
    };
    let mut i = 0;
    while i < data.len() {
        let mut best_len = 0;
        let mut best_dist = 0;
        if i + 2 < data.len() {
            let h = hash(i);
            let mut cand = head[h];
            let mut chain = 0;
            while cand != usize::MAX && i - cand <= WIN && chain < 64 {
                let max = (data.len() - i).min(258);
                let mut l = 0;
                while l < max && data[cand + l] == data[i + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = i - cand;
                    if l == max {
                        break;
                    }
                }
                cand = prev[cand];
                chain += 1;
            }
            prev[i] = head[h];
            head[h] = i;
        }
        if best_len >= 3 {
            length(&mut b, best_len);
            distance(&mut b, best_dist);
            // Index the skipped positions too.
            for k in i + 1..i + best_len {
                if k + 2 < data.len() {
                    let h = hash(k);
                    prev[k] = head[h];
                    head[h] = k;
                }
            }
            i += best_len;
        } else {
            lit(&mut b, data[i] as u32);
            i += 1;
        }
    }
    lit(&mut b, 256);
    b.flush();
    b.out.extend_from_slice(&adler32(data).to_be_bytes());
    b.out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A minimal inflater for fixed-Huffman blocks, to check the compressor in-crate.
    pub fn inflate_fixed(z: &[u8]) -> Vec<u8> {
        let data = &z[2..z.len() - 4];
        let mut pos = 0usize;
        let bit = |pos: &mut usize| -> u32 {
            let v = (data[*pos / 8] >> (*pos % 8)) & 1;
            *pos += 1;
            v as u32
        };
        let bits = |pos: &mut usize, n: u32| -> u32 {
            let mut v = 0;
            for i in 0..n {
                v |= bit(pos) << i;
            }
            v
        };
        let mut out: Vec<u8> = Vec::new();
        assert_eq!(bits(&mut pos, 1), 1);
        assert_eq!(bits(&mut pos, 2), 1);
        loop {
            // Read a fixed literal/length code.
            let mut code = 0u32;
            let mut len = 0;
            let sym = loop {
                code = (code << 1) | bit(&mut pos);
                len += 1;
                if len == 7 && code <= 0b0010111 {
                    break code + 256;
                }
                if len == 8 && (0x30..=0xBF).contains(&code) {
                    break code - 0x30;
                }
                if len == 8 && (0xC0..=0xC7).contains(&code) {
                    break code - 0xC0 + 280;
                }
                if len == 9 && (0x190..=0x1FF).contains(&code) {
                    break code - 0x190 + 144;
                }
            };
            if sym < 256 {
                out.push(sym as u8);
            } else if sym == 256 {
                break;
            } else {
                let i = (sym - 257) as usize;
                let l = LEN_BASE[i] as usize + bits(&mut pos, LEN_EXTRA[i] as u32) as usize;
                let mut dc = 0u32;
                for _ in 0..5 {
                    dc = (dc << 1) | bit(&mut pos);
                }
                let di = dc as usize;
                let d = DIST_BASE[di] as usize + bits(&mut pos, DIST_EXTRA[di] as u32) as usize;
                let start = out.len() - d;
                for k in 0..l {
                    out.push(out[start + k]);
                }
            }
        }
        assert_eq!(u32::from_be_bytes(z[z.len() - 4..].try_into().unwrap()), adler32(&out));
        out
    }

    #[test]
    fn round_trip() {
        let mut rng = crate::math::Rng::new(1);
        let mut text = String::new();
        for _ in 0..2000 {
            text.push_str(&format!("{:.3} {:.3} l\n", rng.range(0.0, 500.0), rng.range(0.0, 500.0)));
        }
        let data = text.as_bytes();
        let z = zlib_compress(data);
        assert!(z.len() < data.len() * 7 / 10, "{} vs {}", z.len(), data.len());
        assert_eq!(inflate_fixed(&z), data);
        let bin: Vec<u8> = (0..5000).map(|_| (rng.next_u64() & 0xff) as u8).collect();
        assert_eq!(inflate_fixed(&zlib_compress(&bin)), bin);
        assert_eq!(inflate_fixed(&zlib_compress(b"")), b"");
        let rep = vec![b'a'; 100_000];
        let zr = zlib_compress(&rep);
        assert!(zr.len() < 1000);
        assert_eq!(inflate_fixed(&zr), rep);
    }
}
