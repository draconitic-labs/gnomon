//! ACIS SAT 7.0 text, the solid format inside DXF `3DSOLID` entities.
//!
//! A SAT file is a three-line header followed by one record per line, each
//! ending in `#`, and an `End-of-ACIS-data` line. A record is its type, an
//! attribute pointer, an id (`-1`), and (for all topology and geometry types)
//! a pattern pointer, followed by its own fields. Pointers are `$n`, the index
//! of the record in the file, or `$-1`. The topology of a polyhedral solid is
//!
//! ```text
//! body -> lump (connected region) -> shell (closed surface) -> face -> loop -> coedge
//! coedge -> edge -> vertex -> point     face -> plane-surface     edge -> straight-curve
//! ```
//!
//! Each face is a `plane-surface` with forward sense, so the surface normal is
//! the outward normal; its loops run counter-clockwise (outer) and clockwise
//! (holes) seen from outside. Each manifold edge has two coedges, partners of
//! each other, running in opposite directions. Edges are parametrised by arc
//! length along a `straight-curve` from the start vertex. A shell enclosing a
//! void is placed in the lump of the shell around it. Numbers are written as
//! the shortest decimals that read back to the same `f64`.
//!
//! Reading accepts SAT of any version whose faces are planar with straight
//! edges: sequence numbers, attribute records, several bodies and a body
//! transform are handled; curved geometry is refused with an error.

use crate::math::{Vec3, v3};
use crate::solid::{Face, Result, Solid, SolidError, plane_frame};
use std::collections::HashMap;
use std::fmt::Write;

/// SAT 7.0 text of the solid as one body.
pub fn write(s: &Solid) -> String {
    // A web page has no clock to ask.
    let secs = if cfg!(target_arch = "wasm32") { 0 } else { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) };
    write_dated(s, &ctime(secs))
}

/// Number text: shortest round-trip decimal, exponent form only for extreme magnitudes.
fn num(x: f64) -> String {
    let x = x + 0.0;
    if x == 0.0 {
        "0".into()
    } else if (1e-5..1e15).contains(&x.abs()) {
        format!("{x}")
    } else {
        format!("{x:e}")
    }
}

fn ptr(i: Option<usize>) -> String {
    match i {
        Some(i) => format!("${i}"),
        None => "$-1".into(),
    }
}

/// Group the shells into lumps: each outward shell starts a lump; each void
/// shell joins the smallest outward shell around it.
fn lumps(s: &Solid) -> Vec<Vec<Vec<usize>>> {
    let shells = s.shells();
    let part = |fs: &[usize]| Solid { verts: s.verts.clone(), faces: fs.iter().map(|&f| s.faces[f].clone()).collect() };
    let vols: Vec<f64> = shells.iter().map(|fs| part(fs).volume()).collect();
    let outer: Vec<usize> = (0..shells.len()).filter(|&k| vols[k] >= 0.0).collect();
    let mut lumps: Vec<Vec<Vec<usize>>> = outer.iter().map(|&k| vec![shells[k].clone()]).collect();
    for k in (0..shells.len()).filter(|&k| vols[k] < 0.0) {
        let p = s.verts[s.faces[shells[k][0]].loops[0][0]];
        let host = (0..outer.len()).filter(|&j| part(&shells[outer[j]]).contains(p)).min_by(|&i, &j| vols[outer[i]].total_cmp(&vols[outer[j]]));
        match host {
            Some(j) => lumps[j].push(shells[k].clone()),
            None => lumps.push(vec![shells[k].clone()]),
        }
    }
    lumps
}

struct Coedge {
    lp: usize,
    next: usize,
    prev: usize,
    edge: usize,
    forward: bool,
}

/// SAT text with the given creation date in the header.
pub fn write_dated(s: &Solid, date: &str) -> String {
    let lumps = lumps(s);
    // Faces in output order, with their shell; shells with their lump.
    let mut faces: Vec<(usize, usize)> = Vec::new();
    let mut shells: Vec<(usize, usize, usize)> = Vec::new(); // lump, first face, face count
    for (li, lump) in lumps.iter().enumerate() {
        for sh in lump {
            shells.push((li, faces.len(), sh.len()));
            faces.extend(sh.iter().map(|&f| (f, shells.len() - 1)));
        }
    }
    // Loops, coedges, edges and vertices in order of first use.
    let mut loops: Vec<(usize, usize, bool)> = Vec::new(); // face position, first coedge, last loop of its face
    let mut cos: Vec<Coedge> = Vec::new();
    let mut edge_of: HashMap<(usize, usize), usize> = HashMap::new();
    let mut edges: Vec<((usize, usize), Vec<usize>)> = Vec::new();
    let mut vert_of: HashMap<usize, usize> = HashMap::new();
    let mut verts: Vec<(usize, usize)> = Vec::new(); // solid vertex, an edge
    for (fp, &(f, _)) in faces.iter().enumerate() {
        let nl = s.faces[f].loops.len();
        for (k, l) in s.faces[f].loops.iter().enumerate() {
            let lp = loops.len();
            let start = cos.len();
            loops.push((fp, start, k + 1 == nl));
            let n = l.len();
            for j in 0..n {
                let (a, b) = (l[j], l[(j + 1) % n]);
                let key = (a.min(b), a.max(b));
                let e = *edge_of.entry(key).or_insert_with(|| {
                    edges.push((key, Vec::new()));
                    edges.len() - 1
                });
                edges[e].1.push(cos.len());
                vert_of.entry(a).or_insert_with(|| {
                    verts.push((a, e));
                    verts.len() - 1
                });
                cos.push(Coedge { lp, next: start + (j + 1) % n, prev: start + (j + n - 1) % n, edge: e, forward: a < b });
            }
        }
    }
    let (nl, ns, nf) = (lumps.len(), shells.len(), faces.len());
    let lump0 = 1;
    let shell0 = lump0 + nl;
    let face0 = shell0 + ns;
    let surf0 = face0 + nf;
    let loop0 = surf0 + nf;
    let co0 = loop0 + loops.len();
    let edge0 = co0 + cos.len();
    let curve0 = edge0 + edges.len();
    let vert0 = curve0 + edges.len();
    let point0 = vert0 + verts.len();

    let mut o = String::new();
    o.push_str("700 0 1 0 \n");
    let product = "gnomon";
    let acis = "ACIS 32.0 NT";
    let _ = writeln!(o, "@{} {product} @{} {acis} @{} {date} ", product.len(), acis.len(), date.len());
    o.push_str("1 9.9999999999999995e-007 1e-010 \n");
    let _ = writeln!(o, "body $-1 -1 $-1 {} $-1 $-1 #", ptr((nl > 0).then_some(lump0)));
    let mut first_shell = vec![usize::MAX; nl];
    for (k, sh) in shells.iter().enumerate().rev() {
        first_shell[sh.0] = k;
    }
    for li in 0..nl {
        let next = (li + 1 < nl).then_some(lump0 + li + 1);
        let _ = writeln!(o, "lump $-1 -1 $-1 {} ${} $0 #", ptr(next), shell0 + first_shell[li]);
    }
    for (k, &(li, f0, _)) in shells.iter().enumerate() {
        let next = shells.get(k + 1).filter(|n| n.0 == li).map(|_| shell0 + k + 1);
        let _ = writeln!(o, "shell $-1 -1 $-1 {} $-1 ${} $-1 ${} #", ptr(next), face0 + f0, lump0 + li);
    }
    let mut first_loop = vec![0; nf];
    for (k, l) in loops.iter().enumerate().rev() {
        first_loop[l.0] = k;
    }
    for (fp, &(_, sh)) in faces.iter().enumerate() {
        let (_, f0, n) = shells[sh];
        let next = (fp + 1 < f0 + n).then_some(face0 + fp + 1);
        let _ = writeln!(o, "face $-1 -1 $-1 {} ${} ${} $-1 ${} forward single #", ptr(next), loop0 + first_loop[fp], shell0 + sh, surf0 + fp);
    }
    for &(f, _) in &faces {
        let n = s.face_normal(f);
        let (_, d) = s.face_plane(f);
        let outer = &s.faces[f].loops[0];
        let c = outer.iter().fold(Vec3::ZERO, |acc, &i| acc + s.verts[i]) / outer.len() as f64;
        let origin = c + n * (d - n.dot(c));
        let u = plane_frame(n).0;
        let _ = writeln!(
            o,
            "plane-surface $-1 -1 $-1 {} {} {} {} {} {} {} {} {} forward_v I I I I #",
            num(origin.x),
            num(origin.y),
            num(origin.z),
            num(n.x),
            num(n.y),
            num(n.z),
            num(u.x),
            num(u.y),
            num(u.z)
        );
    }
    for (k, &(fp, c0, last)) in loops.iter().enumerate() {
        let next = (!last).then_some(loop0 + k + 1);
        let _ = writeln!(o, "loop $-1 -1 $-1 {} ${} ${} #", ptr(next), co0 + c0, face0 + fp);
    }
    for (k, c) in cos.iter().enumerate() {
        let around = &edges[c.edge].1;
        let partner = if around.len() > 1 {
            let at = around.iter().position(|&x| x == k).unwrap_or(0);
            Some(co0 + around[(at + 1) % around.len()])
        } else {
            None
        };
        let sense = if c.forward { "forward" } else { "reversed" };
        let _ = writeln!(o, "coedge $-1 -1 $-1 ${} ${} {} ${} {sense} ${} $-1 #", co0 + c.next, co0 + c.prev, ptr(partner), edge0 + c.edge, loop0 + c.lp);
    }
    for (e, ((a, b), around)) in edges.iter().enumerate() {
        let len = s.verts[*a].dist(s.verts[*b]);
        let _ = writeln!(o, "edge $-1 -1 $-1 ${} 0 ${} {} ${} ${} forward @7 unknown #", vert0 + vert_of[a], vert0 + vert_of[b], num(len), co0 + around[0], curve0 + e);
    }
    for ((a, b), _) in &edges {
        let (p, q) = (s.verts[*a], s.verts[*b]);
        let d = if p == q { Vec3::X } else { (q - p).norm() };
        let _ = writeln!(o, "straight-curve $-1 -1 $-1 {} {} {} {} {} {} I I #", num(p.x), num(p.y), num(p.z), num(d.x), num(d.y), num(d.z));
    }
    for (k, &(_, e)) in verts.iter().enumerate() {
        let _ = writeln!(o, "vertex $-1 -1 $-1 ${} ${} #", edge0 + e, point0 + k);
    }
    for &(v, _) in &verts {
        let p = s.verts[v];
        let _ = writeln!(o, "point $-1 -1 $-1 {} {} {} #", num(p.x), num(p.y), num(p.z));
    }
    o.push_str("End-of-ACIS-data \n");
    o
}

/// `ctime`-style date ("Thu Dec 10 09:30:00 2026") of a Unix time, UTC.
fn ctime(secs: i64) -> String {
    let days = secs.div_euclid(86400);
    let t = secs.rem_euclid(86400);
    // Civil date from days since 1970-01-01 (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    const WD: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MO: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {} {:02} {:02}:{:02}:{:02} {}", WD[days.rem_euclid(7) as usize], MO[(month - 1) as usize], day, t / 3600, t / 60 % 60, t % 60, year)
}

/// A parsed record: its type and the fields after the attribute pointer, id and pattern pointer.
struct Rec {
    name: String,
    f: Vec<String>,
}

fn perr(msg: impl Into<String>) -> SolidError {
    SolidError::Parse(msg.into())
}

impl Rec {
    fn tok(&self, k: usize) -> Result<&str> {
        self.f.get(k).map(String::as_str).ok_or_else(|| perr(format!("{} record too short", self.name)))
    }
    fn ptr(&self, k: usize) -> Result<Option<usize>> {
        let t = self.tok(k)?;
        let n: i64 = t.strip_prefix('$').and_then(|x| x.parse().ok()).ok_or_else(|| perr(format!("{}: expected a pointer, got '{t}'", self.name)))?;
        Ok((n >= 0).then_some(n as usize))
    }
    fn num(&self, k: usize) -> Result<f64> {
        let t = self.tok(k)?;
        t.parse().map_err(|_| perr(format!("{}: expected a number, got '{t}'", self.name)))
    }
}

/// Split the record section into token lists, honouring `@n` counted strings.
fn tokenize(body: &str) -> Vec<Vec<String>> {
    let b = body.as_bytes();
    let mut recs = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'#' {
            recs.push(std::mem::take(&mut cur));
            i += 1;
        } else if c == b'@' && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            let mut j = i + 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let n: usize = body[i + 1..j].parse().unwrap_or(0);
            let s = (j + 1).min(b.len());
            let e = (s + n).min(b.len());
            cur.push(String::from_utf8_lossy(&b[s..e]).into_owned());
            i = e;
        } else {
            let s = i;
            while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'#' {
                i += 1;
            }
            cur.push(body[s..i].to_string());
        }
    }
    recs
}

/// Read SAT text: all bodies, lumps and shells become one solid.
pub fn read(text: &str) -> Result<Solid> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() < 3 {
        return Err(perr("SAT header needs three lines"));
    }
    let version: i64 = lines[0].split_whitespace().next().and_then(|t| t.parse().ok()).ok_or_else(|| perr("SAT header: no version number"))?;
    let mut body = String::new();
    for l in &lines[3..] {
        let t = l.trim_start();
        if t.starts_with("End-of-ACIS-data") || t.starts_with("End-of-ASM-data") || t.starts_with("Begin-of-ACIS-History-Data") {
            break;
        }
        body.push_str(l);
        body.push('\n');
    }
    let recs: Vec<Rec> = tokenize(&body)
        .into_iter()
        .filter(|r| !r.is_empty())
        .map(|mut r| {
            if r[0].starts_with('-') && r[0][1..].bytes().all(|c| c.is_ascii_digit()) {
                r.remove(0);
            }
            let name = r.first().cloned().unwrap_or_default();
            let skip = 2 + usize::from(version >= 700) + usize::from(version >= 700 && name != "transform");
            Rec { f: r.into_iter().skip(skip).collect(), name }
        })
        .collect();
    let get = |i: usize, want: &str| -> Result<&Rec> {
        let r = recs.get(i).ok_or_else(|| perr(format!("pointer ${i} past the last record")))?;
        if r.name == want || r.name.ends_with(&format!("-{want}")) { Ok(r) } else { Err(perr(format!("${i} is a {}, expected a {want}", r.name))) }
    };
    let mut verts: Vec<Vec3> = Vec::new();
    let mut vert_of: HashMap<usize, usize> = HashMap::new();
    let mut faces: Vec<Face> = Vec::new();
    let limit = recs.len() + 1;
    for (bi, b) in recs.iter().enumerate().filter(|(_, r)| r.name == "body") {
        let xf = match b.ptr(2)? {
            Some(t) => {
                let t = get(t, "transform")?;
                let m: Vec<f64> = (0..13).map(|k| t.num(k)).collect::<Result<_>>()?;
                Some(m)
            }
            None => None,
        };
        let place = |p: Vec3| match &xf {
            // Row-vector convention: p' = (p · R) · scale + t.
            Some(m) => v3(p.x * m[0] + p.y * m[3] + p.z * m[6], p.x * m[1] + p.y * m[4] + p.z * m[7], p.x * m[2] + p.y * m[5] + p.z * m[8]) * m[12] + v3(m[9], m[10], m[11]),
            None => p,
        };
        let mut lump = b.ptr(0)?;
        let mut guard = 0;
        while let Some(li) = lump {
            let l = get(li, "lump")?;
            let mut shell = l.ptr(1)?;
            while let Some(si) = shell {
                let sh = get(si, "shell")?;
                if sh.ptr(2)?.is_none() && sh.ptr(1)?.is_some() {
                    return Err(perr("shells with subshells are not supported"));
                }
                let mut face = sh.ptr(2)?;
                while let Some(fi) = face {
                    let f = get(fi, "face")?;
                    let surf = f.ptr(4)?.ok_or_else(|| perr(format!("face ${fi} has no surface")))?;
                    let sname = &recs.get(surf).ok_or_else(|| perr("surface pointer out of range"))?.name;
                    if sname != "plane-surface" {
                        return Err(perr(format!("face ${fi} lies on a {sname}; only planar faces can be read")));
                    }
                    let mut loops = Vec::new();
                    let mut lp = f.ptr(1)?;
                    while let Some(lpi) = lp {
                        let l = get(lpi, "loop")?;
                        let c0 = l.ptr(1)?.ok_or_else(|| perr(format!("loop ${lpi} has no coedge")))?;
                        let mut poly = Vec::new();
                        let mut c = c0;
                        loop {
                            let co = get(c, "coedge")?;
                            let ei = co.ptr(3)?.ok_or_else(|| perr(format!("coedge ${c} has no edge")))?;
                            let e = get(ei, "edge")?;
                            let tol = usize::from(version >= 500);
                            let curve = e.ptr(3 + 2 * tol)?;
                            if let Some(ci) = curve {
                                let cname = &recs.get(ci).ok_or_else(|| perr("curve pointer out of range"))?.name;
                                if cname != "straight-curve" {
                                    return Err(perr(format!("edge ${ei} is a {cname}; only straight edges can be read")));
                                }
                            }
                            let vi = if co.tok(4)? == "forward" { e.ptr(0)? } else { e.ptr(1 + tol)? };
                            let vi = vi.ok_or_else(|| perr(format!("edge ${ei} lacks a vertex")))?;
                            let id = match vert_of.get(&vi) {
                                Some(&id) => id,
                                None => {
                                    let pi = get(vi, "vertex")?.ptr(1)?.ok_or_else(|| perr(format!("vertex ${vi} has no point")))?;
                                    let p = get(pi, "point")?;
                                    verts.push(place(v3(p.num(0)?, p.num(1)?, p.num(2)?)));
                                    vert_of.insert(vi, verts.len() - 1);
                                    verts.len() - 1
                                }
                            };
                            poly.push(id);
                            c = co.ptr(0)?.ok_or_else(|| perr(format!("coedge ${c} has no successor")))?;
                            if c == c0 {
                                break;
                            }
                            if poly.len() > limit {
                                return Err(perr(format!("loop ${lpi} does not close")));
                            }
                        }
                        loops.push(poly);
                        lp = l.ptr(0)?;
                        guard += 1;
                        if guard > limit {
                            return Err(perr("cyclic loop list"));
                        }
                    }
                    // The outer loop is the one with the largest area.
                    let area = |l: &Vec<usize>| crate::solid::newell(l.iter().map(|&i| verts[i])).len();
                    if let Some(k) = (0..loops.len()).max_by(|&i, &j| area(&loops[i]).total_cmp(&area(&loops[j]))) {
                        loops.swap(0, k);
                        faces.push(Face { loops });
                    }
                    face = f.ptr(0)?;
                    guard += 1;
                    if guard > limit {
                        return Err(perr("cyclic face list"));
                    }
                }
                shell = sh.ptr(0)?;
                guard += 1;
                if guard > limit {
                    return Err(perr("cyclic shell list"));
                }
            }
            lump = l.ptr(0)?;
            guard += 1;
            if guard > limit {
                return Err(perr(format!("cyclic lump list in body ${bi}")));
            }
        }
    }
    Ok(Solid::from_faces(verts, faces))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::polyline::Polyline2;
    use crate::geom::region::Region;
    use crate::math::{Xform3, approx, v2};
    use crate::solid::extrude;

    fn count(text: &str, kind: &str) -> usize {
        text.lines().filter(|l| l.split(' ').next() == Some(kind)).count()
    }

    #[test]
    fn box_records() {
        let s = Solid::box_(v3(0.0, 0.0, 0.0), v3(1.0, 2.0, 3.0)).unwrap();
        let t = write_dated(&s, "Thu Dec 10 00:00:00 2026");
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines[0], "700 0 1 0 ");
        assert_eq!(lines[1], "@6 gnomon @12 ACIS 32.0 NT @24 Thu Dec 10 00:00:00 2026 ");
        assert_eq!(*lines.last().unwrap(), "End-of-ACIS-data ");
        for (k, n) in [("body", 1), ("lump", 1), ("shell", 1), ("face", 6), ("plane-surface", 6), ("loop", 6), ("coedge", 24), ("edge", 12), ("straight-curve", 12), ("vertex", 8), ("point", 8)] {
            assert_eq!(count(&t, k), n, "{k}");
        }
        assert!(lines[3..lines.len() - 1].iter().all(|l| l.ends_with(" #")));
        let back = read(&t).unwrap();
        assert!(back.validate().is_valid());
        assert_eq!(back.faces.len(), 6);
        assert!(approx(back.volume(), 6.0, 1e-15));
    }

    #[test]
    fn holes_voids_and_lumps_round_trip() {
        let r = Region::from_loops(vec![Polyline2::rect(v2(0.0, 0.0), v2(4.0, 3.0)), Polyline2::rect(v2(1.0, 1.0), v2(2.0, 2.0))]);
        let holed = extrude(&r, 2.0, 0.0, 1e-3).unwrap();
        let ball = Solid::sphere(v3(10.0, 0.0, 0.0), 2.0, 16, 8).unwrap();
        let void = Solid::sphere(v3(10.0, 0.0, 0.0), 1.0, 12, 6).unwrap().reversed();
        let s = Solid::merge_disjoint(&[holed, ball, void]);
        assert!(s.validate().is_valid());
        let t = write(&s);
        assert_eq!(count(&t, "lump"), 2);
        assert_eq!(count(&t, "shell"), 3);
        let back = read(&t).unwrap();
        let r = back.validate();
        assert!(r.is_valid(), "{r}");
        assert_eq!(r.shells, 3);
        assert_eq!(back.faces.len(), s.faces.len());
        assert_eq!(back.faces.iter().filter(|f| f.loops.len() == 2).count(), 2);
        assert!(approx(back.volume(), s.volume(), 1e-14));
    }

    #[test]
    fn full_precision_and_foreign_conventions() {
        let s = Solid::cylinder(v3(0.1, 0.2, 0.3), 1.0 / 3.0, 2.0f64.sqrt(), 17).unwrap().transform(&Xform3::rotate(v3(1.0, 2.0, 3.0), 0.7));
        let t = write(&s);
        let back = read(&t).unwrap();
        let mut a = s.verts.clone();
        let mut b = back.verts.clone();
        let key = |p: &Vec3| (p.x.to_bits(), p.y.to_bits(), p.z.to_bits());
        a.sort_by_key(key);
        b.sort_by_key(key);
        assert_eq!(a, b);
        // Sequence numbers, an attribute record and a body transform (translate by (1, 2, 3)).
        let mut out = String::new();
        let mut n = 0;
        for (k, l) in t.lines().enumerate() {
            if k < 3 || l.starts_with("End") {
                out.push_str(l);
            } else {
                out.push_str(&format!("-{n} {l}"));
                n += 1;
            }
            out.push('\n');
        }
        let xf = format!("-{n} transform $-1 -1 1 0 0 0 1 0 0 0 1 1 2 3 1 no_rotate no_reflect no_shear #\n");
        let out = out.replacen("body $-1 -1 $-1 $1 $-1 $-1 #", &format!("body $-1 -1 $-1 $1 $-1 ${n} #"), 1).replace("End-of-ACIS-data", &format!("{xf}End-of-ACIS-data"));
        let moved = read(&out).unwrap();
        assert!(approx(moved.volume(), s.volume(), 1e-14));
        assert!(moved.mass_props().centroid.approx_eq(s.mass_props().centroid + v3(1.0, 2.0, 3.0), 1e-12));
    }

    #[test]
    fn curved_geometry_is_refused() {
        let s = Solid::box_(v3(0.0, 0.0, 0.0), v3(1.0, 1.0, 1.0)).unwrap();
        let t = write(&s).replacen("plane-surface $-1 -1 $-1", "cone-surface $-1 -1 $-1", 1);
        assert!(read(&t).is_err());
        assert!(read("garbage").is_err());
    }

    #[test]
    fn dates() {
        assert_eq!(ctime(0), "Thu Jan 01 00:00:00 1970");
        assert_eq!(ctime(1_798_000_000), "Wed Dec 23 04:26:40 2026");
    }
}
