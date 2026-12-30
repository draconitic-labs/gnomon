//! DXF group-code/value pairs: tokenizing ASCII and binary files, and writing ASCII.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct DxfError {
    pub msg: String,
    /// 1-based line of the group code (ASCII) or byte offset (binary).
    pub at: usize,
}

impl fmt::Display for DxfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DXF error at {}: {}", self.at, self.msg)
    }
}

impl std::error::Error for DxfError {}

/// One group: a code and its value as text (numbers from binary files are formatted exactly).
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub code: i32,
    pub value: String,
    pub at: usize,
}

impl Tag {
    pub fn f(&self) -> f64 {
        self.value.trim().parse().unwrap_or(0.0)
    }
    pub fn i(&self) -> i64 {
        let v = self.value.trim();
        v.parse::<i64>().unwrap_or_else(|_| v.parse::<f64>().map(|x| x as i64).unwrap_or(0))
    }
    pub fn s(&self) -> &str {
        &self.value
    }
    pub fn handle(&self) -> u64 {
        u64::from_str_radix(self.value.trim(), 16).unwrap_or(0)
    }
}

pub const BINARY_SENTINEL: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\x00";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Str,
    Double,
    I16,
    I32,
    I64,
    Bool,
    Binary,
}

fn kind(code: i32) -> Kind {
    match code {
        0..=9 | 100..=109 | 300..=309 | 320..=369 | 390..=399 | 410..=419 | 430..=439 | 470..=481 | 999 | 1000..=1003 | 1005..=1009 => Kind::Str,
        10..=59 | 110..=149 | 210..=239 | 460..=469 | 1010..=1059 => Kind::Double,
        60..=79 | 170..=179 | 270..=289 | 370..=389 | 400..=409 | 1060..=1070 => Kind::I16,
        90..=99 | 420..=429 | 440..=459 | 1071 => Kind::I32,
        160..=169 => Kind::I64,
        290..=299 => Kind::Bool,
        310..=319 | 1004 => Kind::Binary,
        _ => Kind::Str,
    }
}

/// Decode text from a DXF file: UTF-8 when valid, otherwise Windows-1252.
pub fn decode_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| cp1252(b)).collect(),
    }
}

fn cp1252(b: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC,
        0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
    ];
    if (0x80..0xA0).contains(&b) { char::from_u32(HIGH[(b - 0x80) as usize] as u32).unwrap_or('?') } else { b as char }
}

/// Replace `\U+XXXX` escapes (used by DXF before R2007 for characters outside the code page).
pub fn unescape_unicode(s: &str) -> String {
    if !s.contains("\\U+") && !s.contains("\\u+") {
        return s.to_string();
    }
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && i + 6 < c.len() && (c[i + 1] == 'U' || c[i + 1] == 'u') && c[i + 2] == '+' {
            let hex: String = c[i + 3..(i + 7).min(c.len())].iter().collect();
            if hex.len() == 4
                && let Ok(v) = u32::from_str_radix(&hex, 16)
                && let Some(ch) = char::from_u32(v)
            {
                out.push(ch);
                i += 7;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// Escape non-ASCII characters as `\U+XXXX` (for code-page DXF versions).
pub fn escape_unicode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if (ch as u32) < 0x80 {
            out.push(ch);
        } else if (ch as u32) <= 0xFFFF {
            out.push_str(&format!("\\U+{:04X}", ch as u32));
        } else {
            out.push('?');
        }
    }
    out
}

/// What a file that is not a DXF is instead, going by how it starts.
pub fn not_dxf(b: &[u8]) -> Option<&'static str> {
    let head: String = b.iter().take(400).map(|&c| c as char).collect();
    let t = head.trim_start_matches(['\u{ef}', '\u{bb}', '\u{bf}']).trim_start();
    let low = t.to_ascii_lowercase();
    Some(if b.is_empty() {
        "The file is empty. The download or copy didn't finish."
    } else if t.starts_with("AC10") && t.as_bytes().get(4..6).is_some_and(|c| c.iter().all(u8::is_ascii_digit)) {
        "This is a DWG file with a .dxf name. Open it in a CAD program and save it as DXF."
    } else if t.starts_with("%PDF") {
        "This is a PDF with a .dxf name."
    } else if b.starts_with(b"PK\x03\x04") {
        "This is a ZIP file. Unzip it and open the DXF inside."
    } else if low.starts_with("<!doctype html") || low.starts_with("<html") {
        "This is a web page saved with a .dxf name. The download link gave a page, not the file."
    } else if low.contains("<svg") {
        "This is an SVG drawing with a .dxf name."
    } else if t.starts_with("version https://git-lfs") {
        "This is a Git LFS pointer, not the drawing. Fetch the real file with git lfs pull."
    } else if low.starts_with("solid ") {
        "This is an STL model with a .dxf name."
    } else if t.starts_with("ISO-10303-21") {
        "This is a STEP model with a .dxf name."
    } else {
        return None;
    })
}

/// Split a file into tags. Detects binary DXF by its sentinel.
pub fn tokenize(bytes: &[u8]) -> Result<Vec<Tag>, DxfError> {
    tokenize_mending(bytes, &mut Vec::new())
}

/// Split a file into tags, getting back in step after damaged lines. Each place that had to be
/// mended is noted with its line number.
pub fn tokenize_mending(bytes: &[u8], mended: &mut Vec<(usize, String)>) -> Result<Vec<Tag>, DxfError> {
    if bytes.starts_with(BINARY_SENTINEL) {
        return tokenize_binary(bytes);
    }
    let text = decode_text(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    // Lines end in LF, CR LF, or (from Mac programs) a lone CR.
    let (cr, lf, both) = (text.matches('\r').count(), text.matches('\n').count(), text.matches("\r\n").count());
    let lines: Vec<&str> = if cr - both > lf { text.split('\r').map(|l| l.strip_prefix('\n').unwrap_or(l)).collect() } else { text.split('\n').map(|l| l.trim_end_matches('\r')).collect() };
    let mut out = Vec::with_capacity(lines.len() / 2);
    let mut i = 0;
    while i < lines.len() {
        let cl = lines[i].trim();
        let code = cl.parse::<i32>().ok().filter(|c| (-5..=1071).contains(c));
        let (Some(code), Some(v)) = (code, lines.get(i + 1)) else {
            if lines[i..].iter().all(|l| l.trim().is_empty()) {
                break;
            }
            // Out of step. A record starts with a 0 line and then a name in capitals; go on from the next one,
            // counting the line just read as a value, which may be that 0.
            let next = (i.saturating_sub(1)..lines.len().saturating_sub(1)).find(|&k| lines[k].trim() == "0" && is_record(lines[k + 1].trim()));
            let Some(k) = next.filter(|_| !out.is_empty() || i < 40) else {
                if out.len() < 4 {
                    let start: String = cl.chars().take(40).collect();
                    return Err(DxfError { msg: format!("This isn't a DXF file. It has {start:?} where the first code should be."), at: i + 1 });
                }
                mended.push((i + 1, format!("nothing readable after {cl:?}")));
                break;
            };
            if mended.len() < 200 {
                mended.push((
                    i + 1,
                    if cl.is_empty() {
                        "a blank line where a code belongs".into()
                    } else if code.is_some() {
                        "a code with no value".into()
                    } else {
                        format!("{cl:?} where a code belongs")
                    },
                ));
            }
            if k < i {
                // The value before this line was really the next code.
                out.pop();
            }
            i = k;
            continue;
        };
        let value = if kind(code) == Kind::Str { v.to_string() } else { v.trim().to_string() };
        let eof = code == 0 && value.trim() == "EOF";
        let value = if code == 0 { value.trim().to_string() } else { value };
        out.push(Tag { code, value, at: i + 1 });
        if eof {
            break;
        }
        i += 2;
    }
    Ok(out)
}

/// The name of a record: capitals, digits and underscores (LINE, 3DFACE, ACAD_TABLE).
fn is_record(s: &str) -> bool {
    s.len() >= 3 && s.bytes().any(|c| c.is_ascii_uppercase()) && s.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}

fn tokenize_binary(b: &[u8]) -> Result<Vec<Tag>, DxfError> {
    let mut i = BINARY_SENTINEL.len();
    // R12 binary files use one-byte group codes; later versions two bytes.
    let two_byte = b.len() > i + 1 && b[i] == 0 && b[i + 1] == 0;
    let err = |i: usize| DxfError { msg: "truncated binary DXF".into(), at: i };
    let mut out = Vec::new();
    while i < b.len() {
        let at = i;
        let code: i32 = if two_byte {
            if i + 2 > b.len() {
                return Err(err(i));
            }
            let c = u16::from_le_bytes([b[i], b[i + 1]]) as i32;
            i += 2;
            c
        } else {
            let c = b[i];
            i += 1;
            if c == 255 {
                if i + 2 > b.len() {
                    return Err(err(i));
                }
                let c = u16::from_le_bytes([b[i], b[i + 1]]) as i32;
                i += 2;
                c
            } else {
                c as i32
            }
        };
        let take = |i: &mut usize, n: usize| -> Result<&[u8], DxfError> {
            if *i + n > b.len() {
                return Err(err(*i));
            }
            let s = &b[*i..*i + n];
            *i += n;
            Ok(s)
        };
        let value = match kind(code) {
            Kind::Str => {
                let end = b[i..].iter().position(|&c| c == 0).ok_or_else(|| err(i))?;
                let s = decode_text(&b[i..i + end]);
                i += end + 1;
                s
            }
            Kind::Double => format!("{:?}", f64::from_le_bytes(take(&mut i, 8)?.try_into().unwrap())),
            Kind::I16 => i16::from_le_bytes(take(&mut i, 2)?.try_into().unwrap()).to_string(),
            Kind::I32 => i32::from_le_bytes(take(&mut i, 4)?.try_into().unwrap()).to_string(),
            Kind::I64 => i64::from_le_bytes(take(&mut i, 8)?.try_into().unwrap()).to_string(),
            Kind::Bool => take(&mut i, 1)?[0].to_string(),
            Kind::Binary => {
                let n = take(&mut i, 1)?[0] as usize;
                take(&mut i, n)?.iter().map(|x| format!("{x:02X}")).collect()
            }
        };
        let eof = code == 0 && value == "EOF";
        out.push(Tag { code, value, at });
        if eof {
            break;
        }
    }
    Ok(out)
}

/// ASCII DXF writer.
pub struct Writer {
    pub out: String,
    /// Escape non-ASCII text as \U+XXXX (DXF versions before R2007).
    pub escape: bool,
}

impl Writer {
    pub fn new(escape: bool) -> Writer {
        Writer { out: String::with_capacity(1 << 16), escape }
    }
    pub fn s(&mut self, code: i32, v: &str) {
        let v = if self.escape { escape_unicode(v) } else { v.to_string() };
        // Values may not contain line breaks.
        let v = v.replace(['\r', '\n'], " ");
        self.out.push_str(&format!("{code:>3}\n{v}\n"));
    }
    pub fn f(&mut self, code: i32, v: f64) {
        let v = if v == 0.0 || !v.is_finite() { 0.0 } else { v };
        // Shortest representation that round-trips exactly (exponent form for tiny or huge values).
        let s = format!("{v:?}");
        self.out.push_str(&format!("{code:>3}\n{s}\n"));
    }
    pub fn i(&mut self, code: i32, v: i64) {
        self.out.push_str(&format!("{code:>3}\n{v:>6}\n"));
    }
    pub fn h(&mut self, code: i32, v: u64) {
        self.out.push_str(&format!("{code:>3}\n{v:X}\n"));
    }
    pub fn p2(&mut self, code: i32, x: f64, y: f64) {
        self.f(code, x);
        self.f(code + 10, y);
    }
    pub fn p3(&mut self, code: i32, x: f64, y: f64, z: f64) {
        self.f(code, x);
        self.f(code + 10, y);
        self.f(code + 20, z);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn acis_cipher_round_trips() {
        let sat = "body $-1 -1 $-1 $1 $-1 $2 #\nAaZz_@^ 0.5e-3 {}|~!";
        for line in sat.lines() {
            let e = acis_encode(line);
            assert!(e.bytes().all(|b| (0x20..0x7F).contains(&b)), "{e:?}");
            assert_eq!(acis_decode(&e), line);
        }
        // Known values from AutoCAD files: "700" encodes as "hoo", "A" as "^ ".
        assert_eq!(acis_encode("700"), "hoo");
        assert_eq!(acis_encode("A"), "^ ");
    }

    use super::*;

    #[test]
    fn ascii_and_binary_agree() {
        let ascii = b"  0\nSECTION\n  2\nENTITIES\n  0\nLINE\n 10\n1.5\n 20\n-2\n 62\n     1\n  0\nENDSEC\n  0\nEOF\n";
        let a = tokenize(ascii).unwrap();
        let mut bin = BINARY_SENTINEL.to_vec();
        let put_s = |b: &mut Vec<u8>, c: u16, s: &str| {
            b.extend_from_slice(&c.to_le_bytes());
            b.extend_from_slice(s.as_bytes());
            b.push(0);
        };
        put_s(&mut bin, 0, "SECTION");
        put_s(&mut bin, 2, "ENTITIES");
        put_s(&mut bin, 0, "LINE");
        bin.extend_from_slice(&10u16.to_le_bytes());
        bin.extend_from_slice(&1.5f64.to_le_bytes());
        bin.extend_from_slice(&20u16.to_le_bytes());
        bin.extend_from_slice(&(-2.0f64).to_le_bytes());
        bin.extend_from_slice(&62u16.to_le_bytes());
        bin.extend_from_slice(&1i16.to_le_bytes());
        put_s(&mut bin, 0, "ENDSEC");
        put_s(&mut bin, 0, "EOF");
        let b = tokenize(&bin).unwrap();
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b.iter()) {
            assert_eq!(x.code, y.code);
            if x.code == 10 || x.code == 20 {
                assert_eq!(x.f(), y.f());
            } else {
                assert_eq!(x.i(), y.i(), "{x:?} {y:?}");
                assert_eq!(x.value.parse::<f64>().is_ok(), y.value.parse::<f64>().is_ok());
            }
        }
    }

    #[test]
    fn text_encoding() {
        assert_eq!(unescape_unicode("\\U+00D8 25 \\U+00B0"), "Ø 25 °");
        assert_eq!(escape_unicode("Ø25°"), "\\U+00D825\\U+00B0");
        assert_eq!(decode_text(b"caf\xe9 \x80"), "café €");
        let mut w = Writer::new(false);
        w.f(10, 0.1);
        w.f(20, 1e-20);
        w.f(30, -0.0);
        let t = tokenize(w.out.as_bytes()).unwrap();
        assert_eq!(t[0].f(), 0.1);
        assert_eq!(t[1].f(), 1e-20);
        assert_eq!(t[2].value, "0.0");
    }
}

/// The character substitution AutoCAD applies to ACIS SAT text stored in DXF R2000–R2010
/// `3DSOLID`, `BODY` and `REGION` entities: `A`–`^` are mirrored within that range (an `A`
/// becomes `^` followed by a space), `@` and `_` swap, a space stays, and every other ASCII
/// character is XORed with 0x5F.
pub fn acis_encode(line: &str) -> String {
    let mut s = String::with_capacity(line.len() + 8);
    for c in line.chars() {
        match c {
            ' ' => s.push(' '),
            '_' => s.push('@'),
            '@' => s.push('_'),
            'A'..='^' => {
                s.push((0x5E - (c as u8 - 0x41)) as char);
                if c == 'A' {
                    s.push(' ');
                }
            }
            c if c.is_ascii() => s.push((c as u8 ^ 0x5F) as char),
            c => s.push(c),
        }
    }
    s
}

/// Inverse of [`acis_encode`].
pub fn acis_decode(line: &str) -> String {
    let b = line.as_bytes();
    let mut s = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            0x20 => s.push(' '),
            0x40 => s.push('_'),
            0x5F => s.push('@'),
            0x41..=0x5E => {
                s.push((0x41 + (0x5E - c)) as char);
                if c == 0x5E {
                    i += 1;
                }
            }
            c if c < 0x80 => s.push((c ^ 0x5F) as char),
            _ => {}
        }
        i += 1;
    }
    s
}
