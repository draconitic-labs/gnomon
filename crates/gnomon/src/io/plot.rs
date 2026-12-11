//! Plot output: SVG and PDF sheets from rendered primitives (millimetre coordinates).

use super::deflate::zlib_compress;
use crate::math::*;
use crate::render::{Prim, Sheet};
use std::fmt::Write as _;

fn hex(rgb: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2)
}

fn num(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// An SVG document in millimetres (y up in the drawing, flipped for SVG).
pub fn to_svg(sheet: &Sheet, background: Option<(u8, u8, u8)>) -> String {
    let (w, h) = (sheet.size.x, sheet.size.y);
    let mut s = String::new();
    let _ = writeln!(s, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(s, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}mm\" height=\"{}mm\" viewBox=\"0 0 {} {}\">", num(w), num(h), num(w), num(h));
    let _ = writeln!(s, "<title>gnomon plot</title>");
    if let Some(bg) = background {
        let _ = writeln!(s, "<rect width=\"{}\" height=\"{}\" fill=\"{}\"/>", num(w), num(h), hex(bg));
    }
    let _ = writeln!(s, "<g transform=\"matrix(1 0 0 -1 0 {})\" stroke-linecap=\"round\" stroke-linejoin=\"round\" fill=\"none\">", num(h));
    for p in &sheet.prims {
        match p {
            Prim::Path { pts, closed, style, .. } => {
                let mut d = String::new();
                for (i, q) in pts.iter().enumerate() {
                    let _ = write!(d, "{}{} {}", if i == 0 { "M" } else { " L" }, num(q.x), num(q.y));
                }
                if *closed {
                    d.push_str(" Z");
                }
                let _ = writeln!(s, "<path d=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>", d, hex(style.rgb), num(style.width.max(0.05)));
            }
            Prim::Fill { loops, rgb, .. } => {
                let mut d = String::new();
                for l in loops {
                    for (i, q) in l.iter().enumerate() {
                        let _ = write!(d, "{}{} {}", if i == 0 { "M" } else { " L" }, num(q.x), num(q.y));
                    }
                    d.push_str(" Z ");
                }
                let _ = writeln!(s, "<path d=\"{}\" fill=\"{}\" fill-rule=\"evenodd\" stroke=\"none\"/>", d.trim_end(), hex(*rgb));
            }
        }
    }
    let _ = writeln!(s, "</g>\n</svg>");
    s
}

/// A PDF document with one page per sheet (pages sized to the sheets, content in millimetres).
pub fn to_pdf(sheets: &[Sheet], title: &str) -> Vec<u8> {
    let pt = 72.0 / 25.4;
    let mut objs: Vec<Vec<u8>> = Vec::new();
    // 1 catalog, 2 pages, 3 info, then (page, content) pairs.
    let n = sheets.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objs.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), n).into_bytes());
    let esc = |t: &str| t.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
    objs.push(format!("<< /Title ({}) /Producer (gnomon) /Creator (gnomon CAD) >>", esc(title)).into_bytes());
    for (i, sh) in sheets.iter().enumerate() {
        let (w, h) = (sh.size.x * pt, sh.size.y * pt);
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents {} 0 R /Resources << >> >>", num(w), num(h), 5 + 2 * i).into_bytes());
        let mut c = String::new();
        // Work in millimetres: scale the page once.
        // The millimetre-to-point scale in full: three decimals (2.835) would enlarge the sheet by 0.0125%.
        let _ = writeln!(c, "{pt:.9} 0 0 {pt:.9} 0 0 cm 1 J 1 j");
        let mut cur_stroke: Option<(u8, u8, u8)> = None;
        let mut cur_fill: Option<(u8, u8, u8)> = None;
        let mut cur_w: Option<f64> = None;
        let rgb = |c: (u8, u8, u8)| format!("{} {} {}", num(c.0 as f64 / 255.0), num(c.1 as f64 / 255.0), num(c.2 as f64 / 255.0));
        for p in &sh.prims {
            match p {
                Prim::Path { pts, closed, style, .. } => {
                    if cur_stroke != Some(style.rgb) {
                        let _ = writeln!(c, "{} RG", rgb(style.rgb));
                        cur_stroke = Some(style.rgb);
                    }
                    let w = style.width.max(0.05);
                    if cur_w != Some(w) {
                        let _ = writeln!(c, "{} w", num(w));
                        cur_w = Some(w);
                    }
                    for (k, q) in pts.iter().enumerate() {
                        let _ = write!(c, "{} {} {} ", num(q.x), num(q.y), if k == 0 { "m" } else { "l" });
                    }
                    let _ = writeln!(c, "{}", if *closed { "s" } else { "S" });
                }
                Prim::Fill { loops, rgb: col, .. } => {
                    if cur_fill != Some(*col) {
                        let _ = writeln!(c, "{} rg", rgb(*col));
                        cur_fill = Some(*col);
                    }
                    for l in loops {
                        for (k, q) in l.iter().enumerate() {
                            let _ = write!(c, "{} {} {} ", num(q.x), num(q.y), if k == 0 { "m" } else { "l" });
                        }
                        c.push_str("h ");
                    }
                    let _ = writeln!(c, "f*");
                }
            }
        }
        let z = zlib_compress(c.as_bytes());
        let mut o = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", z.len()).into_bytes();
        o.extend_from_slice(&z);
        o.extend_from_slice(b"\nendstream");
        objs.push(o);
    }
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{}\n%%EOF\n", objs.len() + 1, xref).as_bytes());
    out
}

/// Sheet of the given primitives fitted to their extents plus a margin (for quick previews).
pub fn fit_sheet(prims: Vec<Prim>, margin: f64) -> Sheet {
    let b = crate::render::prims_bbox(&prims);
    let shift = v2(margin, margin) - b.min;
    let x = Xform2::translate(shift);
    let prims = prims
        .into_iter()
        .map(|p| match p {
            Prim::Path { pts, closed, style, handle } => Prim::Path { pts: pts.into_iter().map(|q| x.apply(q)).collect(), closed, style, handle },
            Prim::Fill { loops, rgb, handle } => Prim::Fill { loops: loops.into_iter().map(|l| l.into_iter().map(|q| x.apply(q)).collect()).collect(), rgb, handle },
        })
        .collect();
    Sheet { size: v2(b.width() + 2.0 * margin, b.height() + 2.0 * margin), prims }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn pdf_structure() {
        let mut d = Drawing::new();
        d.add(Entity::circle(v2(0.0, 0.0), 10.0));
        d.add(Entity::text(Text::new(v2(-8.0, -3.0), 5.0, "PDF")));
        let sheet = crate::render::plot_model(&d, v2(297.0, 210.0), 10.0, None, None);
        let pdf = to_pdf(&[sheet], "test");
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.starts_with("%PDF-1.4"));
        assert!(s.contains("/MediaBox [0 0 841.89 595.276]"));
        // The xref offsets point at the objects (byte offsets: work on the raw bytes).
        let tail = String::from_utf8_lossy(&pdf[pdf.len() - 64..]).to_string();
        let xref_pos: usize = tail.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(pdf[xref_pos..].starts_with(b"xref"));
        let xref = String::from_utf8_lossy(&pdf[xref_pos..]).to_string();
        let table: Vec<&str> = xref.lines().skip(3).take(5).collect();
        for (i, line) in table.iter().enumerate() {
            let off: usize = line[..10].parse().unwrap();
            assert!(pdf[off..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "object {}", i + 1);
        }
        // The content stream inflates to drawing operators.
        let start = pdf.windows(7).position(|w| w == b"stream\n").unwrap() + 7;
        let end = pdf.windows(10).position(|w| w == b"\nendstream").unwrap();
        let content = super::super::deflate::tests::inflate_fixed(&pdf[start..end]);
        let text = String::from_utf8(content).unwrap();
        assert!(text.contains(" m ") && text.contains(" l ") && text.contains("RG"));
    }

    #[test]
    fn svg_basic() {
        let mut d = Drawing::new();
        d.add(Entity::line(v2(0.0, 0.0), v2(100.0, 50.0)));
        let sheet = crate::render::plot_model(&d, v2(210.0, 148.0), 5.0, Some(1.0), None);
        let svg = to_svg(&sheet, None);
        assert!(svg.contains("viewBox=\"0 0 210 148\""));
        assert!(svg.contains("<path d=\"M55 49 L155 99\""), "{svg}");
    }
}
