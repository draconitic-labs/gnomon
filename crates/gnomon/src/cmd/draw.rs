//! Drawing commands: lines, curves, text, hatches and blocks.

use super::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

pub fn run(s: &mut Session, cmd: &str, inp: &mut Input) -> Result<bool, String> {
    match cmd {
        "LINE" | "L" => line(s, inp)?,
        "PLINE" | "PL" => pline(s, inp)?,
        "CIRCLE" | "C" => circle(s, inp)?,
        "ARC" | "A" => arc(s, inp)?,
        "ELLIPSE" | "EL" => ellipse(s, inp)?,
        "RECTANG" | "REC" | "RECTANGLE" => rectang(s, inp)?,
        "POLYGON" | "POL" => polygon(s, inp)?,
        "POINT" | "PO" => {
            let p = s.point(inp, None)?;
            s.add(EntityKind::Point { p: p.to3(0.0), angle: 0.0 });
        }
        "XLINE" | "XL" => xline(s, inp)?,
        "RAY" => ray(s, inp)?,
        "SPLINE" | "SPL" => spline(s, inp)?,
        "DONUT" | "DO" | "DOUGHNUT" => donut(s, inp)?,
        "SOLID" | "SO" => solid(s, inp)?,
        "HATCH" | "H" | "BHATCH" | "BH" => hatch(s, inp)?,
        "REGION" | "REG" => region(s, inp)?,
        "BOUNDARY" | "BO" | "BPOLY" => boundary(s, inp)?,
        "TEXT" | "DTEXT" | "DT" => text(s, inp)?,
        "MTEXT" | "MT" | "T" => mtext(s, inp)?,
        "INSERT" | "I" => insert(s, inp, false)?,
        "MINSERT" => insert(s, inp, true)?,
        "BLOCK" | "B" => block(s, inp)?,
        "ATTDEF" | "ATT" => attdef(s, inp)?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn p3(p: Vec2) -> Vec3 {
    p.to3(0.0)
}

fn line(s: &mut Session, inp: &mut Input) -> CmdResult {
    let first = s.point(inp, None)?;
    let mut pts = vec![first];
    let mut made: Vec<Handle> = Vec::new();
    loop {
        let t = s.need(inp, "the next point")?;
        if t.is_empty() {
            break;
        }
        match keyword(&t, &["Close", "Undo"]) {
            Some("Close") => {
                if pts.len() >= 3 {
                    s.add(EntityKind::Line { a: p3(*pts.last().unwrap()), b: p3(pts[0]) });
                    s.last = pts[0];
                }
                break;
            }
            Some(_) => {
                if let Some(h) = made.pop() {
                    s.remove(h);
                    pts.pop();
                    s.last = *pts.last().unwrap();
                }
                continue;
            }
            None => {}
        }
        let a = *pts.last().unwrap();
        let p = s.point_from_token(&t, inp, Some(a))?;
        made.push(s.add(EntityKind::Line { a: p3(a), b: p3(p) }));
        pts.push(p);
    }
    Ok(())
}

/// Signed angle turning direction `d` onto `v`.
fn turn(d: Vec2, v: Vec2) -> f64 {
    d.cross(v).atan2(d.dot(v))
}

fn pline(s: &mut Session, inp: &mut Input) -> CmdResult {
    let start = s.point(inp, None)?;
    let mut pl = Polyline2::new(false);
    pl.push(start, 0.0);
    let mut arc_mode = false;
    let mut width = s.polyline_width;
    let mut dir = Vec2::X;
    let mut dirs: Vec<Vec2> = vec![dir];
    // Add a segment from the current end to `p` with bulge `b`.
    let push = |pl: &mut Polyline2, dirs: &mut Vec<Vec2>, dir: &mut Vec2, p: Vec2, b: f64| {
        let p0 = pl.end();
        pl.verts.last_mut().unwrap().bulge = b;
        pl.push(p, 0.0);
        *dir = Seg::from_bulge(p0, p, b).end_tangent().norm();
        dirs.push(*dir);
    };
    loop {
        let t = s.need(inp, "the next point")?;
        if t.is_empty() {
            break;
        }
        let end = pl.end();
        if !arc_mode {
            match keyword(&t, &["Arc", "Close", "Length", "Undo", "Width", "Halfwidth"]) {
                Some("Arc") => arc_mode = true,
                Some("Close") => {
                    if pl.verts.len() >= 2 {
                        pl.closed = true;
                    }
                    break;
                }
                Some("Length") => {
                    let l = s.dist(inp, Some(end))?;
                    let p = end + dir * l;
                    push(&mut pl, &mut dirs, &mut dir, p, 0.0);
                }
                Some("Undo") => undo_vertex(&mut pl, &mut dirs, &mut dir),
                Some(w) => {
                    let w0 = s.dist(inp, Some(end))?;
                    let _w1 = s.dist_opt(inp, Some(end))?;
                    width = if w == "Halfwidth" { 2.0 * w0 } else { w0 };
                }
                None => {
                    let p = s.point_from_token(&t, inp, Some(end))?;
                    push(&mut pl, &mut dirs, &mut dir, p, 0.0);
                }
            }
            continue;
        }
        match keyword(&t, &["Angle", "CEnter", "CLose", "Direction", "Line", "Second", "Undo", "Width", "Halfwidth"]) {
            Some("Line") => arc_mode = false,
            Some("CLose") => {
                if pl.verts.len() >= 2 {
                    let first = pl.verts[0].p;
                    let b = (turn(dir, first - end) / 2.0).tan();
                    pl.verts.last_mut().unwrap().bulge = b;
                    pl.closed = true;
                }
                break;
            }
            Some("Angle") => {
                let a = s.angle_opt(inp, Some(end))?.ok_or("an angle is required")?;
                let p = s.point(inp, Some(end))?;
                push(&mut pl, &mut dirs, &mut dir, p, (a / 4.0).tan());
            }
            Some("CEnter") => {
                let c = s.point(inp, Some(end))?;
                let p = s.point(inp, Some(c))?;
                let (a0, a1) = ((end - c).angle(), (p - c).angle());
                let sweep = ccw_sweep(a0, a1);
                push(&mut pl, &mut dirs, &mut dir, Vec2::polar(c, c.dist(end), a1), (sweep / 4.0).tan());
            }
            Some("Direction") => {
                let d = s.angle_opt(inp, Some(end))?.ok_or("a direction is required")?;
                let p = s.point(inp, Some(end))?;
                push(&mut pl, &mut dirs, &mut dir, p, (turn(Vec2::from_angle(d), p - end) / 2.0).tan());
            }
            Some("Second") => {
                let m = s.point(inp, Some(end))?;
                let p = s.point(inp, Some(m))?;
                let a = Arc2::through(end, m, p).ok_or("the three points are in line")?;
                push(&mut pl, &mut dirs, &mut dir, p, (a.sweep / 4.0).tan());
            }
            Some("Undo") => undo_vertex(&mut pl, &mut dirs, &mut dir),
            Some(w) => {
                let w0 = s.dist(inp, Some(end))?;
                let _w1 = s.dist_opt(inp, Some(end))?;
                width = if w == "Halfwidth" { 2.0 * w0 } else { w0 };
            }
            None => {
                // An arc tangent to the previous segment.
                let p = s.point_from_token(&t, inp, Some(end))?;
                let b = (turn(dir, p - end) / 2.0).tan();
                push(&mut pl, &mut dirs, &mut dir, p, b);
            }
        }
    }
    if pl.verts.len() >= 2 {
        s.add(EntityKind::Polyline { pl, width, elevation: 0.0 });
    }
    Ok(())
}

fn undo_vertex(pl: &mut Polyline2, dirs: &mut Vec<Vec2>, dir: &mut Vec2) {
    if pl.verts.len() > 1 {
        pl.verts.pop();
        pl.verts.last_mut().unwrap().bulge = 0.0;
        dirs.pop();
        *dir = *dirs.last().unwrap();
    }
}

fn circle(s: &mut Session, inp: &mut Input) -> CmdResult {
    let t = s.need(inp, "the centre point")?;
    let (c, r) = match keyword(&t, &["3P", "2P", "Ttr"]) {
        Some("3P") => {
            let a = s.point(inp, None)?;
            let b = s.point(inp, Some(a))?;
            let d = s.point(inp, Some(b))?;
            let arc = Arc2::through(a, b, d).ok_or("the three points are in line")?;
            (arc.c, arc.r)
        }
        Some("2P") => {
            let a = s.point(inp, None)?;
            let b = s.point(inp, Some(a))?;
            (a.lerp(b, 0.5), a.dist(b) / 2.0)
        }
        Some(_) => ttr(s, inp)?,
        None => {
            let c = s.point_from_token(&t, inp, None)?;
            let t2 = s.need(inp, "the radius")?;
            let r = if keyword(&t2, &["Diameter"]).is_some() { s.dist(inp, Some(c))? / 2.0 } else { s.dist_from_token(&t2, inp, Some(c))? };
            (c, r)
        }
    };
    if r <= 0.0 {
        return Err("the radius must be positive".into());
    }
    s.add(EntityKind::Circle { c: p3(c), r });
    Ok(())
}

/// Tangent, tangent, radius: the circle of radius r touching two lines or circles,
/// nearest the two pick points.
fn ttr(s: &mut Session, inp: &mut Input) -> Result<(Vec2, f64), String> {
    let (h1, p1) = s.pick_object(inp)?.ok_or("select the first object")?;
    let (h2, p2) = s.pick_object(inp)?.ok_or("select the second object")?;
    let r = s.dist(inp, None)?;
    let c1 = s.curve_of(h1).ok_or("the first object is not a line or circle")?;
    let c2 = s.curve_of(h2).ok_or("the second object is not a line or circle")?;
    let offsets = |c: &Curve2| -> Vec<Curve2> {
        match c {
            Curve2::Line(l) => {
                let n = l.dir().norm().perp();
                [r, -r].iter().map(|d| Curve2::Line(Line2::new(l.a + n * *d, l.b + n * *d))).collect()
            }
            Curve2::Arc(a) => [a.r + r, a.r - r].iter().filter(|rr| rr.abs() > 1e-12).map(|rr| Curve2::Arc(Arc2::circle(a.c, rr.abs()))).collect(),
            _ => Vec::new(),
        }
    };
    let touch = |c: &Curve2, centre: Vec2| -> Vec2 {
        match c {
            Curve2::Line(l) => {
                let d = l.dir().norm();
                l.a + d * (centre - l.a).dot(d)
            }
            Curve2::Arc(a) => {
                let u = (centre - a.c).norm();
                // The touching point is on the side of the centre, or opposite for internal contact.
                if (centre.dist(a.c) - (a.r + r)).abs() < (centre.dist(a.c) - (a.r - r).abs()).abs() { a.c + u * a.r } else { a.c + u * a.r * (a.r - r).signum() }
            }
            _ => centre,
        }
    };
    let mut best: Option<(f64, Vec2)> = None;
    for o1 in offsets(&c1) {
        for o2 in offsets(&c2) {
            for h in intersect_ext(&o1, &o2, true, true, 1e-9) {
                let score = touch(&c1, h.p).dist(p1) + touch(&c2, h.p).dist(p2);
                if best.is_none_or(|(b, _)| score < b) {
                    best = Some((score, h.p));
                }
            }
        }
    }
    let (_, c) = best.ok_or("no circle of that radius touches both objects")?;
    Ok((c, r))
}

fn arc_entity(c: Vec2, r: f64, a0: f64, a1: f64) -> EntityKind {
    EntityKind::Arc { c: p3(c), r, start: norm_angle(a0), end: norm_angle(a1) }
}

/// Arc from `start` to `end` with bulge `b` (positive counter-clockwise).
fn bulge_arc(start: Vec2, end: Vec2, b: f64) -> EntityKind {
    EntityKind::from_curve(&Curve2::Arc(Arc2::from_bulge(start, end, b)), 0.0)
}

fn arc(s: &mut Session, inp: &mut Input) -> CmdResult {
    let t = s.need(inp, "the start point")?;
    let kind = if keyword(&t, &["Center"]).is_some() {
        let c = s.point(inp, None)?;
        let st = s.point(inp, Some(c))?;
        centre_start(s, inp, c, st)?
    } else {
        let st = s.point_from_token(&t, inp, None)?;
        let t2 = s.need(inp, "the second point")?;
        match keyword(&t2, &["Center", "End"]) {
            Some("Center") => {
                let c = s.point(inp, Some(st))?;
                centre_start(s, inp, c, st)?
            }
            Some(_) => {
                let e = s.point(inp, Some(st))?;
                let t3 = s.need(inp, "the centre point")?;
                match keyword(&t3, &["Angle", "Direction", "Radius"]) {
                    Some("Angle") => {
                        let a = s.angle_opt(inp, Some(st))?.ok_or("an angle is required")?;
                        bulge_arc(st, e, (a / 4.0).tan())
                    }
                    Some("Direction") => {
                        let d = s.angle_opt(inp, Some(st))?.ok_or("a direction is required")?;
                        bulge_arc(st, e, (turn(Vec2::from_angle(d), e - st) / 2.0).tan())
                    }
                    Some(_) => {
                        let r = s.dist(inp, Some(e))?;
                        let h = st.dist(e) / 2.0;
                        if r.abs() < h - 1e-12 {
                            return Err("the radius is less than half the chord".into());
                        }
                        let mut inc = 2.0 * (h / r.abs()).min(1.0).asin();
                        if r < 0.0 {
                            inc = TAU - inc;
                        }
                        bulge_arc(st, e, (inc / 4.0).tan())
                    }
                    None => {
                        let c = s.point_from_token(&t3, inp, Some(e))?;
                        arc_entity(c, c.dist(st), (st - c).angle(), (e - c).angle())
                    }
                }
            }
            None => {
                let m = s.point_from_token(&t2, inp, Some(st))?;
                let e = s.point(inp, Some(m))?;
                let a = Arc2::through(st, m, e).ok_or("the three points are in line")?;
                EntityKind::from_curve(&Curve2::Arc(a), 0.0)
            }
        }
    };
    s.add(kind);
    Ok(())
}

/// The rest of ARC after a centre and start point: end point, included Angle or chord Length.
fn centre_start(s: &mut Session, inp: &mut Input, c: Vec2, st: Vec2) -> Result<EntityKind, String> {
    let r = c.dist(st);
    let a0 = (st - c).angle();
    let t = s.need(inp, "the end point")?;
    Ok(match keyword(&t, &["Angle", "chord Length"]) {
        Some("Angle") => {
            let a = s.angle_opt(inp, Some(c))?.ok_or("an angle is required")?;
            if a >= 0.0 { arc_entity(c, r, a0, a0 + a) } else { arc_entity(c, r, a0 + a, a0) }
        }
        Some(_) => {
            let l = s.dist(inp, Some(st))?;
            let inc = 2.0 * (l / (2.0 * r)).clamp(-1.0, 1.0).asin();
            arc_entity(c, r, a0, a0 + inc)
        }
        None => {
            let e = s.point_from_token(&t, inp, Some(c))?;
            arc_entity(c, r, a0, (e - c).angle())
        }
    })
}

fn ellipse(s: &mut Session, inp: &mut Input) -> CmdResult {
    let mut t = s.need(inp, "an axis endpoint")?;
    let is_arc = keyword(&t, &["Arc"]).is_some();
    if is_arc {
        t = s.need(inp, "an axis endpoint")?;
    }
    let (c, major) = if keyword(&t, &["Center"]).is_some() {
        let c = s.point(inp, None)?;
        let e = s.point(inp, Some(c))?;
        (c, e - c)
    } else {
        let a = s.point_from_token(&t, inp, None)?;
        let b = s.point(inp, Some(a))?;
        let c = a.lerp(b, 0.5);
        (c, b - c)
    };
    if major.len() < 1e-12 {
        return Err("the axis has no length".into());
    }
    let t2 = s.need(inp, "the other axis distance")?;
    let other = if keyword(&t2, &["Rotation"]).is_some() {
        let a = s.angle_opt(inp, Some(c))?.ok_or("an angle is required")?;
        major.len() * a.cos().abs()
    } else {
        s.dist_from_token(&t2, inp, Some(c))?
    };
    if other < 1e-12 {
        return Err("the other axis has no length".into());
    }
    let (major, ratio) = if other > major.len() { (major.norm().perp() * other, major.len() / other) } else { (major, other / major.len()) };
    let mut e = Ellipse2::full(c, major, ratio);
    if is_arc {
        // Angles from the major axis, converted to the ellipse parameter.
        let a0 = s.angle_opt(inp, Some(c))?.unwrap_or(0.0);
        let a1 = s.angle_opt(inp, Some(c))?.unwrap_or(TAU);
        let param = |a: f64| a.sin().atan2(ratio * a.cos());
        e.e0 = norm_angle(param(a0));
        e.sweep = ccw_sweep(e.e0, norm_angle(param(a1)));
        if e.sweep < 1e-12 {
            e.sweep = TAU;
        }
    }
    s.add(EntityKind::Ellipse(e));
    Ok(())
}

fn rectang(s: &mut Session, inp: &mut Input) -> CmdResult {
    let mut fillet = 0.0;
    let mut chamfer: Option<(f64, f64)> = None;
    let mut width = 0.0;
    let p1 = loop {
        let t = s.need(inp, "the first corner")?;
        match keyword(&t, &["Chamfer", "Fillet", "Width"]) {
            Some("Chamfer") => {
                let d1 = s.dist(inp, None)?;
                let d2 = s.dist_opt(inp, None)?.unwrap_or(d1);
                chamfer = Some((d1, d2));
            }
            Some("Fillet") => fillet = s.dist(inp, None)?,
            Some(_) => width = s.dist(inp, None)?,
            None => break s.point_from_token(&t, inp, None)?,
        }
    };
    let t = s.need(inp, "the other corner")?;
    let p2 = if keyword(&t, &["Dimensions"]).is_some() {
        let l = s.dist(inp, Some(p1))?;
        let w = s.dist(inp, Some(p1))?;
        let q = s.point(inp, Some(p1))?;
        p1 + v2(l * if q.x < p1.x { -1.0 } else { 1.0 }, w * if q.y < p1.y { -1.0 } else { 1.0 })
    } else {
        s.point_from_token(&t, inp, Some(p1))?
    };
    if (p2.x - p1.x).abs() < 1e-12 || (p2.y - p1.y).abs() < 1e-12 {
        return Err("the rectangle has no area".into());
    }
    let mut pl = Polyline2::rect(p1, p2);
    if fillet > 0.0 {
        pl = fillet_polyline(&pl, fillet);
    } else if let Some((d1, d2)) = chamfer {
        pl = chamfer_polyline(&pl, d1, d2);
    }
    s.add(EntityKind::Polyline { pl, width, elevation: 0.0 });
    Ok(())
}

fn polygon(s: &mut Session, inp: &mut Input) -> CmdResult {
    let n = s.int_opt(inp)?.unwrap_or(4);
    if !(3..=1024).contains(&n) {
        return Err("a polygon has 3 to 1024 sides".into());
    }
    let n = n as usize;
    let step = TAU / n as f64;
    let t = s.need(inp, "the centre")?;
    let pts: Vec<Vec2> = if keyword(&t, &["Edge"]).is_some() {
        let a = s.point(inp, None)?;
        let b = s.point(inp, Some(a))?;
        let mut pts = vec![a, b];
        for k in 2..n {
            let (p, q) = (pts[k - 2], pts[k - 1]);
            pts.push(q + Xform2::rotate(step).apply_vec(q - p));
        }
        pts
    } else {
        let c = s.point_from_token(&t, inp, None)?;
        let mode = s.need(inp, "Inscribed or Circumscribed")?;
        let inscribed = keyword(&mode, &["Circumscribed"]).is_none();
        let t3 = s.need(inp, "the radius")?;
        let (r, first) = match parse_length(&t3) {
            // A typed radius puts an edge at the bottom, horizontal.
            Some(r) => (r, -FRAC_PI_2 + PI / n as f64),
            None => {
                let save = s.last;
                let p = s.point_from_token(&t3, inp, Some(c))?;
                s.last = save;
                let a = (p - c).angle();
                (c.dist(p), if inscribed { a } else { a + PI / n as f64 })
            }
        };
        let rr = if inscribed { r } else { r / (PI / n as f64).cos() };
        (0..n).map(|k| Vec2::polar(c, rr, first + k as f64 * step)).collect()
    };
    s.add(EntityKind::Polyline { pl: Polyline2::from_points(&pts, true), width: 0.0, elevation: 0.0 });
    Ok(())
}

fn xline(s: &mut Session, inp: &mut Input) -> CmdResult {
    let t = s.need(inp, "a point")?;
    let fixed: Option<f64> = match keyword(&t, &["Hor", "Ver", "Ang"]) {
        Some("Hor") => Some(0.0),
        Some("Ver") => Some(FRAC_PI_2),
        Some(_) => Some(s.angle_opt(inp, None)?.ok_or("an angle is required")?),
        None => None,
    };
    match fixed {
        Some(a) => {
            while let Some(p) = s.point_opt(inp, None)? {
                s.add(EntityKind::XLine { base: p3(p), dir: p3(Vec2::from_angle(a)) });
            }
        }
        None => {
            let base = s.point_from_token(&t, inp, None)?;
            while let Some(p) = s.point_opt(inp, Some(base))? {
                if p.dist(base) > 1e-12 {
                    s.add(EntityKind::XLine { base: p3(base), dir: p3((p - base).norm()) });
                }
            }
        }
    }
    Ok(())
}

fn ray(s: &mut Session, inp: &mut Input) -> CmdResult {
    let base = s.point(inp, None)?;
    while let Some(p) = s.point_opt(inp, Some(base))? {
        if p.dist(base) > 1e-12 {
            s.add(EntityKind::Ray { base: p3(base), dir: p3((p - base).norm()) });
        }
    }
    Ok(())
}

fn spline(s: &mut Session, inp: &mut Input) -> CmdResult {
    let mut pts: Vec<Vec2> = Vec::new();
    while let Some(p) = s.point_opt(inp, pts.last().copied())? {
        pts.push(p);
    }
    if pts.len() < 2 {
        return Err("a spline needs two points".into());
    }
    let n = Nurbs2::interpolate_cad(&pts, None, None).ok_or("the points do not define a spline")?;
    s.add(EntityKind::Spline(n));
    Ok(())
}

fn donut(s: &mut Session, inp: &mut Input) -> CmdResult {
    let di = s.dist_opt(inp, None)?.unwrap_or(0.5);
    let dout = s.dist_opt(inp, None)?.unwrap_or(1.0);
    if dout <= di || di < 0.0 {
        return Err("the outside diameter must exceed the inside diameter".into());
    }
    let rm = (di + dout) / 4.0;
    let w = (dout - di) / 2.0;
    while let Some(c) = s.point_opt(inp, None)? {
        let mut pl = Polyline2::new(true);
        pl.push(c - v2(rm, 0.0), 1.0);
        pl.push(c + v2(rm, 0.0), 1.0);
        s.add(EntityKind::Polyline { pl, width: w, elevation: 0.0 });
    }
    Ok(())
}

fn solid(s: &mut Session, inp: &mut Input) -> CmdResult {
    let mut a = s.point(inp, None)?;
    let mut b = s.point(inp, Some(a))?;
    loop {
        let Some(c) = s.point_opt(inp, Some(b))? else { break };
        let d = s.point_opt(inp, Some(c))?;
        let d = match d {
            Some(d) => d,
            None => {
                s.add(EntityKind::Solid2d { pts: [a, b, c, c] });
                break;
            }
        };
        s.add(EntityKind::Solid2d { pts: [a, b, c, d] });
        (a, b) = (c, d);
    }
    Ok(())
}

/// Curves of everything visible in the current space (blocks and dimensions expanded).
pub fn all_curves(s: &Session) -> Vec<Curve2> {
    let mut out = Vec::new();
    for e in s.ents() {
        if !s.dwg.is_visible(e) {
            continue;
        }
        for p in expand(&s.dwg, e, &Xform2::IDENTITY, 0) {
            if let EntityKind::Hatch(_) | EntityKind::Text(_) = p.kind {
                continue;
            }
            if let Some(c) = p.kind.curve() {
                out.push(c);
            }
        }
    }
    out
}

/// Curves of selected entities.
fn curves_of(s: &Session, set: &[Handle]) -> Vec<Curve2> {
    let mut out = Vec::new();
    for &h in set {
        if let Some(e) = s.get(h) {
            for p in expand(&s.dwg, e, &Xform2::IDENTITY, 0) {
                if let Some(c) = p.kind.curve() {
                    out.push(c);
                }
            }
        }
    }
    out
}

fn tol_of(s: &Session) -> f64 {
    let b = s.dwg.extents();
    if b.is_empty() { 1e-9 } else { b.diag().max(1.0) * 1e-9 }
}

fn hatch(s: &mut Session, inp: &mut Input) -> CmdResult {
    let mut loops: Vec<Polyline2> = Vec::new();
    loop {
        let t = s.need(inp, "an internal point")?;
        if t.is_empty() {
            break;
        }
        match keyword(&t, &["Properties", "Select"]) {
            Some("Properties") => {
                let name = s.need(inp, "a pattern name")?;
                if !name.is_empty() {
                    let base = name.split(',').next().unwrap_or("").to_string();
                    if !base.eq_ignore_ascii_case("SOLID") && crate::geom::hatch::Pattern::builtin(&base).is_none() {
                        return Err(format!("unknown hatch pattern {base:?}"));
                    }
                    s.hatch.0 = base;
                }
                if !s.hatch.0.eq_ignore_ascii_case("SOLID") {
                    if let Some(v) = s.real_opt(inp)? {
                        s.hatch.1 = v;
                    }
                    if let Some(a) = s.angle_opt(inp, None)? {
                        s.hatch.2 = a;
                    }
                }
            }
            Some(_) => {
                let set = s.select(inp)?;
                let curves = curves_of(s, &set);
                for r in Region::from_curves(&curves, tol_of(s)) {
                    loops.extend(r.loops);
                }
            }
            None => {
                let p = s.point_from_token(&t, inp, None)?;
                let r = boundary_at(&all_curves(s), p, tol_of(s)).ok_or_else(|| format!("no closed boundary around {},{}", p.x, p.y))?;
                loops.extend(r.loops);
            }
        }
    }
    if loops.is_empty() {
        return Err("no boundary was given".into());
    }
    let (name, scale, angle) = s.hatch.clone();
    s.add(EntityKind::Hatch(Box::new(Hatch::new(loops, &name, scale, angle))));
    Ok(())
}

fn region(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let props = set.first().and_then(|h| s.get(*h)).map(|e| e.props.clone());
    let curves = curves_of(s, &set);
    let regions = Region::from_curves(&curves, tol_of(s));
    if regions.is_empty() {
        return Err("the objects do not enclose any area".into());
    }
    for h in &set {
        s.remove(*h);
    }
    let n = regions.len();
    for r in regions {
        let mut e = Entity::with_props(EntityKind::Region(Box::new(r)), props.clone().unwrap_or_else(|| s.dwg.current_props()));
        e.handle = 0;
        s.add_entity(e);
    }
    s.msg(format!("{n} region(s) created"));
    Ok(())
}

fn boundary(s: &mut Session, inp: &mut Input) -> CmdResult {
    while let Some(p) = s.point_opt(inp, None)? {
        let r = boundary_at(&all_curves(s), p, tol_of(s)).ok_or_else(|| format!("no closed boundary around {},{}", p.x, p.y))?;
        for l in r.loops {
            s.add(EntityKind::Polyline { pl: l, width: 0.0, elevation: 0.0 });
        }
    }
    Ok(())
}

fn justification(t: &str) -> Option<(HAlign, VAlign)> {
    use HAlign as H;
    use VAlign as V;
    Some(match t.trim_start_matches('_').to_ascii_uppercase().as_str() {
        "L" | "LEFT" => (H::Left, V::Baseline),
        "C" | "CENTER" => (H::Center, V::Baseline),
        "R" | "RIGHT" => (H::Right, V::Baseline),
        "A" | "ALIGN" => (H::Aligned, V::Baseline),
        "M" | "MIDDLE" => (H::Middle, V::Baseline),
        "F" | "FIT" => (H::Fit, V::Baseline),
        "TL" => (H::Left, V::Top),
        "TC" => (H::Center, V::Top),
        "TR" => (H::Right, V::Top),
        "ML" => (H::Left, V::Middle),
        "MC" => (H::Center, V::Middle),
        "MR" => (H::Right, V::Middle),
        "BL" => (H::Left, V::Bottom),
        "BC" => (H::Center, V::Bottom),
        "BR" => (H::Right, V::Bottom),
        _ => return None,
    })
}

/// The placement prompts shared by TEXT and ATTDEF; the value is read by the caller.
fn text_placement(s: &mut Session, inp: &mut Input) -> Result<Text, String> {
    let mut style = s.dwg.header.textstyle.clone();
    let (mut ha, mut va) = (HAlign::Left, VAlign::Baseline);
    let p = loop {
        let t = s.need(inp, "the start point")?;
        match keyword(&t, &["Justify", "Style"]) {
            Some("Justify") => {
                let j = s.need(inp, "a justification")?;
                (ha, va) = justification(&j).ok_or_else(|| format!("unknown justification {j:?}"))?;
            }
            Some(_) => {
                let name = s.need(inp, "a style name")?;
                if !name.is_empty() {
                    if !s.dwg.text_styles.iter().any(|st| st.name.eq_ignore_ascii_case(&name)) {
                        return Err(format!("no text style named {name:?}"));
                    }
                    style = name;
                }
            }
            None => {
                // A justification typed straight away, as AutoCAD allows.
                if let Some(j) = justification(&t).filter(|_| t.len() <= 2 && parse_length(&t).is_none()) {
                    (ha, va) = j;
                    continue;
                }
                break s.point_from_token(&t, inp, None)?;
            }
        }
    };
    let st = s.dwg.text_style(&style).clone();
    let mut txt = Text::new(p, s.dwg.header.textsize, "");
    txt.style = st.name.clone();
    txt.width_factor = if st.width_factor > 0.0 { st.width_factor } else { 1.0 };
    txt.oblique = st.oblique;
    txt.halign = ha;
    txt.valign = va;
    if matches!(ha, HAlign::Aligned | HAlign::Fit) {
        let q = s.point(inp, Some(p))?;
        txt.align_pt = q;
        txt.rotation = (q - p).angle();
        if ha == HAlign::Fit || st.height == 0.0 {
            if ha == HAlign::Fit {
                txt.height = s.dist_opt(inp, Some(p))?.unwrap_or(s.dwg.header.textsize);
            }
        }
        if st.height > 0.0 {
            txt.height = st.height;
        }
        return Ok(txt);
    }
    txt.align_pt = p;
    if st.height > 0.0 {
        txt.height = st.height;
    } else {
        txt.height = s.dist_opt(inp, Some(p))?.unwrap_or(s.dwg.header.textsize);
        s.dwg.header.textsize = txt.height;
    }
    txt.rotation = s.angle_opt(inp, Some(p))?.unwrap_or(0.0);
    Ok(txt)
}

fn text(s: &mut Session, inp: &mut Input) -> CmdResult {
    let mut t = text_placement(s, inp)?;
    t.value = s.text_line(inp)?;
    if !t.value.is_empty() {
        s.add(EntityKind::Text(t));
    }
    Ok(())
}

fn mtext(s: &mut Session, inp: &mut Input) -> CmdResult {
    let a = s.point(inp, None)?;
    let mut height = s.dwg.header.textsize;
    let mut attach = 1u8;
    let mut rotation = 0.0;
    let mut style = s.dwg.header.textstyle.clone();
    let mut width: Option<f64> = None;
    let b = loop {
        let t = s.need(inp, "the opposite corner")?;
        match keyword(&t, &["Height", "Justify", "Rotation", "Style", "Width"]) {
            Some("Height") => height = s.dist(inp, Some(a))?,
            Some("Justify") => {
                let j = s.need(inp, "a justification")?;
                attach = match j.to_ascii_uppercase().as_str() {
                    "TL" => 1,
                    "TC" => 2,
                    "TR" => 3,
                    "ML" => 4,
                    "MC" => 5,
                    "MR" => 6,
                    "BL" => 7,
                    "BC" => 8,
                    "BR" => 9,
                    _ => return Err(format!("unknown justification {j:?}")),
                };
            }
            Some("Rotation") => rotation = s.angle_opt(inp, Some(a))?.unwrap_or(0.0),
            Some("Style") => style = s.need(inp, "a style name")?,
            Some(_) => {
                width = Some(s.dist(inp, Some(a))?);
                break None;
            }
            None => break Some(s.point_from_token(&t, inp, Some(a))?),
        }
    };
    let (at, w) = match b {
        Some(b) => {
            let (lo, hi) = (v2(a.x.min(b.x), a.y.min(b.y)), v2(a.x.max(b.x), a.y.max(b.y)));
            let col = (attach - 1) % 3;
            let row = (attach - 1) / 3;
            let x = [lo.x, (lo.x + hi.x) / 2.0, hi.x][col as usize];
            let y = [hi.y, (lo.y + hi.y) / 2.0, lo.y][row as usize];
            (v2(x, y), hi.x - lo.x)
        }
        None => (a, width.unwrap_or(0.0)),
    };
    let mut lines = Vec::new();
    loop {
        let l = s.text_line(inp)?;
        if l.is_empty() {
            break;
        }
        lines.push(l);
    }
    if lines.is_empty() {
        return Ok(());
    }
    let st = s.dwg.text_style(&style).name.clone();
    s.add(EntityKind::MText(MText { at, height, width: w, attach, rotation, value: lines.join("\\P"), style: st, line_spacing: 1.0 }));
    Ok(())
}

fn insert(s: &mut Session, inp: &mut Input, array: bool) -> CmdResult {
    let spec = s.need(inp, "a block name")?;
    let name = match spec.split_once('=') {
        Some((name, file)) => {
            let path = s.dir.join(file);
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let src = crate::io::dxf::read(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            for b in &src.blocks {
                if s.dwg.block(&b.name).is_none() && !b.name.starts_with('*') {
                    s.dwg.define_block(&b.name, b.base.xy(), b.entities.clone());
                }
            }
            for l in &src.layers {
                if s.dwg.layer(&l.name).is_none() {
                    s.dwg.layers.push(l.clone());
                }
            }
            let base = src.header.insbase.xy();
            s.dwg.define_block(name, base, src.entities.clone());
            name.to_string()
        }
        None => spec.clone(),
    };
    if s.dwg.block(&name).is_none() {
        return Err(format!("no block named {name:?}"));
    }
    let mut sx: Option<f64> = None;
    let mut sy: Option<f64> = None;
    let mut rot: Option<f64> = None;
    let at = loop {
        let t = s.need(inp, "the insertion point")?;
        match keyword(&t, &["Scale", "X", "Y", "Rotate"]) {
            Some("Scale") => {
                let v = s.real_opt(inp)?.unwrap_or(1.0);
                (sx, sy) = (Some(v), Some(v));
            }
            Some("X") => sx = s.real_opt(inp)?,
            Some("Y") => sy = s.real_opt(inp)?,
            Some(_) => rot = s.angle_opt(inp, None)?,
            None => break s.point_from_token(&t, inp, None)?,
        }
    };
    if sx.is_none() {
        let t = s.need(inp, "the X scale")?;
        sx = Some(if t.is_empty() || keyword(&t, &["XYZ"]).is_some() { 1.0 } else { parse_length(&t).ok_or_else(|| format!("number expected, got {t:?}"))? });
        if sy.is_none() {
            sy = Some(s.real_opt(inp)?.unwrap_or(sx.unwrap()));
        }
    }
    let sx = sx.unwrap();
    let sy = sy.unwrap_or(sx);
    if sx == 0.0 || sy == 0.0 {
        return Err("a scale factor cannot be zero".into());
    }
    let rot = match rot {
        Some(r) => r,
        None => s.angle_opt(inp, Some(at))?.unwrap_or(0.0),
    };
    let mut ins = Insert::new(&name, at);
    ins.scale = v3(sx, sy, 1.0);
    ins.rotation = rot;
    if array {
        let rows = s.int_opt(inp)?.unwrap_or(1).max(1) as u16;
        let cols = s.int_opt(inp)?.unwrap_or(1).max(1) as u16;
        if rows > 1 {
            ins.row_spacing = s.dist(inp, Some(at))?;
        }
        if cols > 1 {
            ins.col_spacing = s.dist(inp, Some(at))?;
        }
        ins.rows = rows;
        ins.cols = cols;
    }
    // Attribute values, one line each (Enter keeps the default).
    let block = s.dwg.block(&name).unwrap().clone();
    let x = Xform2::insert(block.base.xy(), at, sx, sy, rot);
    for e in &block.entities {
        if let EntityKind::AttDef(ad) = &e.kind {
            if ad.constant {
                continue;
            }
            let v = s.text_line(inp)?;
            let mut t = match EntityKind::Text(ad.text.clone()).transform(&x) {
                EntityKind::Text(t) => t,
                _ => ad.text.clone(),
            };
            if !v.is_empty() {
                t.value = v;
            }
            ins.attribs.push(Attrib { tag: ad.tag.clone(), text: t, invisible: ad.invisible });
        }
    }
    s.add(EntityKind::Insert(Box::new(ins)));
    Ok(())
}

fn block(s: &mut Session, inp: &mut Input) -> CmdResult {
    let name = s.need(inp, "a block name")?;
    if name.is_empty() || name.starts_with('*') || name.contains(['<', '>', '/', '\\', '"', ':', ';', '?', ',', '|', '=', '`']) {
        return Err(format!("invalid block name {name:?}"));
    }
    if s.dwg.block(&name).is_some() {
        let ans = s.need(inp, "Yes or No")?;
        if keyword(&ans, &["Yes"]).is_none() {
            return Ok(());
        }
    }
    let base = s.point(inp, None)?;
    let set = s.select(inp)?;
    if set.is_empty() {
        return Err("no objects selected".into());
    }
    let ents: Vec<Entity> = set.iter().filter_map(|h| s.remove(*h)).collect();
    s.dwg.define_block(&name, base, ents);
    Ok(())
}

fn attdef(s: &mut Session, inp: &mut Input) -> CmdResult {
    let (mut invisible, mut constant) = (false, false);
    loop {
        let t = s.need(inp, "attribute modes")?;
        match keyword(&t, &["Invisible", "Constant", "Verify", "Preset", "Lock", "Multiple"]) {
            Some("Invisible") => invisible = !invisible,
            Some("Constant") => constant = !constant,
            Some(_) => {}
            None if t.is_empty() => break,
            None => return Err(format!("unknown attribute mode {t:?}")),
        }
    }
    let tag = s.need(inp, "a tag")?;
    if tag.is_empty() || tag.contains(' ') {
        return Err("an attribute tag is one word".into());
    }
    let prompt = if constant { String::new() } else { s.text_line(inp)? };
    let default = s.text_line(inp)?;
    let mut t = text_placement(s, inp)?;
    t.value = default;
    s.add(EntityKind::AttDef(Box::new(AttDef { tag: tag.to_uppercase(), prompt, text: t, invisible, constant })));
    Ok(())
}
