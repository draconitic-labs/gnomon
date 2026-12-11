//! Dimensions, leaders, layers and styles, settings, inquiry, files and layouts.

use super::modify::fmt_num;
use super::*;
use crate::io::dxf;
use crate::model::dim;
use crate::model::units::{AngleUnits, LinearUnits, format_angle, format_length};
use std::f64::consts::{FRAC_PI_2, TAU};

pub fn run(s: &mut Session, cmd: &str, inp: &mut Input) -> Result<bool, String> {
    match cmd {
        "DIMLINEAR" | "DLI" | "DIMLIN" => dim_linear(s, inp, false)?,
        "DIMALIGNED" | "DAL" | "DIMALI" => dim_linear(s, inp, true)?,
        "DIMRADIUS" | "DRA" | "DIMRAD" => dim_radial(s, inp, false)?,
        "DIMDIAMETER" | "DDI" | "DIMDIA" => dim_radial(s, inp, true)?,
        "DIMANGULAR" | "DAN" | "DIMANG" => dim_angular(s, inp)?,
        "DIMORDINATE" | "DOR" | "DIMORD" => dim_ordinate(s, inp)?,
        "DIMBASELINE" | "DBA" | "DIMBASE" => dim_chain(s, inp, true)?,
        "DIMCONTINUE" | "DCO" | "DIMCONT" => dim_chain(s, inp, false)?,
        "LEADER" | "LEAD" | "LE" | "QLEADER" => leader(s, inp)?,
        "LAYER" | "LA" => layer(s, inp)?,
        "COLOR" | "COL" | "COLOUR" => {
            let v = s.need(inp, "a colour")?;
            if !v.is_empty() {
                s.dwg.header.cecolor = Color::parse(&v).ok_or_else(|| format!("unknown colour {v:?}"))?;
            }
        }
        "LINETYPE" | "LT" => linetype(s, inp)?,
        "LWEIGHT" | "LW" => {
            let v = s.need(inp, "a lineweight")?;
            if !v.is_empty() {
                s.dwg.header.celweight = parse_lineweight(&v)?;
            }
        }
        "STYLE" | "ST" => style(s, inp)?,
        "DIMSTYLE" | "D" => dimstyle(s, inp)?,
        "UNITS" | "UN" => units(s, inp)?,
        "LIMITS" => {
            let t = s.need(inp, "the lower-left corner")?;
            if keyword(&t, &["ON", "OFF"]).is_none() {
                let lo = if t.is_empty() { s.dwg.header.limmin } else { s.point_from_token(&t, inp, None)? };
                let hi = s.point_opt(inp, Some(lo))?.unwrap_or(s.dwg.header.limmax);
                s.dwg.header.limmin = lo;
                s.dwg.header.limmax = hi;
            }
        }
        "SETVAR" | "SET" => {
            let name = s.need(inp, "a variable name")?;
            let v = s.need(inp, "a value")?;
            setvar(s, &name.to_ascii_uppercase(), &v)?;
        }
        "DIST" | "DI" => {
            let a = s.point(inp, None)?;
            let b = s.point(inp, Some(a))?;
            let d = b - a;
            let au = AngleUnits::from_code(s.dwg.header.aunits);
            s.msg(format!(
                "Distance = {}, Angle in XY Plane = {}, Delta X = {}, Delta Y = {}",
                flen(s, d.len()),
                format_angle(norm_angle(d.angle()), au, s.dwg.header.auprec as usize, false),
                flen(s, d.x),
                flen(s, d.y)
            ));
        }
        "ID" => {
            let p = s.point(inp, None)?;
            s.msg(format!("X = {}     Y = {}     Z = {}", flen(s, p.x), flen(s, p.y), flen(s, 0.0)));
        }
        "AREA" | "AA" => area(s, inp)?,
        "LIST" | "LI" | "LS" => {
            let set = s.select(inp)?;
            for h in set {
                let line = describe(s, h);
                s.msg(line);
            }
        }
        "MASSPROP" => massprop(s, inp)?,
        "SAVE" | "SAVEAS" | "QSAVE" | "EXPORT" => save_cmd(s, inp, cmd)?,
        "PLOT" | "PRINT" => plot_cmd(s, inp)?,
        "OPEN" => {
            let f = s.need(inp, "a file name")?;
            let path = s.dir.join(&f);
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            s.dwg = dxf::read(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            s.space = Space::Model;
            s.active_vp = None;
        }
        "NEW" => {
            s.dwg = Drawing::new();
            s.space = Space::Model;
            s.active_vp = None;
        }
        "SCRIPT" | "SCR" => {
            let f = s.need(inp, "a script file")?;
            let path = s.dir.join(&f);
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            s.depth += 1;
            if s.depth > 8 {
                s.depth -= 1;
                return Err("scripts nest too deeply".into());
            }
            let r = s.run_script(&text);
            s.depth -= 1;
            r?;
        }
        "LAYOUT" => layout(s, inp)?,
        "MODEL" | "TILEMODE" => {
            if cmd == "TILEMODE" {
                let v = s.need(inp, "0 or 1")?;
                if v == "0" {
                    if s.dwg.layouts.is_empty() {
                        s.dwg.layouts.push(Layout::new("Layout1", 420.0, 297.0));
                    }
                    s.space = Space::Layout(0);
                    return Ok(true);
                }
            }
            s.space = Space::Model;
            s.active_vp = None;
        }
        "MVIEW" | "MV" => mview(s, inp)?,
        "MSPACE" | "MS" => {
            let Space::Layout(i) = s.space else { return Err("MSPACE works in a layout".into()) };
            if s.dwg.layouts[i].viewports.is_empty() {
                return Err("the layout has no viewports".into());
            }
            s.active_vp = Some(0);
        }
        "PSPACE" | "PS" => s.active_vp = None,
        "ZOOM" | "Z" => zoom(s, inp)?,
        "PAN" | "P" | "REGEN" | "RE" | "REGENALL" | "REA" | "REDRAW" | "R" => {}
        "PURGE" | "PU" => {
            // -PURGE: object type, names, verify; everything unused is purged.
            let _ = s.need(inp, "the type to purge")?;
            let _ = s.need(inp, "names")?;
            let _ = s.need(inp, "verify")?;
            let n = s.dwg.purge();
            s.msg(format!("{n} unused item(s) purged"));
        }
        "ECHO" | "PROMPT" => {
            let t = s.text_line(inp)?;
            s.msg(t);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn flen(s: &Session, v: f64) -> String {
    format_length(v, LinearUnits::from_code(s.dwg.header.lunits), s.dwg.header.luprec as usize, false)
}

pub fn parse_lineweight(v: &str) -> Result<i16, String> {
    match v.to_ascii_uppercase().as_str() {
        "BYLAYER" => Ok(-1),
        "BYBLOCK" => Ok(-2),
        "DEFAULT" => Ok(-3),
        _ => {
            let mm: f64 = v.parse().map_err(|_| format!("bad lineweight {v:?}"))?;
            // Millimetres (0.25) or hundredths (25).
            let h = if mm < 3.0 && v.contains('.') { mm * 100.0 } else { mm };
            const VALID: [i16; 24] = [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];
            let h = h.round() as i16;
            VALID.contains(&h).then_some(h).ok_or_else(|| format!("{v} is not a standard lineweight"))
        }
    }
}

// ---------------------------------------------------------------- dimensions

/// Text and text-angle options shared by the dimension commands, then the location point.
fn dim_location(s: &mut Session, inp: &mut Input, d: &mut Dimension, extra: &[&'static str]) -> Result<(Vec2, Option<&'static str>), String> {
    let mut opts: Vec<&'static str> = vec!["Mtext", "Text", "Angle"];
    opts.extend_from_slice(extra);
    loop {
        let t = s.need(inp, "the dimension line location")?;
        match keyword(&t, &opts) {
            Some("Mtext") | Some("Text") => d.text = s.text_line(inp)?,
            Some("Angle") => d.text_rotation = s.angle_opt(inp, None)?.unwrap_or(0.0),
            Some(k) if extra.contains(&k) => return Ok((Vec2::ZERO, extra.iter().copied().find(|e| *e == k))),
            _ => return Ok((s.point_from_token(&t, inp, None)?, None)),
        }
    }
}

fn finish_dim(s: &mut Session, mut d: Dimension) -> Handle {
    d.style = s.dwg.header.dimstyle.clone();
    let (_, mid) = dim::graphics(&s.dwg, &d);
    d.text_mid = mid;
    let h = s.add(EntityKind::Dimension(Box::new(d)));
    s.last_dim = Some(h);
    h
}

fn linear_def(rotation: f64, loc: Vec2, p14: Vec2) -> Vec2 {
    let u = Vec2::from_angle(rotation);
    loc + u * (p14 - loc).dot(u)
}

fn dim_linear(s: &mut Session, inp: &mut Input, aligned: bool) -> CmdResult {
    let t = s.need(inp, "the first extension line origin")?;
    let (p13, p14) = if t.is_empty() {
        let (h, _) = s.pick_object(inp)?.ok_or("select an object to dimension")?;
        let c = s.curve_of(h).ok_or("that object cannot be dimensioned")?;
        match c {
            Curve2::Arc(a) if a.is_full() => (a.c - v2(a.r, 0.0), a.c + v2(a.r, 0.0)),
            _ => (c.start(), c.end()),
        }
    } else {
        let a = s.point_from_token(&t, inp, None)?;
        (a, s.point(inp, Some(a))?)
    };
    if p13.dist(p14) < 1e-12 {
        return Err("the extension line origins coincide".into());
    }
    let mut d = Dimension::new(DimKind::Aligned);
    d.p13 = p13;
    d.p14 = p14;
    let mut forced: Option<f64> = None;
    let loc = if aligned {
        dim_location(s, inp, &mut d, &[])?.0
    } else {
        loop {
            let (p, k) = dim_location(s, inp, &mut d, &["Horizontal", "Vertical", "Rotated"])?;
            match k {
                Some("Horizontal") => forced = Some(0.0),
                Some("Vertical") => forced = Some(FRAC_PI_2),
                Some(_) => forced = Some(s.angle_opt(inp, None)?.unwrap_or(0.0)),
                None => break p,
            }
        }
    };
    if aligned {
        let n = (p14 - p13).norm().perp();
        d.def = p14 + n * (loc - p14).dot(n);
    } else {
        let rot = forced.unwrap_or_else(|| {
            let (lo, hi) = (v2(p13.x.min(p14.x), p13.y.min(p14.y)), v2(p13.x.max(p14.x), p13.y.max(p14.y)));
            let out = |v: f64, a: f64, b: f64| {
                if v < a {
                    a - v
                } else if v > b {
                    v - b
                } else {
                    0.0
                }
            };
            if out(loc.y, lo.y, hi.y) >= out(loc.x, lo.x, hi.x) { 0.0 } else { FRAC_PI_2 }
        });
        d.kind = DimKind::Linear { rotation: rot };
        d.def = linear_def(rot, loc, p14);
    }
    finish_dim(s, d);
    Ok(())
}

fn dim_radial(s: &mut Session, inp: &mut Input, diameter: bool) -> CmdResult {
    let (h, pick) = s.pick_object(inp)?.ok_or("select an arc or circle")?;
    let a = match s.curve_of(h) {
        Some(Curve2::Arc(a)) => a,
        // An arc segment of a polyline: the segment nearest the pick.
        Some(Curve2::Poly(pl)) => match pl.segs().min_by(|x, y| x.closest(pick).1.dist(pick).partial_cmp(&y.closest(pick).1.dist(pick)).unwrap()) {
            Some(Seg::Arc(a)) => a,
            _ => return Err("select an arc or circle".into()),
        },
        _ => return Err("select an arc or circle".into()),
    };
    let mut d = Dimension::new(if diameter { DimKind::Diameter } else { DimKind::Radius });
    let (loc, _) = dim_location(s, inp, &mut d, &[])?;
    let u = if loc.dist(a.c) > 1e-12 { (loc - a.c).norm() } else { Vec2::X };
    if diameter {
        d.p15 = a.c + u * a.r;
        d.def = a.c - u * a.r;
    } else {
        d.def = a.c;
        d.p15 = a.c + u * a.r;
    }
    finish_dim(s, d);
    Ok(())
}

fn dim_angular(s: &mut Session, inp: &mut Input) -> CmdResult {
    let t = s.need(inp, "an arc, circle or line")?;
    let mut d;
    if t.is_empty() {
        let v = s.point(inp, None)?;
        let a = s.point(inp, Some(v))?;
        let b = s.point(inp, Some(v))?;
        d = Dimension::new(DimKind::Angular3p);
        (d.p15, d.p13, d.p14) = (v, a, b);
    } else {
        let pick = s.point_from_token(&t, inp, None)?;
        let h = s.pick(pick).ok_or_else(|| format!("no object at {t}"))?;
        match s.curve_of(h) {
            Some(Curve2::Arc(a)) if a.is_full() => {
                let b = s.point(inp, Some(a.c))?;
                d = Dimension::new(DimKind::Angular3p);
                (d.p15, d.p13, d.p14) = (a.c, a.closest(pick).1, Vec2::polar(a.c, a.r, (b - a.c).angle()));
            }
            Some(Curve2::Arc(a)) => {
                d = Dimension::new(DimKind::Angular3p);
                (d.p15, d.p13, d.p14) = (a.c, a.start(), a.end());
            }
            Some(Curve2::Line(l1)) => {
                let (h2, _) = s.pick_object(inp)?.ok_or("select the second line")?;
                let Some(Curve2::Line(l2)) = s.curve_of(h2) else { return Err("the second object is not a line".into()) };
                if l1.dir().norm().cross(l2.dir().norm()).abs() < 1e-12 {
                    return Err("the lines are parallel".into());
                }
                d = Dimension::new(DimKind::Angular);
                (d.p13, d.p14, d.p15, d.def) = (l1.a, l1.b, l2.a, l2.b);
            }
            _ => return Err("select an arc, circle or line".into()),
        }
    }
    let (loc, _) = dim_location(s, inp, &mut d, &[])?;
    if d.kind == DimKind::Angular {
        d.p16 = loc;
    } else {
        d.def = loc;
    }
    finish_dim(s, d);
    Ok(())
}

fn dim_ordinate(s: &mut Session, inp: &mut Input) -> CmdResult {
    let feature = s.point(inp, None)?;
    let mut d = Dimension::new(DimKind::Ordinate { x: true });
    d.p13 = feature;
    let mut forced: Option<bool> = None;
    let end = loop {
        let (p, k) = dim_location(s, inp, &mut d, &["Xdatum", "Ydatum"])?;
        match k {
            Some("Xdatum") => forced = Some(true),
            Some(_) => forced = Some(false),
            None => break p,
        }
    };
    let delta = end - feature;
    // A leader that runs mostly vertically labels the X coordinate.
    let x = forced.unwrap_or(delta.y.abs() >= delta.x.abs());
    d.kind = DimKind::Ordinate { x };
    d.def = Vec2::ZERO;
    d.p14 = end;
    finish_dim(s, d);
    Ok(())
}

fn dim_chain(s: &mut Session, inp: &mut Input, baseline: bool) -> CmdResult {
    let mut base_h = s.last_dim.filter(|h| s.get(*h).is_some());
    loop {
        let t = s.need(inp, "the second extension line origin")?;
        if t.is_empty() && base_h.is_some() {
            break;
        }
        if t.is_empty() || keyword(&t, &["Select"]).is_some() {
            let (h, _) = s.pick_object(inp)?.ok_or("select a base dimension")?;
            if !matches!(s.get(h).map(|e| &e.kind), Some(EntityKind::Dimension(_))) {
                return Err("that object is not a dimension".into());
            }
            base_h = Some(h);
            continue;
        }
        let bh = base_h.ok_or("there is no dimension to continue from")?;
        let Some(EntityKind::Dimension(b)) = s.get(bh).map(|e| e.kind.clone()) else { return Err("the base dimension is gone".into()) };
        let rot = match b.kind {
            DimKind::Linear { rotation } => rotation,
            DimKind::Aligned => (b.p14 - b.p13).angle(),
            _ => return Err("only linear and aligned dimensions can be continued".into()),
        };
        let p = s.point_from_token(&t, inp, None)?;
        let u = Vec2::from_angle(rot);
        let n = u.perp();
        let mut d = Dimension::new(DimKind::Linear { rotation: rot });
        if baseline {
            let ds = s.dwg.dim_style(&b.style);
            let step = s.dimdli * if ds.dimscale > 0.0 { ds.dimscale } else { 1.0 };
            let side = if (b.def - b.p13).dot(n) >= 0.0 { 1.0 } else { -1.0 };
            let line_pt = b.def + n * side * step;
            d.p13 = b.p13;
            d.p14 = p;
            d.def = line_pt + u * (p - line_pt).dot(u);
        } else {
            d.p13 = b.p14;
            d.p14 = p;
            d.def = b.def + u * (p - b.def).dot(u);
        }
        base_h = Some(finish_dim(s, d));
    }
    Ok(())
}

fn leader(s: &mut Session, inp: &mut Input) -> CmdResult {
    let first = s.point(inp, None)?;
    let mut pts = vec![first];
    loop {
        let t = s.need(inp, "the next point")?;
        if t.is_empty() || keyword(&t, &["Annotation"]).is_some() {
            break;
        }
        if keyword(&t, &["Undo"]).is_some() {
            if pts.len() > 1 {
                pts.pop();
            }
            continue;
        }
        let p = s.point_from_token(&t, inp, Some(*pts.last().unwrap()))?;
        pts.push(p);
    }
    if pts.len() < 2 {
        return Err("a leader needs two points".into());
    }
    let mut lines = Vec::new();
    loop {
        let l = s.text_line(inp)?;
        if l.is_empty() {
            break;
        }
        lines.push(l);
    }
    let style = s.dwg.header.dimstyle.clone();
    let ds = s.dwg.dim_style(&style).clone();
    let k = if ds.dimscale > 0.0 { ds.dimscale } else { 1.0 };
    s.add(EntityKind::Leader(Leader { pts: pts.clone(), arrow: true, style }));
    if !lines.is_empty() {
        let n = pts.len();
        let dir = pts[n - 1] - pts[n - 2];
        let right = dir.x >= 0.0;
        let gap = ds.dimgap.abs() * k;
        let at = pts[n - 1] + v2(if right { gap } else { -gap }, 0.0);
        let height = ds.dimtxt * k;
        s.add(EntityKind::MText(MText { at, height, width: 0.0, attach: if right { 4 } else { 6 }, rotation: 0.0, value: lines.join("\\P"), style: ds.dimtxsty.clone(), line_spacing: 1.0 }));
    }
    Ok(())
}

// ---------------------------------------------------------------- tables

/// Layer names matching a comma-separated list with `*` and `?` wildcards.
fn match_layers(s: &Session, list: &str) -> Vec<String> {
    let pats: Vec<String> = list.split(',').map(|p| p.trim().to_ascii_uppercase()).filter(|p| !p.is_empty()).collect();
    s.dwg.layers.iter().filter(|l| pats.iter().any(|p| wildcard(p, &l.name.to_ascii_uppercase()))).map(|l| l.name.clone()).collect()
}

fn wildcard(p: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (p.chars().collect(), s.chars().collect());
    fn go(p: &[char], s: &[char]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some('*'), _) => go(&p[1..], s) || (!s.is_empty() && go(p, &s[1..])),
            (Some('?'), Some(_)) => go(&p[1..], &s[1..]),
            (Some(a), Some(b)) => a == b && go(&p[1..], &s[1..]),
            _ => false,
        }
    }
    go(&p, &s)
}

fn layer(s: &mut Session, inp: &mut Input) -> CmdResult {
    let opts = ["?", "Make", "Set", "New", "Rename", "ON", "OFF", "Color", "Ltype", "LWeight", "Plot", "Freeze", "Thaw", "LOck", "Unlock", "Description"];
    loop {
        let t = s.need(inp, "a LAYER option")?;
        if t.is_empty() {
            break;
        }
        let opt = keyword(&t, &opts).ok_or_else(|| format!("unknown LAYER option {t:?}"))?;
        // Options that take a value before the layer list.
        let value = match opt {
            "Color" | "Ltype" | "LWeight" | "Plot" | "Description" => Some(if opt == "Description" { s.text_line(inp)? } else { s.need(inp, "a value")? }),
            _ => None,
        };
        let names = s.need(inp, "layer names")?;
        let current = s.dwg.header.clayer.clone();
        let names = if names.is_empty() { current.clone() } else { names };
        match opt {
            "?" => {
                let list: Vec<String> = match_layers(s, &names)
                    .iter()
                    .map(|n| {
                        let l = s.dwg.layer(n).unwrap();
                        format!("{}  {}  {:?}  {}", l.name, if l.on { "on" } else { "off" }, l.color, l.linetype)
                    })
                    .collect();
                for l in list {
                    s.msg(l);
                }
            }
            "Make" | "New" => {
                for n in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                    if n.contains(['<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', '=', '`']) {
                        return Err(format!("invalid layer name {n:?}"));
                    }
                    s.dwg.ensure_layer(n);
                    if opt == "Make" {
                        s.dwg.header.clayer = s.dwg.layer(n).unwrap().name.clone();
                    }
                }
            }
            "Set" => {
                let l = s.dwg.layer(&names).ok_or_else(|| format!("no layer named {names:?}"))?;
                if l.frozen {
                    return Err(format!("layer {names:?} is frozen"));
                }
                s.dwg.header.clayer = l.name.clone();
            }
            "Rename" => {
                let to = s.need(inp, "the new name")?;
                if s.dwg.layer(&to).is_some() {
                    return Err(format!("a layer named {to:?} exists"));
                }
                let from = s.dwg.layer(&names).ok_or_else(|| format!("no layer named {names:?}"))?.name.clone();
                if from == "0" {
                    return Err("layer 0 cannot be renamed".into());
                }
                s.dwg.layer_mut(&from).unwrap().name = to.clone();
                rename_layer_refs(&mut s.dwg, &from, &to);
            }
            _ => {
                let targets = match_layers(s, &names);
                if targets.is_empty() {
                    return Err(format!("no layer matches {names:?}"));
                }
                let v = value.unwrap_or_default();
                let lw = if opt == "LWeight" { Some(parse_lineweight(&v)?) } else { None };
                let col = if opt == "Color" { Some(Color::parse(&v).filter(|c| matches!(c, Color::Aci(_) | Color::Rgb(..))).ok_or_else(|| format!("bad layer colour {v:?}"))?) } else { None };
                if opt == "Ltype" && s.dwg.linetype(&v).is_none() {
                    return Err(format!("linetype {v:?} is not loaded"));
                }
                for n in targets {
                    if opt == "Freeze" && n.eq_ignore_ascii_case(&current) {
                        s.msg("the current layer cannot be frozen");
                        continue;
                    }
                    let l = s.dwg.layer_mut(&n).unwrap();
                    match opt {
                        "ON" => l.on = true,
                        "OFF" => l.on = false,
                        "Color" => l.color = col.unwrap(),
                        "Ltype" => l.linetype = v.clone(),
                        "LWeight" => l.lineweight = lw.unwrap(),
                        "Plot" => l.plot = keyword(&v, &["Plot", "No"]) != Some("No"),
                        "Freeze" => l.frozen = true,
                        "Thaw" => l.frozen = false,
                        "LOck" => l.locked = true,
                        "Unlock" => l.locked = false,
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(())
}

fn rename_layer_refs(d: &mut Drawing, from: &str, to: &str) {
    let fix = |e: &mut Entity| {
        if e.props.layer.eq_ignore_ascii_case(from) {
            e.props.layer = to.to_string();
        }
    };
    d.entities.iter_mut().for_each(fix);
    for b in d.blocks.iter_mut() {
        b.entities.iter_mut().for_each(fix);
    }
    for l in d.layouts.iter_mut() {
        l.entities.iter_mut().for_each(fix);
        for v in l.viewports.iter_mut() {
            for f in v.frozen_layers.iter_mut() {
                if f.eq_ignore_ascii_case(from) {
                    *f = to.to_string();
                }
            }
        }
    }
    if d.header.clayer.eq_ignore_ascii_case(from) {
        d.header.clayer = to.to_string();
    }
}

/// Linetypes from a .lin file: `*NAME,description` followed by `A,dash,gap,...`.
fn parse_lin(text: &str) -> Vec<Linetype> {
    let mut out = Vec::new();
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(";;"));
    while let Some(l) = lines.next() {
        let Some(head) = l.strip_prefix('*') else { continue };
        let (name, desc) = head.split_once(',').unwrap_or((head, ""));
        let Some(body) = lines.next() else { break };
        let parts: Vec<&str> = body.split(',').collect();
        if parts.first().map(|p| p.trim()) != Some("A") {
            continue;
        }
        // Complex elements ([...]) are skipped; their dash lengths remain.
        let pattern: Vec<f64> = parts[1..].iter().filter_map(|p| p.trim().parse::<f64>().ok()).collect();
        out.push(Linetype { name: name.trim().to_string(), description: desc.trim().to_string(), pattern });
    }
    out
}

fn linetype(s: &mut Session, inp: &mut Input) -> CmdResult {
    loop {
        let t = s.need(inp, "a LINETYPE option")?;
        if t.is_empty() {
            break;
        }
        match keyword(&t, &["?", "Load", "Set"]).ok_or_else(|| format!("unknown LINETYPE option {t:?}"))? {
            "Load" => {
                let names = s.need(inp, "linetype names")?;
                let file = s.need(inp, "a .lin file")?;
                let path = s.dir.join(&file);
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                let all = parse_lin(&text);
                let mut n = 0;
                for lt in all.into_iter().filter(|lt| names.split(',').any(|p| wildcard(&p.trim().to_ascii_uppercase(), &lt.name.to_ascii_uppercase()))) {
                    s.dwg.linetypes.retain(|x| !x.name.eq_ignore_ascii_case(&lt.name));
                    s.dwg.linetypes.push(lt);
                    n += 1;
                }
                if n == 0 {
                    return Err(format!("no linetype in {file} matches {names:?}"));
                }
            }
            "Set" => {
                let n = s.need(inp, "a linetype name")?;
                let ok = n.eq_ignore_ascii_case("ByLayer") || n.eq_ignore_ascii_case("ByBlock") || s.dwg.linetype(&n).is_some();
                if !ok {
                    return Err(format!("linetype {n:?} is not loaded"));
                }
                s.dwg.header.celtype = n;
            }
            _ => {
                let names: Vec<String> = s.dwg.linetypes.iter().map(|l| format!("{}  {}", l.name, l.description)).collect();
                names.into_iter().for_each(|l| s.msg(l));
            }
        }
    }
    Ok(())
}

fn yes(t: &str) -> bool {
    keyword(t, &["Yes"]).is_some()
}

fn style(s: &mut Session, inp: &mut Input) -> CmdResult {
    let name = s.need(inp, "a style name")?;
    if name.is_empty() {
        return Ok(());
    }
    let mut st = s.dwg.text_styles.iter().find(|x| x.name.eq_ignore_ascii_case(&name)).cloned().unwrap_or_else(|| TextStyle { name: name.clone(), ..TextStyle::standard() });
    let font = s.need(inp, "a font")?;
    if !font.is_empty() {
        st.font = font;
    }
    if let Some(h) = s.real_opt(inp)? {
        st.height = h;
    }
    if let Some(w) = s.real_opt(inp)? {
        st.width_factor = w;
    }
    if let Some(o) = s.angle_opt(inp, None)? {
        st.oblique = o;
    }
    let _backwards = yes(&s.need(inp, "backwards")?);
    let _upside = yes(&s.need(inp, "upside-down")?);
    s.dwg.text_styles.retain(|x| !x.name.eq_ignore_ascii_case(&name));
    s.dwg.text_styles.push(st);
    s.dwg.header.textstyle = name;
    Ok(())
}

fn dimstyle(s: &mut Session, inp: &mut Input) -> CmdResult {
    let t = s.need(inp, "a DIMSTYLE option")?;
    let opt = keyword(&t, &["Save", "Restore", "STatus"]).ok_or_else(|| format!("unknown DIMSTYLE option {t:?}"))?;
    if opt == "STatus" {
        let ds = s.dwg.dim_style(&s.dwg.header.dimstyle).clone();
        s.msg(format!("{ds:?}"));
        return Ok(());
    }
    let name = s.need(inp, "a style name")?;
    if opt == "Save" {
        let mut ds = s.dwg.dim_style(&s.dwg.header.dimstyle).clone();
        ds.name = name.clone();
        s.dwg.dim_styles.retain(|x| !x.name.eq_ignore_ascii_case(&name));
        s.dwg.dim_styles.push(ds);
    } else if !s.dwg.dim_styles.iter().any(|x| x.name.eq_ignore_ascii_case(&name)) {
        return Err(format!("no dimension style named {name:?}"));
    }
    s.dwg.header.dimstyle = s.dwg.dim_style(&name).name.clone();
    Ok(())
}

fn units(s: &mut Session, inp: &mut Input) -> CmdResult {
    if let Some(v) = s.int_opt(inp)? {
        s.dwg.header.lunits = v.clamp(1, 5) as u8;
    }
    if let Some(v) = s.int_opt(inp)? {
        s.dwg.header.luprec = v.clamp(0, 8) as u8;
    }
    if let Some(v) = s.int_opt(inp)? {
        s.dwg.header.aunits = (v.clamp(1, 5) - 1) as u8;
    }
    if let Some(v) = s.int_opt(inp)? {
        s.dwg.header.auprec = v.clamp(0, 8) as u8;
    }
    let base = s.angle_opt(inp, None)?.unwrap_or(0.0);
    let cw = yes(&s.need(inp, "clockwise")?);
    if base != 0.0 || cw {
        s.msg("angles stay measured counter-clockwise from east");
    }
    Ok(())
}

// ---------------------------------------------------------------- variables

const VARIABLES: &[&str] = &[
    "CLAYER",
    "CECOLOR",
    "CELTYPE",
    "CELWEIGHT",
    "LTSCALE",
    "TEXTSIZE",
    "TEXTSTYLE",
    "DIMSTYLE",
    "FILLETRAD",
    "CHAMFERA",
    "CHAMFERB",
    "PDMODE",
    "PDSIZE",
    "INSUNITS",
    "MEASUREMENT",
    "LUNITS",
    "LUPREC",
    "AUNITS",
    "AUPREC",
    "MIRRTEXT",
    "OFFSETDIST",
    "OFFSETGAPTYPE",
    "LIMMIN",
    "LIMMAX",
    "INSBASE",
    "PICKBOX",
    "HPNAME",
    "HPSCALE",
    "HPANG",
    "PLINEWID",
    "FACETDEV",
    "DIMSCALE",
    "DIMASZ",
    "DIMTXT",
    "DIMEXO",
    "DIMEXE",
    "DIMGAP",
    "DIMDEC",
    "DIMDLI",
    "DIMLUNIT",
    "DIMZIN",
    "DIMPOST",
    "DIMLFAC",
    "DIMRND",
    "DIMTAD",
    "DIMTIH",
    "DIMTOH",
    "DIMBLK",
    "DIMCEN",
    "DIMTSZ",
    "DIMADEC",
    "DIMAUNIT",
    "DIMDSEP",
    "DIMTXSTY",
    "DIMCLRD",
    "DIMCLRE",
    "DIMCLRT",
    // Interface settings scripts often set; accepted and ignored.
    "CMDECHO",
    "OSMODE",
    "FILEDIA",
    "ATTREQ",
    "ATTDIA",
    "EXPERT",
    "BLIPMODE",
    "HIGHLIGHT",
    "MENUECHO",
    "ORTHOMODE",
    "SNAPMODE",
    "GRIDMODE",
    "TILEMODE",
];

pub fn is_variable(name: &str) -> bool {
    VARIABLES.contains(&name)
}

pub fn setvar(s: &mut Session, name: &str, v: &str) -> CmdResult {
    if !is_variable(name) {
        return Err(format!("unknown variable {name:?}"));
    }
    if name == "TILEMODE" {
        let mut i = Input::new(&format!("{v}\n"));
        return s.command("TILEMODE", &mut i);
    }
    let num = || parse_length(v).ok_or_else(|| format!("{name}: number expected, got {v:?}"));
    let int = || v.trim().parse::<i64>().map_err(|_| format!("{name}: integer expected, got {v:?}"));
    let on = || -> Result<bool, String> {
        match v.trim().to_ascii_uppercase().as_str() {
            "1" | "ON" | "Y" | "YES" => Ok(true),
            "0" | "OFF" | "N" | "NO" => Ok(false),
            _ => Err(format!("{name}: 0 or 1 expected, got {v:?}")),
        }
    };
    let pt = |s: &Session| s.parse_point(v, Vec2::ZERO).ok_or_else(|| format!("{name}: point expected, got {v:?}"));
    let h = &mut s.dwg.header;
    match name {
        "CLAYER" => {
            let l = s.dwg.layer(v).ok_or_else(|| format!("no layer named {v:?}"))?.name.clone();
            s.dwg.header.clayer = l;
        }
        "CECOLOR" => h.cecolor = Color::parse(v).ok_or_else(|| format!("unknown colour {v:?}"))?,
        "CELTYPE" => h.celtype = v.to_string(),
        "CELWEIGHT" => h.celweight = parse_lineweight(v)?,
        "LTSCALE" => h.ltscale = num()?,
        "TEXTSIZE" => h.textsize = num()?,
        "TEXTSTYLE" => h.textstyle = v.to_string(),
        "DIMSTYLE" => h.dimstyle = v.to_string(),
        "FILLETRAD" => h.filletrad = num()?,
        "CHAMFERA" => h.chamfera = num()?,
        "CHAMFERB" => h.chamferb = num()?,
        "PDMODE" => h.pdmode = int()? as i16,
        "PDSIZE" => h.pdsize = num()?,
        "INSUNITS" => h.insunits = int()? as i16,
        "MEASUREMENT" => h.measurement = int()? as i16,
        "LUNITS" => h.lunits = int()?.clamp(1, 5) as u8,
        "LUPREC" => h.luprec = int()?.clamp(0, 8) as u8,
        "AUNITS" => h.aunits = int()?.clamp(0, 4) as u8,
        "AUPREC" => h.auprec = int()?.clamp(0, 8) as u8,
        "MIRRTEXT" => h.mirrtext = on()?,
        "OFFSETDIST" => h.offsetdist = num()?,
        "OFFSETGAPTYPE" => h.offsetgaptype = int()?.clamp(0, 2) as i16,
        "LIMMIN" => s.dwg.header.limmin = pt(s)?,
        "LIMMAX" => s.dwg.header.limmax = pt(s)?,
        "INSBASE" => s.dwg.header.insbase = pt(s)?.to3(0.0),
        "PICKBOX" => s.pickbox = num()?,
        "HPNAME" => s.hatch.0 = v.to_uppercase(),
        "HPSCALE" => s.hatch.1 = num()?,
        "HPANG" => s.hatch.2 = parse_angle(v).ok_or_else(|| format!("{name}: angle expected"))?,
        "PLINEWID" => s.polyline_width = num()?,
        "FACETDEV" => {
            let v = num()?;
            if !(1e-6..=0.2).contains(&v) {
                return Err("FACETDEV is between 0.000001 and 0.2".into());
            }
            s.facetdev = v;
        }
        "DIMDLI" => s.dimdli = num()?,
        n if n.starts_with("DIM") => {
            let style = s.dwg.header.dimstyle.clone();
            if !s.dwg.dim_styles.iter().any(|x| x.name.eq_ignore_ascii_case(&style)) {
                let mut ds = s.dwg.dim_style(&style).clone();
                ds.name = style.clone();
                s.dwg.dim_styles.push(ds);
            }
            let ds = s.dwg.dim_styles.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&style)).unwrap();
            match n {
                "DIMSCALE" => ds.dimscale = num()?,
                "DIMASZ" => ds.dimasz = num()?,
                "DIMTXT" => ds.dimtxt = num()?,
                "DIMEXO" => ds.dimexo = num()?,
                "DIMEXE" => ds.dimexe = num()?,
                "DIMGAP" => ds.dimgap = num()?,
                "DIMDEC" => ds.dimdec = int()?.clamp(0, 8) as u8,
                "DIMLUNIT" => ds.dimlunit = int()?.clamp(1, 6) as u8,
                "DIMZIN" => ds.dimzin = int()?.clamp(0, 15) as u8,
                "DIMPOST" => ds.dimpost = if v == "." { String::new() } else { v.to_string() },
                "DIMLFAC" => ds.dimlfac = num()?,
                "DIMRND" => ds.dimrnd = num()?,
                "DIMTAD" => ds.dimtad = int()? != 0,
                "DIMTIH" => ds.dimtih = on()?,
                "DIMTOH" => ds.dimtoh = on()?,
                "DIMBLK" => ds.dimblk = Arrow::from_dxf_name(if v == "." { "" } else { v }),
                "DIMCEN" => ds.dimcen = num()?,
                "DIMTSZ" => ds.dimtsz = num()?,
                "DIMADEC" => ds.dimadec = int()?.clamp(0, 8) as u8,
                "DIMAUNIT" => ds.dimaunit = int()?.clamp(0, 4) as u8,
                "DIMDSEP" => ds.dimdsep = v.chars().next().unwrap_or('.'),
                "DIMTXSTY" => ds.dimtxsty = v.to_string(),
                "DIMCLRD" => ds.dimclrd = Color::parse(v).ok_or_else(|| format!("unknown colour {v:?}"))?,
                "DIMCLRE" => ds.dimclre = Color::parse(v).ok_or_else(|| format!("unknown colour {v:?}"))?,
                _ => ds.dimclrt = Color::parse(v).ok_or_else(|| format!("unknown colour {v:?}"))?,
            }
        }
        _ => {}
    }
    Ok(())
}

// ---------------------------------------------------------------- inquiry

fn area(s: &mut Session, inp: &mut Input) -> CmdResult {
    let t = s.need(inp, "the first corner")?;
    let (a, p) = if keyword(&t, &["Object"]).is_some() {
        let (h, _) = s.pick_object(inp)?.ok_or("select an object")?;
        let e = s.get(h).unwrap().clone();
        match &e.kind {
            EntityKind::Region(r) => (r.area(), r.perimeter()),
            EntityKind::Hatch(hh) => {
                let r = hh.region();
                (r.area(), r.perimeter())
            }
            k => {
                let c = k.curve().ok_or("that object has no area")?;
                // Open curves are measured as if closed by a straight line.
                let chord = if c.is_closed() { 0.0 } else { c.start().dist(c.end()) };
                (c.area().abs(), c.len() + if c.is_closed() { 0.0 } else { chord * 0.0 })
            }
        }
    } else {
        let first = s.point_from_token(&t, inp, None)?;
        let mut pts = vec![first];
        while let Some(q) = s.point_opt(inp, pts.last().copied())? {
            pts.push(q);
        }
        if pts.len() < 3 {
            return Err("an area needs three points".into());
        }
        let pl = Polyline2::from_points(&pts, true);
        (pl.area().abs(), pl.len())
    };
    s.msg(format!("Area = {}, Perimeter = {}", flen(s, a), flen(s, p)));
    Ok(())
}

fn massprop(s: &mut Session, inp: &mut Input) -> CmdResult {
    let set = s.select(inp)?;
    let solids: Vec<crate::solid::Solid> = set
        .iter()
        .filter_map(|h| match s.get(*h).map(|e| &e.kind) {
            Some(EntityKind::Solid3d(b)) => Some((**b).clone()),
            _ => None,
        })
        .collect();
    if !solids.is_empty() {
        let m = crate::solid::Solid::merge_disjoint(&solids).mass_props();
        let prec = s.dwg.header.luprec as usize;
        let f = |v: f64| format!("{v:.prec$}");
        let v3s = |v: Vec3| format!("X: {}  Y: {}  Z: {}", f(v.x), f(v.y), f(v.z));
        s.msg(format!("Volume: {}", f(m.volume)));
        s.msg(format!("Surface area: {}", f(m.area)));
        s.msg(format!("Bounding box: X: {} -- {}  Y: {} -- {}  Z: {} -- {}", f(m.bbox.min.x), f(m.bbox.max.x), f(m.bbox.min.y), f(m.bbox.max.y), f(m.bbox.min.z), f(m.bbox.max.z)));
        s.msg(format!("Centroid: {}", v3s(m.centroid)));
        s.msg(format!("Moments of inertia: {}", v3s(m.moments)));
        s.msg(format!("Products of inertia: XY: {}  YZ: {}  ZX: {}", f(m.products.x), f(m.products.y), f(m.products.z)));
        s.msg(format!("Radii of gyration: {}", v3s(m.gyration)));
        s.msg(format!("Principal moments about centroid: I: {}  J: {}  K: {}", f(m.principal_moments[0]), f(m.principal_moments[1]), f(m.principal_moments[2])));
        return Ok(());
    }
    let mut regions = Vec::new();
    for h in set {
        match s.get(h).map(|e| e.kind.clone()) {
            Some(EntityKind::Region(r)) => regions.push(*r),
            Some(k) => {
                if let Some(c) = k.curve().filter(|c| c.is_closed()) {
                    regions.extend(Region::from_curves(&[c], 1e-9));
                }
            }
            None => {}
        }
    }
    if regions.is_empty() {
        return Err("select regions or closed curves".into());
    }
    let mut r = regions.remove(0);
    for o in regions {
        r = r.union(&o, 1e-9);
    }
    let m = r.mass_props();
    let prec = s.dwg.header.luprec as usize;
    let f = |v: f64| format!("{v:.prec$}");
    s.msg(format!("Area: {}", f(m.area)));
    s.msg(format!("Perimeter: {}", f(m.perimeter)));
    s.msg(format!("Bounding box: X: {} -- {}  Y: {} -- {}", f(m.bbox.min.x), f(m.bbox.max.x), f(m.bbox.min.y), f(m.bbox.max.y)));
    s.msg(format!("Centroid: X: {}  Y: {}", f(m.centroid.x), f(m.centroid.y)));
    s.msg(format!("Moments of inertia: X: {}  Y: {}", f(m.ixx), f(m.iyy)));
    s.msg(format!("Product of inertia: XY: {}", f(m.ixy)));
    s.msg(format!("Radii of gyration: X: {}  Y: {}", f(m.kx), f(m.ky)));
    s.msg(format!("Principal moments about centroid: I: {}  J: {}  angle: {}", f(m.i1), f(m.i2), f(m.principal_angle.to_degrees())));
    Ok(())
}

fn describe(s: &Session, h: Handle) -> String {
    let Some(e) = s.get(h) else { return String::new() };
    let f = |v: f64| flen(s, v);
    let p = |q: Vec2| format!("({}, {})", f(q.x), f(q.y));
    let geo = match &e.kind {
        EntityKind::Line { a, b } => format!("from {} to {}  length {}", p(a.xy()), p(b.xy()), f(a.xy().dist(b.xy()))),
        EntityKind::Circle { c, r } => format!("centre {}  radius {}  circumference {}  area {}", p(c.xy()), f(*r), f(TAU * r), f(std::f64::consts::PI * r * r)),
        EntityKind::Arc { c, r, start, end } => {
            format!("centre {}  radius {}  start {:.4}°  end {:.4}°  length {}", p(c.xy()), f(*r), start.to_degrees(), end.to_degrees(), f(r * ccw_sweep(*start, *end)))
        }
        EntityKind::Polyline { pl, .. } => format!("{} vertices  {}  length {}  area {}", pl.verts.len(), if pl.closed { "closed" } else { "open" }, f(pl.len()), f(pl.area().abs())),
        EntityKind::Text(t) => format!("{:?} at {} height {}", t.value, p(t.at), f(t.height)),
        EntityKind::Insert(i) => format!("block {} at {}  scale {} × {}  rotation {:.4}°", i.block, p(i.at.xy()), i.scale.x, i.scale.y, i.rotation.to_degrees()),
        EntityKind::Solid3d(b) => format!("{} faces  {} vertices  volume {}", b.faces.len(), b.verts.len(), f(b.volume())),
        EntityKind::Dimension(d) => {
            let ds = s.dwg.dim_style(&d.style);
            format!("measurement {}  text {:?}", fmt_num(dim::measure(d, ds)), dim::text_string(d, ds))
        }
        k => match k.curve() {
            Some(c) => format!("length {}", f(c.len())),
            None => String::new(),
        },
    };
    format!("{}  handle {:X}  layer {}  {}", e.type_name(), e.handle, e.props.layer, geo)
}

// ---------------------------------------------------------------- files

/// Write the drawing to a file chosen by extension: .dxf, .svg or .pdf.
pub fn save_drawing(s: &Session, path: &std::path::Path, version: Option<dxf::Version>, paper: Option<Vec2>, scale: Option<f64>) -> CmdResult {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let bytes = match ext.as_str() {
        "dxf" => dxf::write(&s.dwg, version.unwrap_or(dxf::Version::R2000)).into_bytes(),
        "svg" | "pdf" => {
            let sheet = match s.space {
                Space::Layout(i) => crate::render::plot_layout(&s.dwg, &s.dwg.layouts[i]),
                Space::Model => crate::render::plot_model(&s.dwg, paper.unwrap_or(v2(420.0, 297.0)), 10.0, scale, None),
            };
            if ext == "svg" {
                crate::io::plot::to_svg(&sheet, Some((255, 255, 255))).into_bytes()
            } else {
                crate::io::plot::to_pdf(&[sheet], path.file_stem().and_then(|x| x.to_str()).unwrap_or("drawing"))
            }
        }
        "stl" | "obj" | "sat" => {
            let solid = super::model3d::all_solids(&s.dwg).ok_or("the drawing has no 3D solids")?;
            match ext.as_str() {
                "stl" => crate::io::stl::write_binary(&solid),
                "obj" => crate::io::obj::write(&solid).into_bytes(),
                _ => crate::io::acis::write(&solid).into_bytes(),
            }
        }
        other => return Err(format!("cannot write .{other} files")),
    };
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn save_cmd(s: &mut Session, inp: &mut Input, cmd: &str) -> CmdResult {
    let mut t = s.need(inp, "a file name")?;
    let mut version = None;
    if let Some(v) = dxf::Version::parse(&t) {
        version = Some(v);
        t = s.need(inp, "a file name")?;
    }
    if t.is_empty() {
        if cmd == "QSAVE" {
            if let Some(f) = s.file.clone() {
                return save_drawing(s, &f, version, None, None);
            }
        }
        return Err("a file name is required".into());
    }
    let path = s.dir.join(&t);
    save_drawing(s, &path, version, None, None)?;
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dxf")) {
        s.file = Some(path);
    }
    Ok(())
}

fn plot_cmd(s: &mut Session, inp: &mut Input) -> CmdResult {
    let f = s.need(inp, "an output file")?;
    let (mut paper, mut scale) = (None, None);
    if s.space == Space::Model {
        let p = s.need(inp, "a paper size")?;
        if !p.is_empty() {
            paper = Some(paper_size(&p).or_else(|| p.split_once(['x', 'X']).and_then(|(w, h)| Some(v2(w.parse().ok()?, h.parse().ok()?)))).ok_or_else(|| format!("unknown paper size {p:?}"))?);
        }
        let sc = s.need(inp, "a scale")?;
        if !sc.is_empty() && keyword(&sc, &["Fit"]).is_none() {
            // "1:50" or "0.02": millimetres on paper per drawing unit.
            scale = Some(match sc.split_once(':') {
                Some((a, b)) => a.parse::<f64>().map_err(|_| format!("bad scale {sc:?}"))? / b.parse::<f64>().map_err(|_| format!("bad scale {sc:?}"))?,
                None => sc.parse().map_err(|_| format!("bad scale {sc:?}"))?,
            });
        }
    }
    let path = s.dir.join(&f);
    save_drawing(s, &path, None, paper, scale)
}

// ---------------------------------------------------------------- layouts

fn layout(s: &mut Session, inp: &mut Input) -> CmdResult {
    let t = s.need(inp, "a LAYOUT option")?;
    match keyword(&t, &["New", "Set", "Delete", "Rename", "?"]).ok_or_else(|| format!("unknown LAYOUT option {t:?}"))? {
        "New" => {
            let name = s.need(inp, "a layout name")?;
            if s.dwg.layouts.iter().any(|l| l.name.eq_ignore_ascii_case(&name)) {
                return Err(format!("a layout named {name:?} exists"));
            }
            let p = s.need(inp, "a paper size")?;
            let size = if p.is_empty() { v2(420.0, 297.0) } else { paper_size(&p).ok_or_else(|| format!("unknown paper size {p:?}"))? };
            s.dwg.layouts.push(Layout::new(&name, size.x, size.y));
        }
        "Set" => {
            let name = s.need(inp, "a layout name")?;
            if name.eq_ignore_ascii_case("Model") {
                s.space = Space::Model;
            } else {
                let i = s.dwg.layouts.iter().position(|l| l.name.eq_ignore_ascii_case(&name)).ok_or_else(|| format!("no layout named {name:?}"))?;
                s.space = Space::Layout(i);
            }
            s.active_vp = None;
        }
        "Delete" => {
            let name = s.need(inp, "a layout name")?;
            let i = s.dwg.layouts.iter().position(|l| l.name.eq_ignore_ascii_case(&name)).ok_or_else(|| format!("no layout named {name:?}"))?;
            if s.dwg.layouts.len() == 1 {
                return Err("a drawing keeps at least one layout".into());
            }
            s.dwg.layouts.remove(i);
            s.space = Space::Model;
        }
        "Rename" => {
            let from = s.need(inp, "the layout to rename")?;
            let to = s.need(inp, "the new name")?;
            let l = s.dwg.layouts.iter_mut().find(|l| l.name.eq_ignore_ascii_case(&from)).ok_or_else(|| format!("no layout named {from:?}"))?;
            l.name = to;
        }
        _ => {
            let names: Vec<String> = s.dwg.layouts.iter().map(|l| format!("{}  {}×{} mm  {} viewport(s)", l.name, l.paper.x, l.paper.y, l.viewports.len())).collect();
            names.into_iter().for_each(|l| s.msg(l));
        }
    }
    Ok(())
}

fn mview(s: &mut Session, inp: &mut Input) -> CmdResult {
    let Space::Layout(i) = s.space else { return Err("MVIEW works in a layout".into()) };
    let a = s.point(inp, None)?;
    let b = s.point(inp, Some(a))?;
    let (w, h) = ((b.x - a.x).abs(), (b.y - a.y).abs());
    if w < 1e-9 || h < 1e-9 {
        return Err("the viewport has no area".into());
    }
    let ext = s.dwg.extents();
    let (vc, vh) = if ext.is_empty() {
        (Vec2::ZERO, h)
    } else {
        let size = ext.max - ext.min;
        // Fit the model extents, as AutoCAD's new viewports do.
        (ext.center(), size.y.max(size.x * h / w).max(1e-9) * 1.0)
    };
    s.dwg.layouts[i].viewports.push(Viewport { center: a.lerp(b, 0.5), width: w, height: h, view_center: vc, view_height: vh, frozen_layers: Vec::new(), locked: false });
    Ok(())
}

fn zoom(s: &mut Session, inp: &mut Input) -> CmdResult {
    let t = s.need(inp, "a zoom option")?;
    let window = keyword(&t, &["Window"]).is_some() || s.parse_point(&t, Vec2::ZERO).is_some();
    if window {
        // A window: two corners (the first may have been typed already).
        let a = if keyword(&t, &["Window"]).is_some() { s.point(inp, None)? } else { s.parse_point(&t, Vec2::ZERO).unwrap() };
        let b = s.point(inp, Some(a))?;
        if let (Space::Layout(i), Some(v)) = (s.space, s.active_vp) {
            let vp = &mut s.dwg.layouts[i].viewports[v];
            let (w, h) = ((b.x - a.x).abs(), (b.y - a.y).abs());
            vp.view_center = a.lerp(b, 0.5);
            vp.view_height = h.max(w * vp.height / vp.width).max(1e-9);
        }
        return Ok(());
    }
    let up = t.to_ascii_uppercase();
    if let Some(f) = up.strip_suffix("XP") {
        // nXP: the active viewport shows the model at n paper units per model unit.
        let f: f64 = parse_length(f).ok_or_else(|| format!("bad zoom factor {t:?}"))?;
        let (Space::Layout(i), Some(v)) = (s.space, s.active_vp) else { return Err("nXP zoom works inside a layout viewport (MSPACE)".into()) };
        if f <= 0.0 {
            return Err("the zoom factor must be positive".into());
        }
        let vp = &mut s.dwg.layouts[i].viewports[v];
        vp.view_height = vp.height / f;
        return Ok(());
    }
    if keyword(&up, &["Extents", "All"]).is_some() {
        if let (Space::Layout(i), Some(v)) = (s.space, s.active_vp) {
            let ext = s.dwg.extents();
            if !ext.is_empty() {
                let vp = &mut s.dwg.layouts[i].viewports[v];
                let size = ext.max - ext.min;
                vp.view_center = ext.center();
                vp.view_height = size.y.max(size.x * vp.height / vp.width).max(1e-9);
            }
        }
    }
    // Other zoom forms only change the on-screen view.
    Ok(())
}
