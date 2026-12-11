//! Wavefront OBJ polygon meshes.
//!
//! Writing emits the shared vertex list (`v`) and one polygon (`f`) per face;
//! OBJ has no holes, so faces with holes are written as their triangles.
//! Reading takes `v` and `f` records (with `v/vt/vn` corner forms and negative
//! relative indices) and ignores everything else, then builds the solid with
//! [`Solid::from_mesh`].

use crate::math::{Vec3, v3};
use crate::solid::{Result, Solid, SolidError};
use std::fmt::Write;

/// OBJ text of the solid.
pub fn write(s: &Solid) -> String {
    let mut o = String::from("# gnomon\n");
    for p in &s.verts {
        let _ = writeln!(o, "v {} {} {}", p.x + 0.0, p.y + 0.0, p.z + 0.0);
    }
    for (fi, f) in s.faces.iter().enumerate() {
        let polys: Vec<Vec<usize>> = if f.loops.len() == 1 { vec![f.loops[0].clone()] } else { s.face_triangles(fi).into_iter().map(|t| t.to_vec()).collect() };
        for p in polys {
            o.push('f');
            for i in p {
                let _ = write!(o, " {}", i + 1);
            }
            o.push('\n');
        }
    }
    o
}

/// Read OBJ text into a solid.
pub fn read(text: &str) -> Result<Solid> {
    let (verts, polys) = read_polygons(text)?;
    Ok(Solid::from_mesh(verts, polys))
}

/// The raw vertices and polygons of OBJ text (zero-based indices).
pub fn read_polygons(text: &str) -> Result<(Vec<Vec3>, Vec<Vec<usize>>)> {
    let mut verts = Vec::new();
    let mut polys = Vec::new();
    let joined = text.replace("\\\r\n", " ").replace("\\\n", " ");
    for (ln, line) in joined.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("");
        let mut tok = line.split_ascii_whitespace();
        match tok.next() {
            Some("v") => {
                let mut c = [0.0; 3];
                for x in &mut c {
                    let t = tok.next().ok_or_else(|| err(ln, "vertex needs 3 coordinates"))?;
                    *x = t.parse().map_err(|_| err(ln, &format!("bad number '{t}'")))?;
                }
                verts.push(v3(c[0], c[1], c[2]));
            }
            Some("f") => {
                let mut p = Vec::new();
                for t in tok {
                    let first = t.split('/').next().unwrap_or("");
                    let i: i64 = first.parse().map_err(|_| err(ln, &format!("bad face index '{t}'")))?;
                    let n = verts.len() as i64;
                    let k = if i > 0 { i - 1 } else { n + i };
                    if i == 0 || k < 0 || k >= n {
                        return Err(err(ln, &format!("face index {i} out of range")));
                    }
                    p.push(k as usize);
                }
                if p.len() < 3 {
                    return Err(err(ln, "face with fewer than 3 corners"));
                }
                polys.push(p);
            }
            _ => {}
        }
    }
    Ok((verts, polys))
}

fn err(line: usize, msg: &str) -> SolidError {
    SolidError::Parse(format!("OBJ line {}: {msg}", line + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::polyline::Polyline2;
    use crate::geom::region::Region;
    use crate::math::{approx, v2};
    use crate::solid::extrude;

    #[test]
    fn round_trip_keeps_polygons() {
        let s = Solid::cylinder(v3(1.0, -2.0, 0.5), 0.75, 2.0, 20).unwrap();
        let back = read(&write(&s)).unwrap();
        assert!(back.validate().is_valid());
        assert_eq!(back.faces.len(), s.faces.len());
        let key = |p: &Vec3| (p.x.to_bits(), p.y.to_bits(), p.z.to_bits());
        let (mut a, mut b) = (s.verts.clone(), back.verts.clone());
        a.sort_by_key(key);
        b.sort_by_key(key);
        assert_eq!(a, b);
        assert!(approx(back.volume(), s.volume(), 1e-15));
    }

    #[test]
    fn faces_with_holes_are_triangulated() {
        let r = Region::from_loops(vec![Polyline2::rect(v2(0.0, 0.0), v2(4.0, 3.0)), Polyline2::rect(v2(1.0, 1.0), v2(2.0, 2.0))]);
        let s = extrude(&r, 2.0, 0.0, 1e-3).unwrap();
        let back = read(&write(&s)).unwrap();
        assert!(back.validate().is_valid());
        assert!(approx(back.volume(), 22.0, 1e-15));
    }

    #[test]
    fn corner_forms_and_relative_indices() {
        let text = "# tetra\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nvt 0 0\nvn 0 0 1\n\
                    f 1/1/1 3/1/1 2/1/1\nf -4//1 -3//1 -1//1\nf 2 3 \\\n 4\nf 1/1 4/1 3/1\n";
        let s = read(text).unwrap();
        let r = s.validate();
        assert!(r.is_valid(), "{r}");
        assert!(approx(s.volume(), 1.0 / 6.0, 1e-15));
        assert!(read("v 0 0 0\nf 1 2 3\n").is_err());
    }
}
