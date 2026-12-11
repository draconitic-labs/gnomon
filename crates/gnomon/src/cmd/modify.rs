//! Editing commands.

use super::draw::all_curves;
use super::*;
use crate::model::explode::explode_once;
use std::f64::consts::TAU;

pub fn run(s: &mut Session, cmd: &str, inp: &mut Input) -> Result<bool, String> {
    match cmd {
        "ERASE" | "E" => {
            let set = s.select(inp)?;
            s.oops = set.iter().filter_map(|h| s.remove(*h)).collect();
        }
        "OOPS" => {
            for e in std::mem::take(&mut s.oops) {
                s.ents_mut().push(e);
            }
        }
        "MOVE" | "M" => move_copy(s, inp, false)?,
        "COPY" | "CO" | "CP" => move_copy(s, inp, true)?,
        "ROTATE" | "RO" => rotate(s, inp)?,
        "SCALE" | "SC" => scale(s, inp)?,
        "MIRROR" | "MI" => mirror(s, inp)?,
        "OFFSET" | "O" => offset_cmd(s, inp)?,
        "TRIM" | "TR" => trim_extend(s, inp, false)?,
        "EXTEND" | "EX" => trim_extend(s, inp, true)?,
        "FILLET" | "F" => corner(s, inp, false)?,
        "CHAMFER" | "CHA" => corner(s, inp, true)?,
        "BREAK" | "BR" => break_cmd(s, inp)?,
        "JOIN" | "J" => join_cmd(s, inp)?,
        "LENGTHEN" | "LEN" => lengthen_cmd(s, inp)?,
        "EXPLODE" | "X" => explode_cmd(s, inp)?,
        "ARRAY" | "AR" => array(s, inp)?,
        "STRETCH" | "S" => stretch(s, inp)?,
        "DIVIDE" | "DIV" => divide_measure(s, inp, false)?,
        "MEASURE" | "ME" => divide_measure(s, inp, true)?,
        "CHPROP" | "CHANGE" | "CH" => {
            let set = s.select(inp)?;
            if cmd != "CHPROP" {
                let t = s.need(inp, "Properties")?;
                if keyword(&t, &["Properties"]).is_none() {
                    return Err("only the Properties option of CHANGE is supported".into());
                }
            }
            change_props(s, inp, &set)?;
        }
        "MATCHPROP" | "MA" => {
            let (src, _) = s.pick_object(inp)?.ok_or("select a source object")?;
            let props = s.get(src).unwrap().props.clone();
            for h in s.select(inp)? {
                if let Some(e) = s.get_mut(h) {
                    e.props = props.clone();
                }
            }
        }
        "PEDIT" | "PE" => pedit(s, inp)?,
        _ => return Ok(false),
    }
    Ok(true)
}

/// Apply a transform to entities, in place or as copies.
fn transform_set(s: &mut Session, set: &[Handle], x: &Xform2, copy: bool) -> Vec<Handle> {
    let mirrtext = s.dwg.header.mirrtext;
    let mut out = Vec::new();
    for &h in set {
        let Some(e) = s.get(h).cloned() else { continue };
        let kind = if x.is_mirroring() && !mirrtext { readable_mirror(&s.dwg, &e, x) } else { e.kind.transform(x) };
        if copy {
            let mut c = e.clone();
            c.kind = kind;
            out.push(s.add_entity(c));
        } else {
            s.set_kind(h, kind);
            out.push(h);
        }
    }
    out
}

/// With MIRRTEXT off, text keeps reading forwards: its box moves to the mirrored place
/// without being reversed.
fn readable_mirror(dwg: &Drawing, e: &Entity, x: &Xform2) -> EntityKind {
    let rotation = match &e.kind {
        EntityKind::Text(t) => t.rotation,
        EntityKind::MText(m) => m.rotation,
        EntityKind::AttDef(a) => a.text.rotation,
        _ => return e.kind.transform(x),
    };
    let b = dwg.entity_bbox(e);
    let c = if b.is_empty() { Vec2::ZERO } else { b.center() };
    let mirrored = x.apply_vec(Vec2::from_angle(rotation)).angle();
    // The two unreversed readings of the mirrored box; keep the one nearer the original.
    let cands = [mirrored, mirrored + std::f64::consts::PI];
    let diff = |a: f64| {
        let d = norm_angle(a - rotation);
        d.min(TAU - d)
    };
    let new_rot = if diff(cands[0]) <= diff(cands[1]) { cands[0] } else { cands[1] };
    let xf = Xform2::translate(x.apply(c) - c) * Xform2::rotate_about(c, new_rot - rotation);
    e.kind.transform(&xf)
}

fn move_copy(s: &mut Session, inp: &mut Input, copy: bool) -> CmdResult {
    let set = s.select(inp)?;
    if set.is_empty() {
        return Ok(());
    }
    let t = s.need(inp, "the base point")?;
    let base = if keyword(&t, &["Displacement"]).is_some() { Vec2::ZERO } else { s.point_from_token(&t, inp, None)? };
    loop {
        let to = s.point_opt(inp, Some(base))?;
        let d = match to {
            Some(p) => p - base,
            // Enter at the second point: the base point is the displacement.
            None if !copy => base,
            None => break,
        };
        transform_set(s, &set, &Xform2::translate(d), copy);
        if !copy {
            break;
        }
    }
    Ok(())
}

fn rotate(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let base = s.point(inp, None)?;
    let mut copy = false;
    let angle = loop {
        let t = s.need(inp, "the rotation angle")?;
        match keyword(&t, &["Copy", "Reference"]) {
            Some("Copy") => copy = true,
            Some(_) => {
                let r = s.angle_opt(inp, Some(base))?.unwrap_or(0.0);
                let n = s.angle_opt(inp, Some(base))?.unwrap_or(0.0);
                break n - r;
            }
            None => {
                if let Some(a) = parse_angle(&t) {
                    break a;
                }
                let save = s.last;
                let p = s.point_from_token(&t, inp, Some(base))?;
                s.last = save;
                break (p - base).angle();
            }
        }
    };
    transform_set(s, &set, &Xform2::rotate_about(base, angle), copy);
    Ok(())
}

fn scale(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let base = s.point(inp, None)?;
    let mut copy = false;
    let f = loop {
        let t = s.need(inp, "the scale factor")?;
        match keyword(&t, &["Copy", "Reference"]) {
            Some("Copy") => copy = true,
            Some(_) => {
                let r = s.dist(inp, Some(base))?;
                let n = s.dist(inp, Some(base))?;
                if r == 0.0 {
                    return Err("the reference length cannot be zero".into());
                }
                break n / r;
            }
            None => break s.dist_from_token(&t, inp, Some(base))?,
        }
    };
    if f <= 0.0 {
        return Err("the scale factor must be positive".into());
    }
    transform_set(s, &set, &Xform2::scale_about(base, f), copy);
    Ok(())
}

fn mirror(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let a = s.point(inp, None)?;
    let b = s.point(inp, Some(a))?;
    if a.dist(b) < 1e-12 {
        return Err("the mirror line has no length".into());
    }
    let t = s.need(inp, "erase source objects")?;
    let erase = keyword(&t, &["Yes"]).is_some();
    transform_set(s, &set, &Xform2::mirror(a, b), !erase);
    Ok(())
}

fn tol_of(s: &Session) -> f64 {
    let b = s.dwg.extents();
    if b.is_empty() { 1e-9 } else { b.diag().max(1.0) * 1e-9 }
}

fn gap_type(s: &Session) -> GapType {
    match s.dwg.header.offsetgaptype {
        1 => GapType::Round,
        2 => GapType::Chamfer,
        _ => GapType::Extend,
    }
}

fn offset_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    let t = s.need(inp, "the offset distance")?;
    let through = if t.is_empty() {
        s.dwg.header.offsetdist < 0.0
    } else if keyword(&t, &["Through"]).is_some() {
        s.dwg.header.offsetdist = -1.0;
        true
    } else {
        let d = s.dist_from_token(&t, inp, None)?;
        if d <= 0.0 {
            return Err("the offset distance must be positive".into());
        }
        s.dwg.header.offsetdist = d;
        false
    };
    let tol = tol_of(s);
    loop {
        let Some((h, _)) = s.pick_object(inp)? else { break };
        let c = s.curve_of(h).ok_or("that object cannot be offset")?;
        let side = s.point(inp, None)?;
        let d = if through { c.closest(side).1.dist(side) } else { s.dwg.header.offsetdist };
        let signed = d * side_of(&c, side);
        let props = s.get(h).unwrap().props.clone();
        let z = match &s.get(h).unwrap().kind {
            EntityKind::Polyline { elevation, .. } => *elevation,
            _ => 0.0,
        };
        let pieces = offset_with(&c, signed, tol.max(d * 1e-9), gap_type(s));
        if pieces.is_empty() {
            return Err("the offset collapses the object".into());
        }
        for p in pieces {
            let mut kind = EntityKind::from_curve(&p, z);
            if let (EntityKind::Polyline { width, .. }, Some(EntityKind::Polyline { width: w0, .. })) = (&mut kind, s.get(h).map(|e| &e.kind)) {
                *width = *w0;
            }
            s.add_entity(Entity::with_props(kind, props.clone()));
        }
    }
    Ok(())
}

/// Replace an entity by curve pieces: the first keeps the handle, the rest are new.
fn replace_with(s: &mut Session, h: Handle, pieces: &[Curve2]) -> Vec<Handle> {
    let Some(e) = s.get(h).cloned() else { return Vec::new() };
    let (z, width) = match &e.kind {
        EntityKind::Polyline { elevation, width, .. } => (*elevation, *width),
        _ => (0.0, 0.0),
    };
    let kind_of = |c: &Curve2| {
        let mut k = EntityKind::from_curve(c, z);
        if let EntityKind::Polyline { width: w, .. } = &mut k {
            *w = width;
        }
        k
    };
    let mut out = Vec::new();
    match pieces.split_first() {
        None => {
            s.remove(h);
        }
        Some((first, rest)) => {
            s.set_kind(h, kind_of(first));
            out.push(h);
            for c in rest {
                out.push(s.add_entity(Entity::with_props(kind_of(c), e.props.clone())));
            }
        }
    }
    out
}

fn trim_extend(s: &mut Session, inp: &mut Input, extend_mode: bool) -> CmdResult {
    let mut edges = s.select(inp)?;
    let all = edges.is_empty();
    let tol = tol_of(s);
    loop {
        let t = s.need(inp, "an object to trim")?;
        if t.is_empty() {
            break;
        }
        if keyword(&t, &["eRase"]).is_some() {
            for h in s.select(inp)? {
                s.remove(h);
            }
            continue;
        }
        let pick = s.point_from_token(&t, inp, None)?;
        let h = s.pick(pick).ok_or_else(|| format!("no object at {t}"))?;
        let c = s.curve_of(h).ok_or("that object cannot be trimmed or extended")?;
        let cutters: Vec<Curve2> = if all {
            let own = s.get(h).and_then(|e| e.kind.curve());
            all_curves(s).into_iter().filter(|k| Some(k) != own.as_ref()).collect()
        } else {
            edges.iter().filter(|e| **e != h).filter_map(|e| s.get(*e)).flat_map(|e| expand(&s.dwg, e, &Xform2::IDENTITY, 0)).filter_map(|p| p.kind.curve()).collect()
        };
        if extend_mode {
            let n = extend(&c, &cutters, pick, tol).ok_or("the object does not meet a boundary edge")?;
            replace_with(s, h, &[n]);
        } else {
            let pieces = trim(&c, &cutters, pick, tol).ok_or("the object does not cross a cutting edge")?;
            let new = replace_with(s, h, &pieces);
            if edges.contains(&h) {
                edges.extend(new.into_iter().filter(|n| *n != h));
            }
        }
    }
    Ok(())
}

fn corner(s: &mut Session, inp: &mut Input, chamfer_mode: bool) -> CmdResult {
    let tol = tol_of(s);
    let (h1, p1) = loop {
        let t = s.need(inp, "the first object")?;
        if t.is_empty() {
            return Ok(());
        }
        match keyword(&t, &["Radius", "Distance", "Polyline", "Angle"]) {
            Some("Radius") if !chamfer_mode => s.dwg.header.filletrad = s.dist(inp, None)?,
            Some("Distance") if chamfer_mode => {
                s.dwg.header.chamfera = s.dist(inp, None)?;
                s.dwg.header.chamferb = s.dist_opt(inp, None)?.unwrap_or(s.dwg.header.chamfera);
            }
            Some("Angle") if chamfer_mode => {
                let d = s.dist(inp, None)?;
                let a = s.angle_opt(inp, None)?.ok_or("an angle is required")?;
                s.dwg.header.chamfera = d;
                s.dwg.header.chamferb = d * a.tan();
            }
            Some("Polyline") => {
                let (h, _) = s.pick_object(inp)?.ok_or("select a polyline")?;
                let Some(EntityKind::Polyline { pl, width, elevation }) = s.get(h).map(|e| e.kind.clone()) else {
                    return Err("that object is not a polyline".into());
                };
                let pl = if chamfer_mode { chamfer_polyline(&pl, s.dwg.header.chamfera, s.dwg.header.chamferb) } else { fillet_polyline(&pl, s.dwg.header.filletrad) };
                s.set_kind(h, EntityKind::Polyline { pl, width, elevation });
                return Ok(());
            }
            Some(k) => return Err(format!("option {k} does not apply here")),
            None => {
                let p = s.point_from_token(&t, inp, None)?;
                break (s.pick(p).ok_or_else(|| format!("no object at {t}"))?, p);
            }
        }
    };
    let (h2, p2) = s.pick_object(inp)?.ok_or("select the second object")?;
    if h1 == h2 {
        return Err("select two different objects".into());
    }
    let c1 = s.curve_of(h1).ok_or("the first object is not a line or arc")?;
    let c2 = s.curve_of(h2).ok_or("the second object is not a line or arc")?;
    let res = if chamfer_mode { chamfer(&c1, p1, &c2, p2, s.dwg.header.chamfera, s.dwg.header.chamferb, tol) } else { fillet(&c1, p1, &c2, p2, s.dwg.header.filletrad, tol) }
        .ok_or("the objects cannot be joined with that corner")?;
    replace_with(s, h1, &[res.first]);
    replace_with(s, h2, &[res.second]);
    if let Some(j) = res.joint {
        let props = s.get(h1).unwrap().props.clone();
        s.add_entity(Entity::with_props(EntityKind::from_curve(&j, 0.0), props));
    }
    Ok(())
}

fn break_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    let (h, mut p1) = s.pick_object(inp)?.ok_or("select an object")?;
    let c = s.curve_of(h).ok_or("that object cannot be broken")?;
    let t = s.need(inp, "the second break point")?;
    if keyword(&t, &["First"]).is_some() {
        p1 = s.point(inp, None)?;
    }
    let p2 = if keyword(&t, &["First"]).is_some() { s.point(inp, Some(p1))? } else { s.point_from_token(&t, inp, Some(p1))? };
    let pieces = break_between(&c, c.closest(p1).1, c.closest(p2).1);
    replace_with(s, h, &pieces);
    Ok(())
}

fn join_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    if set.len() < 2 {
        return Err("select at least two objects".into());
    }
    let props = s.get(set[0]).unwrap().props.clone();
    let curves: Vec<Curve2> = set.iter().filter_map(|h| s.curve_of(*h)).collect();
    if curves.len() != set.len() {
        return Err("only lines, arcs, polylines and curves can be joined".into());
    }
    let joined = join(&curves, tol_of(s).max(1e-9));
    for h in &set {
        s.remove(*h);
    }
    for pl in joined {
        let kind = if pl.n_segs() == 1 && !pl.closed {
            match pl.seg(0) {
                Seg::Line(l) => EntityKind::from_curve(&Curve2::Line(l), 0.0),
                Seg::Arc(a) => EntityKind::from_curve(&Curve2::Arc(a), 0.0),
            }
        } else {
            EntityKind::Polyline { pl, width: 0.0, elevation: 0.0 }
        };
        s.add_entity(Entity::with_props(kind, props.clone()));
    }
    Ok(())
}

fn lengthen_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    enum Mode {
        Delta(f64),
        Percent(f64),
        Total(f64),
    }
    let mut mode: Option<Mode> = None;
    loop {
        let t = s.need(inp, "an object")?;
        if t.is_empty() {
            break;
        }
        match keyword(&t, &["DElta", "Percent", "Total"]) {
            Some("DElta") => mode = Some(Mode::Delta(s.dist(inp, None)?)),
            Some("Percent") => mode = Some(Mode::Percent(s.real_opt(inp)?.ok_or("a percentage is required")?)),
            Some(_) => mode = Some(Mode::Total(s.dist(inp, None)?)),
            None => {
                let pick = s.point_from_token(&t, inp, None)?;
                let h = s.pick(pick).ok_or_else(|| format!("no object at {t}"))?;
                let c = s.curve_of(h).ok_or("that object cannot be lengthened")?;
                let len = c.len();
                match &mode {
                    None => s.msg(format!("Current length: {}", fmt_num(len))),
                    Some(m) => {
                        let delta = match m {
                            Mode::Delta(d) => *d,
                            Mode::Percent(p) => len * (p / 100.0 - 1.0),
                            Mode::Total(t) => t - len,
                        };
                        let n = lengthen(&c, delta, pick).ok_or("that object cannot be lengthened by that amount")?;
                        replace_with(s, h, &[n]);
                    }
                }
            }
        }
    }
    Ok(())
}

pub fn fmt_num(v: f64) -> String {
    let s = format!("{v:.4}");
    s
}

fn explode_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let mut n = 0;
    for h in set {
        let Some(e) = s.get(h).cloned() else { continue };
        if let Some(parts) = explode_once(&s.dwg, &e) {
            s.remove(h);
            for p in parts {
                s.add_entity(p);
            }
            n += 1;
        }
    }
    if n == 0 {
        return Err("none of the objects can be exploded".into());
    }
    Ok(())
}

/// The reference point that polar arrays move without rotating.
fn ref_point(s: &Session, e: &Entity) -> Vec2 {
    match &e.kind {
        EntityKind::Circle { c, .. } | EntityKind::Arc { c, .. } => c.xy(),
        EntityKind::Insert(i) => i.at.xy(),
        EntityKind::Text(t) => t.at,
        EntityKind::MText(m) => m.at,
        EntityKind::Line { a, .. } => a.xy(),
        _ => {
            let b = s.dwg.entity_bbox(e);
            if b.is_empty() { Vec2::ZERO } else { b.center() }
        }
    }
}

fn array(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let t = s.need(inp, "Rectangular or Polar")?;
    if keyword(&t, &["Polar"]).is_some() {
        let c = s.point(inp, None)?;
        let n = s.int_opt(inp)?.ok_or("the number of items is required")?;
        if n < 2 {
            return Err("an array needs at least two items".into());
        }
        let fill = s.angle_opt(inp, Some(c))?.unwrap_or(TAU);
        let rot_t = s.need(inp, "rotate arrayed objects")?;
        let rotate_items = keyword(&rot_t, &["No"]).is_none();
        let step = if (fill.abs() - TAU).abs() < 1e-9 { fill / n as f64 } else { fill / (n - 1) as f64 };
        for k in 1..n {
            let a = step * k as f64;
            if rotate_items {
                transform_set(s, &set, &Xform2::rotate_about(c, a), true);
            } else {
                for &h in &set {
                    let Some(e) = s.get(h).cloned() else { continue };
                    let r = ref_point(s, &e);
                    let d = Xform2::rotate_about(c, a).apply(r) - r;
                    transform_set(s, &[h], &Xform2::translate(d), true);
                }
            }
        }
    } else {
        let rows = s.int_opt(inp)?.unwrap_or(1).max(1);
        let cols = s.int_opt(inp)?.unwrap_or(1).max(1);
        let dy = if rows > 1 { s.dist(inp, None)? } else { 0.0 };
        let dx = if cols > 1 { s.dist(inp, None)? } else { 0.0 };
        for r in 0..rows {
            for c in 0..cols {
                if r == 0 && c == 0 {
                    continue;
                }
                transform_set(s, &set, &Xform2::translate(v2(dx * c as f64, dy * r as f64)), true);
            }
        }
    }
    Ok(())
}

fn stretch(s: &mut Session, inp: &mut Input) -> CmdResult {
    s.last_window = None;
    let set = s.select(inp)?;
    let win = s.last_window.clone().ok_or("select the objects to stretch with a crossing window or polygon")?;
    let base = s.point(inp, None)?;
    let to = s.point_opt(inp, Some(base))?;
    let d = match to {
        Some(p) => p - base,
        None => base,
    };
    let inside = |p: Vec2| winding_number(&win, p) != 0;
    let mv = |p: Vec2| if inside(p) { p + d } else { p };
    let mv3 = |p: Vec3| if inside(p.xy()) { p + d.to3(0.0) } else { p };
    for h in set {
        let Some(e) = s.get(h).cloned() else { continue };
        let kind = match e.kind {
            EntityKind::Line { a, b } => EntityKind::Line { a: mv3(a), b: mv3(b) },
            EntityKind::Polyline { mut pl, width, elevation } => {
                for v in pl.verts.iter_mut() {
                    v.p = mv(v.p);
                }
                EntityKind::Polyline { pl, width, elevation }
            }
            EntityKind::Polyline3d { pts, closed } => EntityKind::Polyline3d { pts: pts.into_iter().map(mv3).collect(), closed },
            EntityKind::Solid2d { pts } => EntityKind::Solid2d { pts: pts.map(mv) },
            EntityKind::Face3d { pts } => EntityKind::Face3d { pts: pts.map(mv3) },
            EntityKind::Dimension(mut dm) => {
                for p in [&mut dm.def, &mut dm.p13, &mut dm.p14, &mut dm.p15, &mut dm.p16] {
                    *p = mv(*p);
                }
                if dm.text_user {
                    dm.text_mid = mv(dm.text_mid);
                }
                dm.block.clear();
                EntityKind::Dimension(dm)
            }
            EntityKind::Leader(mut l) => {
                for p in l.pts.iter_mut() {
                    *p = mv(*p);
                }
                EntityKind::Leader(l)
            }
            EntityKind::Arc { c, r, start, end } => {
                // Arcs move whole when both ends are inside the window.
                let a = Vec2::polar(c.xy(), r, start);
                let b = Vec2::polar(c.xy(), r, end);
                if inside(a) && inside(b) { e.kind.transform(&Xform2::translate(d)) } else { EntityKind::Arc { c, r, start, end } }
            }
            other => {
                let r = ref_point(s, &Entity { handle: 0, props: e.props.clone(), kind: other.clone() });
                if inside(r) { other.transform(&Xform2::translate(d)) } else { other }
            }
        };
        s.set_kind(h, kind);
    }
    Ok(())
}

fn divide_measure(s: &mut Session, inp: &mut Input, measure_mode: bool) -> CmdResult {
    let (h, pick) = s.pick_object(inp)?.ok_or("select an object")?;
    let mut c = s.curve_of(h).ok_or("that object cannot be divided")?;
    let pts = if measure_mode {
        // MEASURE starts from the end nearest the pick.
        if !c.is_closed() && pick.dist(c.end()) < pick.dist(c.start()) {
            c = c.reversed();
        }
        let step = s.dist(inp, None)?;
        measure(&c, step)
    } else {
        let n = s.int_opt(inp)?.ok_or("the number of segments is required")?;
        if !(2..=32767).contains(&n) {
            return Err("divide into 2 to 32767 segments".into());
        }
        divide(&c, n as usize)
    };
    for p in pts {
        s.add(EntityKind::Point { p: p.to3(0.0), angle: 0.0 });
    }
    Ok(())
}

fn change_props(s: &mut Session, inp: &mut Input, set: &[Handle]) -> CmdResult {
    loop {
        let t = s.need(inp, "a property")?;
        if t.is_empty() {
            break;
        }
        let opt = keyword(&t, &["Color", "LAyer", "LType", "ltScale", "LWeight"]).ok_or_else(|| format!("unknown property {t:?}"))?;
        let v = s.need(inp, "a value")?;
        for &h in set {
            let layer_exists = s.dwg.layer(&v).is_some();
            let lt_exists = v.eq_ignore_ascii_case("ByLayer") || v.eq_ignore_ascii_case("ByBlock") || s.dwg.linetype(&v).is_some();
            let Some(e) = s.get_mut(h) else { continue };
            match opt {
                "Color" => e.props.color = Color::parse(&v).ok_or_else(|| format!("unknown colour {v:?}"))?,
                "LAyer" => {
                    if !layer_exists {
                        return Err(format!("no layer named {v:?}"));
                    }
                    e.props.layer = v.clone();
                }
                "LType" => {
                    if !lt_exists {
                        return Err(format!("linetype {v:?} is not loaded"));
                    }
                    e.props.linetype = v.clone();
                }
                "ltScale" => e.props.ltscale = parse_length(&v).ok_or_else(|| format!("bad scale {v:?}"))?,
                _ => e.props.lineweight = super::annot::parse_lineweight(&v)?,
            }
        }
    }
    Ok(())
}

fn pedit(s: &mut Session, inp: &mut Input) -> CmdResult {
    let (h, _) = s.pick_object(inp)?.ok_or("select a polyline")?;
    let kind = s.get(h).unwrap().kind.clone();
    if !matches!(kind, EntityKind::Polyline { .. }) {
        let c = match &kind {
            EntityKind::Line { .. } | EntityKind::Arc { .. } => kind.curve().unwrap(),
            _ => return Err("that object is not a polyline, line or arc".into()),
        };
        let t = s.need(inp, "turn it into a polyline")?;
        if keyword(&t, &["No"]).is_some() {
            return Ok(());
        }
        let seg = match c {
            Curve2::Line(l) => Seg::Line(l),
            Curve2::Arc(a) => Seg::Arc(a),
            _ => unreachable!(),
        };
        s.set_kind(h, EntityKind::Polyline { pl: Polyline2::from_segs(&[seg], false), width: 0.0, elevation: 0.0 });
    }
    loop {
        let t = s.need(inp, "an option")?;
        if t.is_empty() || keyword(&t, &["eXit"]).is_some() {
            break;
        }
        let Some(EntityKind::Polyline { mut pl, mut width, elevation }) = s.get(h).map(|e| e.kind.clone()) else { break };
        match keyword(&t, &["Close", "Open", "Join", "Width", "Decurve", "Reverse"]) {
            Some("Close") => pl.closed = true,
            Some("Open") => pl.closed = false,
            Some("Join") => {
                let set = s.select(inp)?;
                let mut curves = vec![Curve2::Poly(pl.clone())];
                let mut used = Vec::new();
                for o in set.into_iter().filter(|o| *o != h) {
                    if let Some(c) = s.curve_of(o) {
                        curves.push(c);
                        used.push(o);
                    }
                }
                let joined = join(&curves, tol_of(s).max(1e-9));
                // Keep the chain that contains the original polyline; others stay separate.
                let start = pl.start();
                let Some(main) = joined.iter().find(|j| j.verts.iter().any(|v| v.p.approx_eq(start, 1e-9))) else {
                    return Err("nothing could be joined".into());
                };
                let main_curve = Curve2::Poly(main.clone());
                let joined_in: Vec<Handle> = used.iter().copied().filter(|o| s.curve_of(*o).is_some_and(|c| main_curve.closest(c.at(c.t_max() * 0.5)).1.dist(c.at(c.t_max() * 0.5)) < 1e-6)).collect();
                for o in joined_in {
                    s.remove(o);
                }
                pl = main.clone();
            }
            Some("Width") => width = s.dist(inp, None)?,
            Some("Decurve") => {
                for v in pl.verts.iter_mut() {
                    v.bulge = 0.0;
                }
            }
            Some(_) => pl = pl.reversed(),
            None => return Err(format!("unknown PEDIT option {t:?}")),
        }
        s.set_kind(h, EntityKind::Polyline { pl, width, elevation });
    }
    Ok(())
}
