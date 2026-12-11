//! Formatting and parsing of lengths and angles in AutoCAD's unit systems
//! (LUNITS/LUPREC and AUNITS/AUPREC).

use std::f64::consts::PI;

/// Linear unit formats (LUNITS / DIMLUNIT values).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinearUnits {
    Scientific = 1,
    Decimal = 2,
    Engineering = 3,
    Architectural = 4,
    Fractional = 5,
}

impl LinearUnits {
    pub fn from_code(c: u8) -> LinearUnits {
        match c {
            1 => LinearUnits::Scientific,
            3 => LinearUnits::Engineering,
            4 => LinearUnits::Architectural,
            5 => LinearUnits::Fractional,
            _ => LinearUnits::Decimal,
        }
    }
}

/// Angle formats (AUNITS / DIMAUNIT values).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngleUnits {
    Degrees = 0,
    Dms = 1,
    Grads = 2,
    Radians = 3,
    Surveyor = 4,
}

impl AngleUnits {
    pub fn from_code(c: u8) -> AngleUnits {
        match c {
            1 => AngleUnits::Dms,
            2 => AngleUnits::Grads,
            3 => AngleUnits::Radians,
            4 => AngleUnits::Surveyor,
            _ => AngleUnits::Degrees,
        }
    }
}

/// Decimal string with `prec` places; `trim` drops trailing zeros (DIMZIN 8) and `sep` is the separator.
pub fn decimal(v: f64, prec: usize, trim: bool, sep: char) -> String {
    let mut s = format!("{:.*}", prec, v);
    if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == '.') {
        s.remove(0); // no "-0.00"
    }
    if trim && s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if sep != '.' {
        s = s.replace('.', &sep.to_string());
    }
    s
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Inches as a whole number and a reduced fraction with denominator 2^prec.
fn fraction(v: f64, prec: usize) -> (i64, u64, u64) {
    let den = 1u64 << prec.min(8);
    let total = (v * den as f64).round() as i64;
    let whole = total.div_euclid(den as i64);
    let num = total.rem_euclid(den as i64) as u64;
    if num == 0 {
        return (whole, 0, 1);
    }
    let g = gcd(num, den);
    (whole, num / g, den / g)
}

/// Format a length (in drawing units; inches for engineering/architectural) like AutoCAD.
pub fn format_length(v: f64, units: LinearUnits, prec: usize, trim: bool) -> String {
    let neg = v < 0.0;
    let a = v.abs();
    let body = match units {
        LinearUnits::Decimal => return decimal(v, prec, trim, '.'),
        LinearUnits::Scientific => {
            let s = format!("{:.*E}", prec, v);
            // Rust prints 1.5E2; AutoCAD prints 1.5000E+02.
            if let Some((m, e)) = s.split_once('E') {
                let ev: i32 = e.parse().unwrap_or(0);
                return format!("{m}E{}{:02}", if ev < 0 { '-' } else { '+' }, ev.abs());
            }
            return s;
        }
        LinearUnits::Engineering => {
            let feet = (a / 12.0).floor();
            let inches = a - feet * 12.0;
            let mut inch = decimal(inches, prec, trim, '.');
            let mut ft = feet;
            if inch.parse::<f64>().unwrap_or(0.0) >= 12.0 {
                ft += 1.0;
                inch = decimal(0.0, prec, trim, '.');
            }
            format!("{}'-{}\"", ft as i64, inch)
        }
        LinearUnits::Architectural => {
            let (whole, num, den) = fraction(a, prec);
            let feet = whole / 12;
            let inch = whole % 12;
            let frac = if num > 0 { format!("{inch} {num}/{den}") } else { format!("{inch}") };
            if feet > 0 { format!("{feet}'-{frac}\"") } else { format!("{frac}\"") }
        }
        LinearUnits::Fractional => {
            let (whole, num, den) = fraction(a, prec);
            if num == 0 {
                format!("{whole}")
            } else if whole == 0 {
                format!("{num}/{den}")
            } else {
                format!("{whole} {num}/{den}")
            }
        }
    };
    if neg && body.chars().any(|c| c.is_ascii_digit() && c != '0') { format!("-{body}") } else { body }
}

/// Format an angle given in radians.
pub fn format_angle(a: f64, units: AngleUnits, prec: usize, trim: bool) -> String {
    match units {
        AngleUnits::Degrees => format!("{}°", decimal(a.to_degrees(), prec, trim, '.')),
        AngleUnits::Grads => format!("{}g", decimal(a * 200.0 / PI, prec, trim, '.')),
        AngleUnits::Radians => format!("{}r", decimal(a, prec, trim, '.')),
        AngleUnits::Dms => {
            let deg = a.to_degrees();
            let neg = deg < 0.0;
            let mut total_sec = deg.abs() * 3600.0;
            // Precision: 0 → degrees, 1-2 → minutes, ≥3 → seconds (with decimals beyond 4).
            if prec == 0 {
                return format!("{}{}°", if neg { "-" } else { "" }, deg.abs().round() as i64);
            }
            if prec <= 2 {
                total_sec = (total_sec / 60.0).round() * 60.0;
                let d = (total_sec / 3600.0).floor();
                let m = ((total_sec - d * 3600.0) / 60.0).round();
                return format!("{}{}°{}'", if neg { "-" } else { "" }, d as i64, m as i64);
            }
            let sdec = prec.saturating_sub(4);
            let scale = 10f64.powi(sdec as i32);
            total_sec = (total_sec * scale).round() / scale;
            let d = (total_sec / 3600.0).floor();
            let m = ((total_sec - d * 3600.0) / 60.0).floor();
            let s = total_sec - d * 3600.0 - m * 60.0;
            format!("{}{}°{}'{}\"", if neg { "-" } else { "" }, d as i64, m as i64, decimal(s, sdec, trim, '.'))
        }
        AngleUnits::Surveyor => {
            // Bearing from north or south towards east or west.
            let deg = crate::math::norm_angle(a).to_degrees(); // 0 = east, CCW
            let az = (90.0 - deg).rem_euclid(360.0); // clockwise from north
            let (ns, ew, b) = if az <= 90.0 {
                ("N", "E", az)
            } else if az <= 180.0 {
                ("S", "E", 180.0 - az)
            } else if az <= 270.0 {
                ("S", "W", az - 180.0)
            } else {
                ("N", "W", 360.0 - az)
            };
            if b.abs() < 1e-9 {
                return ns.to_string();
            }
            if (b - 90.0).abs() < 1e-9 {
                return ew.to_string();
            }
            let dms = format_angle(b.to_radians(), AngleUnits::Dms, prec.max(1), trim);
            format!("{ns}{dms}{ew}")
        }
    }
}

/// Parse a length in any of the input forms AutoCAD accepts: `12.5`, `1.25E+01`,
/// `3'`, `3'6"`, `3'-6 1/2"`, `6-1/2"`, `1/4`, `2 3/8`.
pub fn parse_length(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(v) = t.parse::<f64>() {
        return Some(v);
    }
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r.trim()),
        None => (false, t),
    };
    let sign = if neg { -1.0 } else { 1.0 };
    // Feet part.
    let (feet, rest) = match t.split_once('\'') {
        Some((f, r)) => (f.trim().parse::<f64>().ok()?, r.trim().trim_start_matches('-').trim()),
        None => (0.0, t),
    };
    let rest = rest.trim_end_matches('"').trim();
    if rest.is_empty() {
        return Some(sign * feet * 12.0);
    }
    let inches = parse_inches(rest)?;
    Some(sign * (feet * 12.0 + inches))
}

fn parse_inches(s: &str) -> Option<f64> {
    if let Ok(v) = s.parse::<f64>() {
        return Some(v);
    }
    // "6-1/2", "6 1/2", "1/2"
    let s = s.replace('-', " ");
    let parts: Vec<&str> = s.split_whitespace().collect();
    let frac = |p: &str| -> Option<f64> {
        let (n, d) = p.split_once('/')?;
        let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
        if d == 0.0 { None } else { Some(n / d) }
    };
    match parts.as_slice() {
        [w, f] => Some(w.parse::<f64>().ok()? + frac(f)?),
        [f] => frac(f),
        _ => None,
    }
}

/// Parse an angle in degrees (default), or with suffix `r` radians, `g` grads,
/// `d`/`°`-minutes-seconds forms like `45d30'15"`, or surveyor bearings `N45d30'E`.
/// Returns radians.
pub fn parse_angle(s: &str) -> Option<f64> {
    let t = s.trim();
    if let Ok(v) = t.parse::<f64>() {
        return Some(v.to_radians());
    }
    let lower = t.to_ascii_lowercase();
    if let Some(r) = lower.strip_suffix('r') {
        return r.trim().parse::<f64>().ok();
    }
    if let Some(g) = lower.strip_suffix('g') {
        return g.trim().parse::<f64>().ok().map(|v| v * PI / 200.0);
    }
    let up = t.to_ascii_uppercase();
    if (up.starts_with('N') || up.starts_with('S')) && (up.ends_with('E') || up.ends_with('W')) && up.len() > 2 {
        let b = parse_dms(&up[1..up.len() - 1])?;
        let az = match (&up[..1], &up[up.len() - 1..]) {
            ("N", "E") => b,
            ("S", "E") => 180.0 - b,
            ("S", "W") => 180.0 + b,
            _ => 360.0 - b,
        };
        return Some(crate::math::norm_angle((90.0 - az).to_radians()));
    }
    parse_dms(t).map(f64::to_radians)
}

fn parse_dms(s: &str) -> Option<f64> {
    let s = s.replace('°', "d");
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r.to_string()),
        None => (false, s),
    };
    let (d, rest) = s.split_once(['d', 'D']).unwrap_or((&s, ""));
    let d: f64 = d.trim().parse().ok()?;
    let (m, rest) = match rest.split_once('\'') {
        Some((m, r)) => (m.trim().parse::<f64>().ok()?, r),
        None => (0.0, rest),
    };
    let sec = rest.trim().trim_end_matches('"');
    let sec: f64 = if sec.is_empty() { 0.0 } else { sec.parse().ok()? };
    let v = d + m / 60.0 + sec / 3600.0;
    Some(if neg { -v } else { v })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths() {
        assert_eq!(format_length(12.5, LinearUnits::Decimal, 2, false), "12.50");
        assert_eq!(format_length(12.5, LinearUnits::Decimal, 4, true), "12.5");
        assert_eq!(format_length(-0.0001, LinearUnits::Decimal, 2, false), "0.00");
        assert_eq!(format_length(1500.0, LinearUnits::Scientific, 4, false), "1.5000E+03");
        assert_eq!(format_length(78.5, LinearUnits::Architectural, 4, false), "6'-6 1/2\"");
        assert_eq!(format_length(6.25, LinearUnits::Architectural, 4, false), "6 1/4\"");
        assert_eq!(format_length(78.5, LinearUnits::Engineering, 2, false), "6'-6.50\"");
        assert_eq!(format_length(2.375, LinearUnits::Fractional, 3, false), "2 3/8");
        assert_eq!(format_length(0.5, LinearUnits::Fractional, 4, false), "1/2");
    }

    #[test]
    fn parse_lengths() {
        assert_eq!(parse_length("12.5"), Some(12.5));
        assert_eq!(parse_length("3'"), Some(36.0));
        assert_eq!(parse_length("3'6\""), Some(42.0));
        assert_eq!(parse_length("3'-6 1/2\""), Some(42.5));
        assert_eq!(parse_length("6-1/2\""), Some(6.5));
        assert_eq!(parse_length("1/4"), Some(0.25));
        assert_eq!(parse_length("-2 3/8"), Some(-2.375));
        for v in [0.0, 1.0, 13.75, 120.0625, 999.5] {
            let s = format_length(v, LinearUnits::Architectural, 4, false);
            assert!((parse_length(&s).unwrap() - v).abs() < 1e-9, "{s}");
        }
    }

    #[test]
    fn angles() {
        let a = 45.5f64.to_radians();
        assert_eq!(format_angle(a, AngleUnits::Degrees, 1, false), "45.5°");
        assert_eq!(format_angle(a, AngleUnits::Dms, 4, false), "45°30'0\"");
        assert_eq!(format_angle(PI / 2.0, AngleUnits::Grads, 0, false), "100g");
        assert_eq!(format_angle(PI / 2.0, AngleUnits::Surveyor, 4, false), "N");
        assert_eq!(format_angle(0.0, AngleUnits::Surveyor, 4, false), "E");
        assert_eq!(format_angle(45f64.to_radians(), AngleUnits::Surveyor, 4, false), "N45°0'0\"E");
        assert!((parse_angle("45d30'").unwrap() - a).abs() < 1e-12);
        assert!((parse_angle("1.5r").unwrap() - 1.5).abs() < 1e-12);
        assert!((parse_angle("100g").unwrap() - PI / 2.0).abs() < 1e-12);
        assert!((parse_angle("N45dE").unwrap() - PI / 4.0).abs() < 1e-12);
        assert!((parse_angle("S30dW").unwrap() - (240f64).to_radians()).abs() < 1e-12);
    }
}
