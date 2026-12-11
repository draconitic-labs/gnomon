//! Solid modelling commands: primitives, extrude/revolve/sweep, booleans, slicing,
//! sections, 3D transforms, flat hidden-line views and mesh/solid exchange.

use super::*;
use crate::solid::{HiddenLines, Solid, View};
use std::collections::HashMap;
use std::f64::consts::TAU;

pub fn run(s: &mut Session, cmd: &str, inp: &mut Input) -> Result<bool, String> {
    match cmd {
        "BOX" => boxlike(s, inp, false)?,
        "WEDGE" | "WE" => boxlike(s, inp, true)?,
        "CYLINDER" | "CYL" => cylinder(s, inp)?,
        "CONE" => cone(s, inp)?,
        "SPHERE" => {
            let c = s.point3(inp, None)?;
            let r = radius(s, inp, c)?;
            let n = s.segments(r);
            add_solid(s, Solid::sphere(c, r, n, (n / 2).max(4)))?;
        }
        "TORUS" | "TOR" => {
            let c = s.point3(inp, None)?;
            let rm = radius(s, inp, c)?;
            let rt = radius(s, inp, c)?;
            add_solid(s, Solid::torus(c, rm, rt, s.segments(rm + rt), s.segments(rt)))?;
        }
        "PYRAMID" | "PYR" => pyramid(s, inp)?,
        "EXTRUDE" | "EXT" => extrude_cmd(s, inp)?,
        "REVOLVE" | "REV" => revolve_cmd(s, inp)?,
        "SWEEP" => sweep_cmd(s, inp)?,
        "UNION" | "UNI" => boolean(s, inp, Op::Union)?,
        "SUBTRACT" | "SU" => boolean(s, inp, Op::Subtract)?,
        "INTERSECT" | "IN" => boolean(s, inp, Op::Intersect)?,
        "SLICE" | "SL" => slice_cmd(s, inp)?,
        "SECTION" | "SEC" => section_cmd(s, inp)?,
        "3DMOVE" | "3M" => {
            let set = s.select(inp)?;
            let a = s.point3(inp, None)?;
            let b = s.point3(inp, Some(a))?;
            transform3(s, &set, &Xform3::translate(b - a), false);
        }
        "ROTATE3D" | "3DROTATE" | "3R" => rotate3d(s, inp)?,
        "MIRROR3D" | "3DMIRROR" => {
            let set = s.select(inp)?;
            let (o, n) = plane(s, inp)?;
            let t = s.need(inp, "erase source objects")?;
            transform3(s, &set, &Xform3::mirror_plane(o, n), keyword(&t, &["Yes"]).is_none());
        }
        "FLATSHOT" | "SOLVIEW" => flatshot(s, inp)?,
        "IMPORT" | "IMP" => import(s, inp)?,
        "STLOUT" => {
            let set = s.select(inp)?;
            let solid = merged(s, &set)?;
            // As in AutoCAD: binary (32-bit floats) unless No, then ASCII with every digit.
            let t = s.need(inp, "binary STL? [Yes/No]")?;
            let binary = keyword(&t, &["Yes", "No"]) != Some("No");
            let f = s.need(inp, "a file name")?;
            let path = s.dir.join(&f);
            let bytes = if binary { crate::io::stl::write_binary(&solid) } else { crate::io::stl::write_ascii(&solid, "gnomon").into_bytes() };
            std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

impl Session {
    /// Parse a 3D coordinate: `x,y[,z]`, `@dx,dy[,dz]`, `d<a` (in the XY plane).
    pub fn parse_point3(&self, t: &str, base: Vec3) -> Option<Vec3> {
        let (rel, body) = match t.strip_prefix('@') {
            Some(r) => (true, r),
            None => (false, t.strip_prefix('#').unwrap_or(t)),
        };
        if rel && body.is_empty() {
            return Some(base);
        }
        if body.contains('<') {
            let p = self.parse_point(t, base.xy())?;
            return Some(p.to3(if rel { base.z } else { 0.0 }));
        }
        let parts: Vec<&str> = body.split(',').collect();
        if !(2..=3).contains(&parts.len()) {
            return None;
        }
        let x = parse_length(parts[0])?;
        let y = parse_length(parts[1])?;
        let z = if parts.len() == 3 { parse_length(parts[2])? } else { 0.0 };
        let origin = if rel { base } else { Vec3::ZERO };
        Some(origin + v3(x, y, z))
    }

    pub fn point3_opt(&mut self, inp: &mut Input, base: Option<Vec3>) -> Result<Option<Vec3>, String> {
        let t = self.need(inp, "a point")?;
        if t.is_empty() {
            return Ok(None);
        }
        // Object snaps and FROM work in the drawing plane.
        if Snap::parse(&t).is_some() || t.eq_ignore_ascii_case("FROM") {
            return Ok(Some(self.point_from_token(&t, inp, base.map(|b| b.xy()))?.to3(0.0)));
        }
        let b = base.unwrap_or(self.last.to3(self.last_z));
        let p = self.parse_point3(&t, b).ok_or_else(|| format!("point expected, got {t:?}"))?;
        self.last = p.xy();
        self.last_z = p.z;
        Ok(Some(p))
    }

    pub fn point3(&mut self, inp: &mut Input, base: Option<Vec3>) -> Result<Vec3, String> {
        self.point3_opt(inp, base)?.ok_or_else(|| "a point is required".to_string())
    }

    /// Facets around a circle of radius `r`: chord deviation FACETDEV·r.
    pub fn segments(&self, r: f64) -> usize {
        crate::solid::primitives::segments_for_tolerance(r, r * self.facetdev).clamp(8, 720)
    }
}

fn add_solid(s: &mut Session, r: crate::solid::Result<Solid>) -> CmdResult {
    let solid = r.map_err(|e| format!("{e:?}"))?;
    s.add(EntityKind::Solid3d(Box::new(solid)));
    Ok(())
}

fn radius(s: &mut Session, inp: &mut Input, c: Vec3) -> Result<f64, String> {
    let t = s.need(inp, "the radius")?;
    let r = if keyword(&t, &["Diameter"]).is_some() { s.dist(inp, Some(c.xy()))? / 2.0 } else { s.dist_from_token(&t, inp, Some(c.xy()))? };
    if r <= 0.0 {
        return Err("the radius must be positive".into());
    }
    Ok(r)
}

/// A height: a signed number, or a point whose z gives it.
fn height(s: &mut Session, inp: &mut Input, base: Vec3) -> Result<f64, String> {
    let t = s.need(inp, "the height")?;
    if let Some(h) = parse_length(&t) {
        return Ok(h);
    }
    let p = s.parse_point3(&t, base).ok_or_else(|| format!("height expected, got {t:?}"))?;
    Ok(p.z - base.z)
}

fn boxlike(s: &mut Session, inp: &mut Input, wedge: bool) -> CmdResult {
    let t = s.need(inp, "the first corner")?;
    let (p0, p1) = if keyword(&t, &["Center"]).is_some() {
        let c = s.point3(inp, None)?;
        let k = s.need(inp, "a corner")?;
        if keyword(&k, &["Cube"]).is_some() {
            let l = s.dist(inp, None)?;
            (c - v3(l, l, l) * 0.5, c + v3(l, l, l) * 0.5)
        } else {
            let q = s.parse_point3(&k, c).ok_or_else(|| format!("point expected, got {k:?}"))?;
            let d = q - c;
            let hz = if k.split(',').count() == 3 { d.z.abs() } else { height(s, inp, c)?.abs() / 2.0 };
            (c - v3(d.x.abs(), d.y.abs(), hz), c + v3(d.x.abs(), d.y.abs(), hz))
        }
    } else {
        let p0 = s.parse_point3(&t, s.last.to3(s.last_z)).ok_or_else(|| format!("point expected, got {t:?}"))?;
        let k = s.need(inp, "the other corner")?;
        match keyword(&k, &["Cube", "Length"]) {
            Some("Cube") => {
                let l = s.dist(inp, Some(p0.xy()))?;
                (p0, p0 + v3(l, l, l))
            }
            Some(_) => {
                let l = s.dist(inp, Some(p0.xy()))?;
                let w = s.dist(inp, Some(p0.xy()))?;
                let h = height(s, inp, p0)?;
                (p0, p0 + v3(l, w, h))
            }
            None => {
                let q = s.parse_point3(&k, p0).ok_or_else(|| format!("point expected, got {k:?}"))?;
                if k.split(',').count() == 3 && (q.z - p0.z).abs() > 0.0 {
                    (p0, q)
                } else {
                    let h = height(s, inp, p0)?;
                    (p0, v3(q.x, q.y, p0.z + h))
                }
            }
        }
    };
    let lo = v3(p0.x.min(p1.x), p0.y.min(p1.y), p0.z.min(p1.z));
    let hi = v3(p0.x.max(p1.x), p0.y.max(p1.y), p0.z.max(p1.z));
    add_solid(s, if wedge { Solid::wedge(lo, hi) } else { Solid::box_(lo, hi) })
}

fn cylinder(s: &mut Session, inp: &mut Input) -> CmdResult {
    let c = s.point3(inp, None)?;
    let r = radius(s, inp, c)?;
    let h = height(s, inp, c)?;
    let (base, h) = if h < 0.0 { (c + v3(0.0, 0.0, h), -h) } else { (c, h) };
    add_solid(s, Solid::cylinder(base, r, h, s.segments(r)))
}

fn cone(s: &mut Session, inp: &mut Input) -> CmdResult {
    let c = s.point3(inp, None)?;
    let r0 = radius(s, inp, c)?;
    let t = s.need(inp, "the height")?;
    let (r1, h) = if keyword(&t, &["Top radius"]).is_some() {
        let r1 = s.dist(inp, Some(c.xy()))?;
        (r1, height(s, inp, c)?)
    } else {
        (0.0, parse_length(&t).ok_or_else(|| format!("height expected, got {t:?}"))?)
    };
    if h == 0.0 {
        return Err("the height cannot be zero".into());
    }
    let (base, r0, r1, h) = if h < 0.0 { (c + v3(0.0, 0.0, h), r1, r0, -h) } else { (c, r0, r1, h) };
    add_solid(s, Solid::cone(base, r0, r1, h, s.segments(r0.max(r1))))
}

fn pyramid(s: &mut Session, inp: &mut Input) -> CmdResult {
    let mut sides = 4usize;
    let c = loop {
        let t = s.need(inp, "the centre of the base")?;
        if keyword(&t, &["Sides"]).is_some() {
            sides = s.int_opt(inp)?.unwrap_or(4).clamp(3, 32) as usize;
            continue;
        }
        break s.parse_point3(&t, s.last.to3(s.last_z)).ok_or_else(|| format!("point expected, got {t:?}"))?;
    };
    let r0 = radius(s, inp, c)?;
    let t = s.need(inp, "the height")?;
    let (r1, h) = if keyword(&t, &["Top radius"]).is_some() {
        let r1 = s.dist(inp, Some(c.xy()))?;
        (r1, height(s, inp, c)?)
    } else {
        (0.0, parse_length(&t).ok_or_else(|| format!("height expected, got {t:?}"))?)
    };
    add_solid(s, Solid::pyramid(c, r0, r1, h, sides))
}

/// The regions formed by selected closed curves and region entities, and the entities used.
fn regions_of(s: &Session, set: &[Handle]) -> (Vec<Region>, Vec<Handle>) {
    let mut regions = Vec::new();
    let mut used = Vec::new();
    let mut curves = Vec::new();
    let mut curve_owners = Vec::new();
    for &h in set {
        match s.get(h).map(|e| &e.kind) {
            Some(EntityKind::Region(r)) => {
                regions.push((**r).clone());
                used.push(h);
            }
            Some(k) => {
                if let Some(c) = k.curve() {
                    curves.push(c);
                    curve_owners.push(h);
                }
            }
            None => {}
        }
    }
    let tol = 1e-9 * s.dwg.extents().diag().max(1.0);
    let from_curves = Region::from_curves(&curves, tol);
    if !from_curves.is_empty() {
        used.extend(curve_owners);
    }
    regions.extend(from_curves);
    (regions, used)
}

fn region_tol(s: &Session, r: &Region) -> f64 {
    (r.bbox().diag() * s.facetdev / 2.0).max(1e-9)
}

fn extrude_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let (regions, used) = regions_of(s, &set);
    if regions.is_empty() {
        return Err("select closed curves or regions".into());
    }
    let mut taper = 0.0;
    let h = loop {
        let t = s.need(inp, "the height")?;
        if keyword(&t, &["Taper angle"]).is_some() {
            taper = s.angle_opt(inp, None)?.unwrap_or(0.0);
            continue;
        }
        break parse_length(&t).ok_or_else(|| format!("height expected, got {t:?}"))?;
    };
    let props = s.get(used[0]).map(|e| e.props.clone());
    let mut solids = Vec::new();
    for r in &regions {
        solids.push(crate::solid::extrude(r, h, taper, region_tol(s, r)).map_err(|e| format!("{e:?}"))?);
    }
    for h in &used {
        s.remove(*h);
    }
    for solid in solids {
        s.add_entity(Entity::with_props(EntityKind::Solid3d(Box::new(solid)), props.clone().unwrap_or_else(|| s.dwg.current_props())));
    }
    Ok(())
}

fn revolve_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let (regions, used) = regions_of(s, &set);
    if regions.is_empty() {
        return Err("select closed curves or regions".into());
    }
    let t = s.need(inp, "the axis start point")?;
    let (a, dir) = match keyword(&t, &["X", "Y"]) {
        Some("X") => (Vec2::ZERO, Vec2::X),
        Some(_) => (Vec2::ZERO, v2(0.0, 1.0)),
        None => {
            let a = s.point_from_token(&t, inp, None)?;
            let b = s.point(inp, Some(a))?;
            (a, b - a)
        }
    };
    if dir.len() < 1e-12 {
        return Err("the axis has no length".into());
    }
    let angle = s.angle_opt(inp, Some(a))?.unwrap_or(TAU);
    let mut solids = Vec::new();
    for r in &regions {
        let reach = r.bbox().diag().max(1e-9);
        let n = ((s.segments(reach) as f64) * angle.abs() / TAU).ceil().max(3.0) as usize;
        solids.push(crate::solid::revolve(r, a, dir, angle, n, region_tol(s, r)).map_err(|e| format!("{e:?}"))?);
    }
    let props = s.get(used[0]).map(|e| e.props.clone());
    for h in &used {
        s.remove(*h);
    }
    for solid in solids {
        s.add_entity(Entity::with_props(EntityKind::Solid3d(Box::new(solid)), props.clone().unwrap_or_else(|| s.dwg.current_props())));
    }
    Ok(())
}

fn sweep_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let (regions, used) = regions_of(s, &set);
    if regions.is_empty() {
        return Err("select closed curves or regions to sweep".into());
    }
    let (ph, _) = s.pick_object(inp)?.ok_or("select a sweep path")?;
    let path: Vec<Vec3> = match s.get(ph).map(|e| e.kind.clone()) {
        Some(EntityKind::Polyline3d { pts, .. }) => pts,
        Some(EntityKind::Line { a, b }) => vec![a, b],
        Some(k) => {
            let c = k.curve().ok_or("the path must be a line, arc, polyline or spline")?;
            let tol = c.bbox().diag() * s.facetdev * 0.5;
            c.flatten(tol.max(1e-9)).into_iter().map(|p| p.to3(0.0)).collect()
        }
        None => return Err("the path is gone".into()),
    };
    let mut solids = Vec::new();
    for r in &regions {
        // The profile's centroid follows the path.
        let c = r.mass_props().centroid;
        let centred = r.transform(&Xform2::translate(-c));
        solids.push(crate::solid::sweep(&centred, &path, region_tol(s, r)).map_err(|e| format!("{e:?}"))?);
    }
    let props = s.get(used[0]).map(|e| e.props.clone());
    for h in &used {
        s.remove(*h);
    }
    for solid in solids {
        s.add_entity(Entity::with_props(EntityKind::Solid3d(Box::new(solid)), props.clone().unwrap_or_else(|| s.dwg.current_props())));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Union,
    Subtract,
    Intersect,
}

fn boolean(s: &mut Session, inp: &mut Input, op: Op) -> CmdResult {
    let first = s.select(inp)?;
    let second = if op == Op::Subtract { s.select(inp)? } else { Vec::new() };
    let all: Vec<Handle> = first.iter().chain(second.iter()).copied().collect();
    let is_solid = |h: &Handle| matches!(s.get(*h).map(|e| &e.kind), Some(EntityKind::Solid3d(_)));
    let is_region = |h: &Handle| matches!(s.get(*h).map(|e| &e.kind), Some(EntityKind::Region(_)));
    if all.iter().all(is_solid) && !all.is_empty() {
        let solid_of = |h: &Handle| match s.get(*h).map(|e| &e.kind) {
            Some(EntityKind::Solid3d(b)) => (**b).clone(),
            _ => unreachable!(),
        };
        let mut acc = solid_of(&first[0]);
        let rest: Vec<Solid> = if op == Op::Subtract { second.iter().map(solid_of).collect() } else { first[1..].iter().map(solid_of).collect() };
        if op == Op::Subtract && first.len() > 1 {
            for h in &first[1..] {
                acc = acc.union(&solid_of(h)).map_err(|e| format!("{e:?}"))?;
            }
        }
        for b in rest {
            acc = match op {
                Op::Union => acc.union(&b),
                Op::Subtract => acc.subtract(&b),
                Op::Intersect => acc.intersect(&b),
            }
            .map_err(|e| format!("{e:?}"))?;
        }
        let keep = first[0];
        for h in all.iter().skip(1) {
            s.remove(*h);
        }
        s.set_kind(keep, EntityKind::Solid3d(Box::new(acc)));
        return Ok(());
    }
    if all.iter().all(is_region) && !all.is_empty() {
        let region_of = |h: &Handle| match s.get(*h).map(|e| &e.kind) {
            Some(EntityKind::Region(r)) => (**r).clone(),
            _ => unreachable!(),
        };
        let tol = 1e-9 * s.dwg.extents().diag().max(1.0);
        let mut acc = region_of(&first[0]);
        for h in &first[1..] {
            acc = if op == Op::Intersect { acc.intersect(&region_of(h), tol) } else { acc.union(&region_of(h), tol) };
        }
        for h in &second {
            acc = acc.subtract(&region_of(h), tol);
        }
        let keep = first[0];
        for h in all.iter().skip(1) {
            s.remove(*h);
        }
        if acc.is_empty() {
            s.remove(keep);
            s.msg("the result is empty");
        } else {
            s.set_kind(keep, EntityKind::Region(Box::new(acc)));
        }
        return Ok(());
    }
    Err("select only 3D solids, or only regions".into())
}

/// A plane: XY/YZ/ZX through a point, or three points. Returns (origin, normal).
fn plane(s: &mut Session, inp: &mut Input) -> Result<(Vec3, Vec3), String> {
    let t = s.need(inp, "a plane")?;
    let n = match keyword(&t, &["XY", "YZ", "ZX", "3points"]) {
        Some("XY") => Some(Vec3::Z),
        Some("YZ") => Some(Vec3::X),
        Some("ZX") => Some(Vec3::Y),
        _ => None,
    };
    if let Some(n) = n {
        let o = s.point3_opt(inp, None)?.unwrap_or(Vec3::ZERO);
        return Ok((o, n));
    }
    let a = if t.is_empty() || keyword(&t, &["3points"]).is_some() { s.point3(inp, None)? } else { s.parse_point3(&t, s.last.to3(s.last_z)).ok_or_else(|| format!("point expected, got {t:?}"))? };
    let b = s.point3(inp, Some(a))?;
    let c = s.point3(inp, Some(b))?;
    let n = (b - a).cross(c - a);
    if n.len() < 1e-12 {
        return Err("the three points are in line".into());
    }
    Ok((a, n.norm()))
}

fn slice_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let (o, n) = plane(s, inp)?;
    let t = s.need(inp, "the side to keep")?;
    let side: Option<f64> = if t.is_empty() || keyword(&t, &["Both"]).is_some() {
        None
    } else {
        let p = s.parse_point3(&t, s.last.to3(s.last_z)).ok_or_else(|| format!("point expected, got {t:?}"))?;
        Some((p - o).dot(n))
    };
    for h in set {
        let Some(EntityKind::Solid3d(b)) = s.get(h).map(|e| e.kind.clone()) else { continue };
        let (pos, neg) = b.slice(o, n).map_err(|e| format!("{e:?}"))?;
        let props = s.get(h).unwrap().props.clone();
        s.remove(h);
        for (part, sign) in [(pos, 1.0), (neg, -1.0)] {
            let wanted = side.is_none_or(|d| d * sign > 0.0);
            if wanted && !part.faces.is_empty() {
                s.add_entity(Entity::with_props(EntityKind::Solid3d(Box::new(part)), props.clone()));
            }
        }
    }
    Ok(())
}

fn section_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let (o, n) = plane(s, inp)?;
    let frame = crate::solid::section::section_frame(o, n);
    let mut count = 0;
    for h in set {
        let Some(EntityKind::Solid3d(b)) = s.get(h).map(|e| e.kind.clone()) else { continue };
        for poly in b.section(o, n) {
            let pts: Vec<Vec3> = poly.iter().map(|p| frame.apply(p.to3(0.0))).collect();
            s.add(EntityKind::Polyline3d { pts, closed: true });
            count += 1;
        }
    }
    s.msg(format!("{count} section loop(s)"));
    Ok(())
}

fn transform3(s: &mut Session, set: &[Handle], x: &Xform3, copy: bool) {
    for &h in set {
        let Some(e) = s.get(h).cloned() else { continue };
        let kind = e.kind.transform3(x);
        if copy {
            let mut c = e.clone();
            c.kind = kind;
            s.add_entity(c);
        } else {
            s.set_kind(h, kind);
        }
    }
}

fn rotate3d(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let t = s.need(inp, "the axis")?;
    let (o, axis) = match keyword(&t, &["Xaxis", "Yaxis", "Zaxis"]) {
        Some(k) => {
            let o = s.point3_opt(inp, None)?.unwrap_or(Vec3::ZERO);
            (
                o,
                if k == "Xaxis" {
                    Vec3::X
                } else if k == "Yaxis" {
                    Vec3::Y
                } else {
                    Vec3::Z
                },
            )
        }
        None => {
            let a = s.parse_point3(&t, s.last.to3(s.last_z)).ok_or_else(|| format!("point expected, got {t:?}"))?;
            let b = s.point3(inp, Some(a))?;
            if a.dist(b) < 1e-12 {
                return Err("the axis has no length".into());
            }
            (a, (b - a).norm())
        }
    };
    let angle = s.angle_opt(inp, None)?.ok_or("an angle is required")?;
    transform3(s, &set, &Xform3::rotate_about(o, axis, angle), false);
    Ok(())
}

fn view_named(t: &str) -> Option<View> {
    Some(match keyword(t, &["Top", "BOttom", "Front", "BAck", "Left", "Right", "SWiso", "SEiso", "NEiso", "NWiso"])? {
        "Top" => View::Top,
        "BOttom" => View::Bottom,
        "Front" => View::Front,
        "BAck" => View::Back,
        "Left" => View::Left,
        "Right" => View::Right,
        "SWiso" => View::IsoSW,
        "SEiso" => View::IsoSE,
        "NEiso" => View::IsoNE,
        _ => View::IsoNW,
    })
}

/// FLATSHOT: the hidden-line projection of every solid in a standard view, drawn as lines
/// placed with the lower-left corner of the view at the given point. Visible edges go on
/// the current layer, hidden ones on layer "Hidden" with the HIDDEN linetype.
fn flatshot(s: &mut Session, inp: &mut Input) -> CmdResult {
    let t = s.need(inp, "a view")?;
    let view = view_named(&t).ok_or_else(|| format!("unknown view {t:?}"))?;
    let at = s.point(inp, None)?;
    let solids: Vec<Solid> = s
        .ents()
        .iter()
        .filter(|e| s.dwg.is_visible(e))
        .filter_map(|e| match &e.kind {
            EntityKind::Solid3d(b) => Some((**b).clone()),
            _ => None,
        })
        .collect();
    if solids.is_empty() {
        return Err("there are no solids to view".into());
    }
    let all = Solid::merge_disjoint(&solids);
    let HiddenLines { visible, hidden } = all.view(view);
    let b = Bbox2::from_points(visible.iter().chain(hidden.iter()).flat_map(|l| l.iter().copied()));
    let off = at - b.min;
    let eps = 1e-9 * b.diag().max(1e-300);
    let props = s.dwg.current_props();
    let mut hidden_props = props.clone();
    if !hidden.is_empty() {
        let layer = s.dwg.ensure_layer("Hidden");
        layer.linetype = "HIDDEN".into();
        hidden_props.layer = "Hidden".into();
    }
    // Connected pieces become one polyline, so a linetype runs along the whole edge
    // (a facetted circle's 48 short lines would each start with a full dash).
    for (segs, p) in [(visible, props), (hidden, hidden_props)] {
        for (pts, closed) in chains(&segs, eps) {
            let pts: Vec<Vec2> = pts.into_iter().map(|q| q + off).collect();
            let kind = if pts.len() == 2 && !closed {
                EntityKind::Line { a: pts[0].to3(0.0), b: pts[1].to3(0.0) }
            } else {
                EntityKind::Polyline { pl: Polyline2::from_points(&pts, closed), width: 0.0, elevation: 0.0 }
            };
            s.add_entity(Entity::with_props(kind, p.clone()));
        }
    }
    Ok(())
}

/// Join segments that meet end to end (within `eps`) into chains: open chains run between
/// points where other than two segments meet; the rest are closed loops.
fn chains(segs: &[[Vec2; 2]], eps: f64) -> Vec<(Vec<Vec2>, bool)> {
    let key = |p: Vec2| ((p.x / eps).round() as i64, (p.y / eps).round() as i64);
    let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, g) in segs.iter().enumerate() {
        for p in g {
            at.entry(key(*p)).or_default().push(i);
        }
    }
    let degree = |p: Vec2| at.get(&key(p)).map_or(0, |v| v.len());
    let mut used = vec![false; segs.len()];
    let mut out = Vec::new();
    // Walk from `start` along segment `i`, continuing through points where exactly two meet.
    let walk = |i: usize, start: Vec2, used: &mut Vec<bool>| -> (Vec<Vec2>, bool) {
        let mut pts = vec![start];
        let (mut i, mut p) = (i, start);
        loop {
            used[i] = true;
            let g = segs[i];
            let q = if key(g[0]) == key(p) { g[1] } else { g[0] };
            pts.push(q);
            if key(q) == key(start) {
                pts.pop();
                return (pts, true);
            }
            if degree(q) != 2 {
                return (pts, false);
            }
            match at[&key(q)].iter().copied().find(|&j| !used[j]) {
                Some(j) => (i, p) = (j, q),
                None => return (pts, false),
            }
        }
    };
    for i in 0..segs.len() {
        for end in 0..2 {
            if !used[i] && degree(segs[i][end]) != 2 {
                out.push(walk(i, segs[i][end], &mut used));
            }
        }
    }
    for i in 0..segs.len() {
        if !used[i] {
            out.push(walk(i, segs[i][0], &mut used));
        }
    }
    out
}

fn merged(s: &Session, set: &[Handle]) -> Result<Solid, String> {
    let solids: Vec<Solid> = set
        .iter()
        .filter_map(|h| match s.get(*h).map(|e| &e.kind) {
            Some(EntityKind::Solid3d(b)) => Some((**b).clone()),
            _ => None,
        })
        .collect();
    if solids.is_empty() {
        return Err("select 3D solids".into());
    }
    Ok(Solid::merge_disjoint(&solids))
}

/// Every solid in the drawing's model space as one (for STL/OBJ/SAT export).
pub fn all_solids(dwg: &Drawing) -> Option<Solid> {
    let solids: Vec<Solid> = dwg
        .entities
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Solid3d(b) => Some((**b).clone()),
            _ => None,
        })
        .collect();
    (!solids.is_empty()).then(|| Solid::merge_disjoint(&solids))
}

fn import(s: &mut Session, inp: &mut Input) -> CmdResult {
    let f = s.need(inp, "a file name")?;
    let path = s.dir.join(&f);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let solid = match ext.as_str() {
        "stl" => crate::io::stl::read(&bytes),
        "obj" => crate::io::obj::read(&String::from_utf8_lossy(&bytes)),
        "sat" => crate::io::acis::read(&String::from_utf8_lossy(&bytes)),
        _ => return Err(format!("cannot import .{ext} files")),
    }
    .map_err(|e| format!("{}: {e:?}", path.display()))?;
    s.add(EntityKind::Solid3d(Box::new(solid)));
    Ok(())
}
