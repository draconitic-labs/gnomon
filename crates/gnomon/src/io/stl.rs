//! STL, the triangle-soup format of 3D printing and mesh exchange.
//!
//! Writing triangulates every face (holes included) and emits each triangle
//! with its face's outward normal. ASCII output keeps full `f64` precision;
//! binary STL stores `f32`. Reading accepts both forms (binary is recognised
//! by its exact length, `84 + 50 × count` bytes) and welds the triangles into
//! a [`Solid`] through [`Solid::from_mesh`]. The result keeps one face per
//! triangle; [`crate::solid::topo::simplify`] merges coplanar triangles back
//! into polygons.

use crate::math::{Vec3, v3};
use crate::solid::{Result, Solid, SolidError};
use std::fmt::Write;

/// Every triangle of the solid with its face's unit normal.
fn facets(s: &Solid) -> Vec<(Vec3, [Vec3; 3])> {
    let mut out = Vec::new();
    for fi in 0..s.faces.len() {
        let n = s.face_normal(fi);
        for t in s.face_triangles(fi) {
            out.push((n, t.map(|i| s.verts[i])));
        }
    }
    out
}

/// ASCII STL with the given solid name.
pub fn write_ascii(s: &Solid, name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_whitespace()).collect();
    let mut o = format!("solid {name}\n");
    for (n, t) in facets(s) {
        let _ = writeln!(o, "  facet normal {} {} {}", num(n.x), num(n.y), num(n.z));
        o.push_str("    outer loop\n");
        for p in t {
            let _ = writeln!(o, "      vertex {} {} {}", num(p.x), num(p.y), num(p.z));
        }
        o.push_str("    endloop\n  endfacet\n");
    }
    let _ = writeln!(o, "endsolid {name}");
    o
}

/// Shortest decimal that reads back to the same `f64`.
fn num(x: f64) -> String {
    format!("{:e}", x + 0.0)
}

/// Binary STL: an 80-byte header, the triangle count, then 50 bytes per
/// triangle (normal, three vertices as little-endian `f32`, a zero attribute).
pub fn write_binary(s: &Solid) -> Vec<u8> {
    let f = facets(s);
    let mut o = Vec::with_capacity(84 + 50 * f.len());
    let mut header = [b' '; 80];
    let tag = b"gnomon binary STL";
    header[..tag.len()].copy_from_slice(tag);
    o.extend_from_slice(&header);
    o.extend_from_slice(&(f.len() as u32).to_le_bytes());
    for (n, t) in f {
        for p in [n, t[0], t[1], t[2]] {
            for c in [p.x, p.y, p.z] {
                o.extend_from_slice(&(c as f32).to_le_bytes());
            }
        }
        o.extend_from_slice(&[0, 0]);
    }
    o
}

/// Read ASCII or binary STL into a welded solid.
pub fn read(data: &[u8]) -> Result<Solid> {
    let (verts, tris) = read_triangles(data)?;
    let polys = tris.into_iter().map(|t| t.to_vec()).collect();
    Ok(Solid::from_mesh(verts, polys))
}

/// The raw triangles of an STL file: corner positions and index triples into them.
pub fn read_triangles(data: &[u8]) -> Result<(Vec<Vec3>, Vec<[usize; 3]>)> {
    if data.len() >= 84 {
        let n = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        if n.checked_mul(50).and_then(|b| b.checked_add(84)) == Some(data.len()) {
            return Ok(read_binary(data, n));
        }
    }
    let text = std::str::from_utf8(data).map_err(|_| SolidError::Parse("STL is neither binary (length mismatch) nor UTF-8 text".into()))?;
    if !text.trim_start().starts_with("solid") {
        return Err(SolidError::Parse("STL is neither binary (length mismatch) nor ASCII (no 'solid')".into()));
    }
    read_ascii(text)
}

fn read_binary(data: &[u8], n: usize) -> (Vec<Vec3>, Vec<[usize; 3]>) {
    let f = |at: usize| f32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as f64;
    let mut verts = Vec::with_capacity(3 * n);
    let mut tris = Vec::with_capacity(n);
    for k in 0..n {
        let base = 84 + 50 * k + 12;
        for c in 0..3 {
            let at = base + 12 * c;
            verts.push(v3(f(at), f(at + 4), f(at + 8)));
        }
        tris.push([3 * k, 3 * k + 1, 3 * k + 2]);
    }
    (verts, tris)
}

fn read_ascii(text: &str) -> Result<(Vec<Vec3>, Vec<[usize; 3]>)> {
    let mut verts = Vec::new();
    let mut tokens = text.split_ascii_whitespace();
    while let Some(t) = tokens.next() {
        if t.eq_ignore_ascii_case("vertex") {
            let mut c = [0.0; 3];
            for x in &mut c {
                let tok = tokens.next().ok_or_else(|| SolidError::Parse("STL vertex with fewer than 3 coordinates".into()))?;
                *x = tok.parse().map_err(|_| SolidError::Parse(format!("bad STL coordinate '{tok}'")))?;
            }
            verts.push(v3(c[0], c[1], c[2]));
        }
    }
    if verts.len() % 3 != 0 {
        return Err(SolidError::Parse(format!("{} STL vertices is not a whole number of triangles", verts.len())));
    }
    let tris = (0..verts.len() / 3).map(|k| [3 * k, 3 * k + 1, 3 * k + 2]).collect();
    Ok((verts, tris))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::polyline::Polyline2;
    use crate::geom::region::Region;
    use crate::math::{approx, v2};
    use crate::solid::{extrude, topo};

    #[test]
    fn ascii_round_trip_is_exact() {
        let s = Solid::sphere(v3(0.1, 0.2, 0.3), 1.7, 24, 12).unwrap();
        let back = read(write_ascii(&s, "ball").as_bytes()).unwrap();
        let r = back.validate();
        assert!(r.is_valid(), "{r}");
        assert_eq!(back.verts.len(), s.verts.len());
        assert!(approx(back.volume(), s.volume(), 1e-14));
    }

    #[test]
    fn binary_round_trip_welds_and_merges() {
        let r = Region::from_loops(vec![Polyline2::rect(v2(0.0, 0.0), v2(4.0, 3.0)), Polyline2::rect(v2(1.0, 1.0), v2(2.0, 2.0))]);
        let s = extrude(&r, 2.0, 0.0, 1e-3).unwrap();
        let bytes = write_binary(&s);
        assert_eq!(bytes.len(), 84 + 50 * s.triangles().len());
        let back = read(&bytes).unwrap();
        assert!(back.validate().is_valid());
        assert_eq!(back.verts.len(), 16);
        assert!(approx(back.volume(), 22.0, 1e-6));
        let merged = topo::simplify(&back, 1e-6);
        assert_eq!(merged.faces.len(), 10);
        assert!(merged.validate().is_valid());
    }

    #[test]
    fn flipped_triangles_are_reoriented() {
        let s = Solid::box_(v3(0.0, 0.0, 0.0), v3(1.0, 2.0, 3.0)).unwrap();
        let mut text = write_ascii(&s, "b");
        // Swap two vertices of the first facet to flip it.
        let lines: Vec<&str> = text.lines().collect();
        let mut l2 = lines.clone();
        l2.swap(3, 4);
        text = l2.join("\n");
        let back = read(text.as_bytes()).unwrap();
        assert!(back.validate().is_valid());
        assert!(approx(back.volume(), 6.0, 1e-14));
    }

    #[test]
    fn rejects_garbage() {
        assert!(read(b"hello").is_err());
        assert!(read(b"solid x\n vertex 1 2\n").is_err());
    }
}
