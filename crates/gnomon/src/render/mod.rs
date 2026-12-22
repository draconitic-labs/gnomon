//! Rendering: drawing entities to a display list of stroked paths and fills,
//! with colours, linetypes and lineweights resolved. Plot output (SVG, PDF) and
//! the interactive viewer both consume this list.

use crate::geom::*;
use crate::math::*;
use crate::model::explode::{expand, text_world_strokes};
use crate::model::*;

/// Resolved stroke style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub rgb: (u8, u8, u8),
    /// Line width in millimetres on paper (0 = thinnest device line).
    pub width: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    /// A stroked polyline.
    Path { pts: Vec<Vec2>, closed: bool, style: Style, handle: Handle },
    /// A filled area (even–odd rule over its loops).
    Fill { loops: Vec<Vec<Vec2>>, rgb: (u8, u8, u8), handle: Handle },
}

impl Prim {
    pub fn bbox(&self) -> Bbox2 {
        match self {
            Prim::Path { pts, .. } => Bbox2::from_points(pts.iter().copied()),
            Prim::Fill { loops, .. } => Bbox2::from_points(loops.iter().flatten().copied()),
        }
    }
    pub fn handle(&self) -> Handle {
        match self {
            Prim::Path { handle, .. } | Prim::Fill { handle, .. } => *handle,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RenderOpts {
    /// Paper rendering: ACI 7 draws black.
    pub paper: bool,
    /// Chord tolerance for curves, in output units.
    pub tol: f64,
    pub linetypes: bool,
    pub lineweights: bool,
    /// Map from drawing coordinates to output coordinates (applied before flattening).
    pub view: Xform2,
    /// Projection of 3D points into the drawing plane before `view` (plan view by default).
    pub proj: Option<Xform3>,
    /// Region to which infinite lines are clipped, in output coordinates.
    pub clip: Option<Bbox2>,
    /// Extra linetype scale (paper-space linetype scaling, PSLTSCALE).
    pub ltscale: f64,
    /// Layers not to draw (viewport freeze).
    pub hidden_layers: Vec<String>,
    /// Draw every mesh edge instead of only boundary and crease edges.
    pub all_mesh_edges: bool,
}

impl Default for RenderOpts {
    fn default() -> Self {
        RenderOpts { paper: false, tol: 0.01, linetypes: true, lineweights: true, view: Xform2::IDENTITY, proj: None, clip: None, ltscale: 1.0, hidden_layers: Vec::new(), all_mesh_edges: false }
    }
}

/// Effective colour, linetype pattern (already scaled) and width for a simple entity.
fn resolve(dwg: &Drawing, e: &Entity, opts: &RenderOpts) -> (Style, Vec<f64>) {
    let layer = dwg.entity_layer(e);
    let color = match e.props.color {
        Color::ByLayer => layer.color,
        Color::ByBlock => Color::WHITE,
        c => c,
    };
    let ltname = if e.props.linetype.eq_ignore_ascii_case("ByLayer") {
        layer.linetype.as_str()
    } else if e.props.linetype.eq_ignore_ascii_case("ByBlock") {
        "Continuous"
    } else {
        e.props.linetype.as_str()
    };
    let lw = match e.props.lineweight {
        -1 => layer.lineweight,
        x => x,
    };
    let width = if !opts.lineweights || lw < 0 { 0.25 } else { lw as f64 / 100.0 };
    let pattern = if opts.linetypes {
        match dwg.linetype(ltname) {
            Some(lt) if !lt.is_continuous() => {
                let k = dwg.header.ltscale * e.props.ltscale * opts.ltscale;
                lt.pattern.iter().map(|x| x * k).collect()
            }
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    (Style { rgb: color.rgb(opts.paper), width }, pattern)
}

/// Split a polyline into dashes following a linetype pattern (lengths in output units).
pub fn apply_linetype(pts: &[Vec2], closed: bool, pattern: &[f64]) -> Vec<Vec<Vec2>> {
    let period: f64 = pattern.iter().map(|x| x.abs()).sum();
    let mut path: Vec<Vec2> = pts.to_vec();
    if closed && !path.is_empty() {
        path.push(path[0]);
    }
    let total: f64 = path.windows(2).map(|w| w[0].dist(w[1])).sum();
    if pattern.is_empty() || period <= 0.0 || total <= 0.0 || total / period > 50_000.0 {
        return vec![path];
    }
    // Centre the pattern so both ends get a dash (AutoCAD-like appearance).
    let reps = (total / period).floor();
    let mut s = -(total - reps * period) / 2.0;
    if reps < 1.0 {
        return vec![path];
    }
    let mut out: Vec<Vec<Vec2>> = Vec::new();
    // Cumulative distances along the path.
    let mut cum = vec![0.0];
    for w in path.windows(2) {
        let l = cum.last().unwrap() + w[0].dist(w[1]);
        cum.push(l);
    }
    let at = |d: f64| -> Vec2 {
        let d = d.clamp(0.0, total);
        let i = match cum.binary_search_by(|x| x.partial_cmp(&d).unwrap()) {
            Ok(i) => i.min(path.len() - 2),
            Err(i) => i.saturating_sub(1).min(path.len() - 2),
        };
        let seg = cum[i + 1] - cum[i];
        let t = if seg > 0.0 { (d - cum[i]) / seg } else { 0.0 };
        path[i].lerp(path[i + 1], t)
    };
    let piece = |a: f64, b: f64| -> Vec<Vec2> {
        let mut v = vec![at(a)];
        for (k, &c) in cum.iter().enumerate() {
            if c > a && c < b {
                v.push(path[k]);
            }
        }
        v.push(at(b));
        v
    };
    // The leading partial (s < 0) begins with the end of a dash for symmetric look.
    let mut guard = 0;
    while s < total && guard < 1_000_000 {
        for &d in pattern {
            let len = d.abs();
            if d > 0.0 {
                let (a, b) = (s.max(0.0), (s + len).min(total));
                if b > a {
                    out.push(piece(a, b));
                }
            } else if d == 0.0 && s >= 0.0 && s <= total {
                let p = at(s);
                out.push(vec![p, p]);
            }
            s += len;
            if s >= total {
                break;
            }
        }
        guard += 1;
    }
    out
}

fn proj(p: Vec3, opts: &RenderOpts) -> Vec2 {
    let q = match &opts.proj {
        Some(x) => x.apply(p).xy(),
        None => p.xy(),
    };
    opts.view.apply(q)
}

/// Render entities into primitives.
pub fn render(dwg: &Drawing, entities: &[Entity], opts: &RenderOpts) -> Vec<Prim> {
    let mut out = Vec::new();
    for e in entities {
        if !dwg.is_visible(e) || opts.hidden_layers.iter().any(|l| l.eq_ignore_ascii_case(&e.props.layer)) {
            continue;
        }
        for s in expand(dwg, e, &Xform2::IDENTITY, 0) {
            if !dwg.is_visible(&s) || opts.hidden_layers.iter().any(|l| l.eq_ignore_ascii_case(&s.props.layer)) {
                continue;
            }
            render_simple(dwg, &s, opts, &mut out);
        }
    }
    out
}

fn stroke(out: &mut Vec<Prim>, pts: Vec<Vec2>, closed: bool, style: Style, pattern: &[f64], handle: Handle) {
    if pts.len() < 2 {
        return;
    }
    if pattern.is_empty() {
        out.push(Prim::Path { pts, closed, style, handle });
    } else {
        for d in apply_linetype(&pts, closed, pattern) {
            out.push(Prim::Path { pts: d, closed: false, style, handle });
        }
    }
}

fn render_simple(dwg: &Drawing, e: &Entity, opts: &RenderOpts, out: &mut Vec<Prim>) {
    let (style, pattern) = resolve(dwg, e, opts);
    let h = e.handle;
    let scale = opts.view.scale_factor().max(1e-300);
    // Linetype lengths are in drawing units; the dashes are cut in output units.
    let pattern: Vec<f64> = pattern.iter().map(|x| x * scale).collect();
    // Flattening happens in drawing units with the tolerance mapped back from output units.
    let tol = opts.tol / scale;
    match &e.kind {
        EntityKind::Point { p, .. } => {
            let c = proj(*p, opts);
            let mode = dwg.header.pdmode;
            let size = if dwg.header.pdsize > 0.0 { dwg.header.pdsize * scale } else { 2.0 * opts.tol.max(0.5) };
            let r = size / 2.0;
            match mode & 7 {
                1 => {}
                2 => {
                    stroke(out, vec![c - v2(r, 0.0), c + v2(r, 0.0)], false, style, &[], h);
                    stroke(out, vec![c - v2(0.0, r), c + v2(0.0, r)], false, style, &[], h);
                }
                3 => {
                    stroke(out, vec![c - v2(r, r), c + v2(r, r)], false, style, &[], h);
                    stroke(out, vec![c - v2(r, -r), c + v2(r, -r)], false, style, &[], h);
                }
                4 => stroke(out, vec![c, c + v2(0.0, r)], false, style, &[], h),
                _ => out.push(Prim::Path { pts: vec![c, c], closed: false, style, handle: h }),
            }
            if mode & 32 != 0 {
                let circ: Vec<Vec2> = (0..32).map(|i| Vec2::polar(c, r, i as f64 * std::f64::consts::TAU / 32.0)).collect();
                stroke(out, circ, true, style, &[], h);
            }
            if mode & 64 != 0 {
                stroke(out, vec![c + v2(-r, -r), c + v2(r, -r), c + v2(r, r), c + v2(-r, r)], true, style, &[], h);
            }
        }
        EntityKind::Line { a, b } => stroke(out, vec![proj(*a, opts), proj(*b, opts)], false, style, &pattern, h),
        EntityKind::Ray { base, dir } | EntityKind::XLine { base, dir } => {
            let Some(clip) = opts.clip else { return };
            let p0 = proj(*base, opts);
            let p1 = proj(*base + *dir, opts);
            let d = (p1 - p0).norm();
            let big = clip.diag() + p0.dist(clip.center());
            let start = if matches!(e.kind, EntityKind::Ray { .. }) { p0 } else { p0 - d * big };
            stroke(out, vec![start, p0 + d * big], false, style, &pattern, h);
        }
        EntityKind::Text(t) => {
            for s in text_world_strokes(t) {
                let pts: Vec<Vec2> = s.into_iter().map(|p| proj(p.to3(0.0), opts)).collect();
                stroke(out, pts, false, Style { width: style.width.min(0.25), ..style }, &[], h);
            }
        }
        EntityKind::Solid2d { pts } => {
            // DXF SOLID corner order: 1, 2, 4, 3.
            let mut q = vec![pts[0], pts[1], pts[3], pts[2]];
            q.dedup_by(|a, b| a.approx_eq(*b, 1e-12));
            if q.len() > 1 && q[0].approx_eq(*q.last().unwrap(), 1e-12) {
                q.pop();
            }
            let loopv: Vec<Vec2> = q.into_iter().map(|p| proj(p.to3(0.0), opts)).collect();
            out.push(Prim::Fill { loops: vec![loopv], rgb: style.rgb, handle: h });
        }
        EntityKind::Hatch(hh) => {
            // Solid hatch (pattern hatches were expanded into lines).
            let loops: Vec<Vec<Vec2>> = hh.loops.iter().map(|l| l.flatten(tol).into_iter().map(|p| proj(p.to3(hh.elevation), opts)).collect()).collect();
            out.push(Prim::Fill { loops, rgb: style.rgb, handle: h });
        }
        EntityKind::Face3d { pts } => {
            let mut q: Vec<Vec2> = pts.iter().map(|p| proj(*p, opts)).collect();
            q.dedup_by(|a, b| a.approx_eq(*b, 1e-12));
            stroke(out, q, true, style, &[], h);
        }
        EntityKind::Mesh(m) => {
            for (a, b) in feature_edges(m, if opts.all_mesh_edges { -1.0 } else { 20f64.to_radians() }) {
                stroke(out, vec![proj(m.verts[a], opts), proj(m.verts[b], opts)], false, style, &[], h);
            }
        }
        EntityKind::Solid3d(b) => {
            // Wireframe: the edges of the boundary representation.
            for (i, j) in b.edges() {
                stroke(out, vec![proj(b.verts[i], opts), proj(b.verts[j], opts)], false, style, &[], h);
            }
        }
        EntityKind::Polyline { pl, width, elevation } if *width > 0.0 => {
            // Wide polylines: fill the offset outline.
            let w = *width / 2.0;
            let c = Curve2::Poly(pl.clone());
            let mut loops = Vec::new();
            for side in offset(&c, w, 1e-9).into_iter().zip(offset(&c, -w, 1e-9)) {
                let mut a = side.0.flatten(tol);
                let mut b = side.1.flatten(tol);
                if pl.closed {
                    loops.push(a.into_iter().map(|p| proj(p.to3(*elevation), opts)).collect());
                    loops.push(b.into_iter().map(|p| proj(p.to3(*elevation), opts)).collect());
                } else {
                    b.reverse();
                    a.extend(b);
                    loops.push(a.into_iter().map(|p| proj(p.to3(*elevation), opts)).collect());
                }
            }
            out.push(Prim::Fill { loops, rgb: style.rgb, handle: h });
        }
        EntityKind::Polyline3d { pts, closed } => {
            let q: Vec<Vec2> = pts.iter().map(|p| proj(*p, opts)).collect();
            stroke(out, q, *closed, style, &pattern, h);
        }
        EntityKind::Viewport(_) => {}
        k => {
            if let Some(c) = k.curve() {
                let z = match k {
                    EntityKind::Circle { c, .. } | EntityKind::Arc { c, .. } => c.z,
                    EntityKind::Polyline { elevation, .. } => *elevation,
                    _ => 0.0,
                };
                let closed = c.is_closed();
                let mut pts: Vec<Vec2> = c.flatten(tol).into_iter().map(|p| proj(p.to3(z), opts)).collect();
                if closed && pts.len() > 2 && pts[0].approx_eq(*pts.last().unwrap(), 1e-12) {
                    pts.pop();
                }
                stroke(out, pts, closed, style, &pattern, h);
            }
        }
    }
}

/// Mesh edges to draw: boundary edges and edges whose faces meet at more than `angle`.
pub fn feature_edges(m: &Mesh3, angle: f64) -> Vec<(usize, usize)> {
    use std::collections::HashMap;
    let normal = |f: &Vec<u32>| -> Vec3 {
        let mut n = Vec3::ZERO;
        for i in 0..f.len() {
            let a = m.verts[f[i] as usize];
            let b = m.verts[f[(i + 1) % f.len()] as usize];
            n += v3((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y));
        }
        n.norm()
    };
    let normals: Vec<Vec3> = m.faces.iter().map(normal).collect();
    let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (fi, f) in m.faces.iter().enumerate() {
        for i in 0..f.len() {
            let (a, b) = (f[i], f[(i + 1) % f.len()]);
            let key = if a < b { (a, b) } else { (b, a) };
            edges.entry(key).or_default().push(fi);
        }
    }
    let cos = angle.cos();
    let mut out: Vec<(usize, usize)> =
        edges.into_iter().filter(|(_, fs)| angle < 0.0 || fs.len() != 2 || normals[fs[0]].dot(normals[fs[1]]) < cos).map(|((a, b), _)| (a as usize, b as usize)).collect();
    out.sort();
    out
}

/// Flattened model-space geometry as text, one primitive per line, for comparison with other
/// CAD readers: `<category> <entity type> <handle> <closed> x y x y ...`. Categories are
/// `geom` (curves and boundaries), `fill`, `text` (font strokes) and `hatchline` (pattern lines).
pub fn dump(dwg: &Drawing, tol: f64) -> String {
    use std::fmt::Write as _;
    let opts = RenderOpts { tol, linetypes: false, all_mesh_edges: true, ..Default::default() };
    let mut s = String::new();
    let line = |s: &mut String, cat: &str, ty: &str, h: Handle, closed: bool, pts: &[Vec2]| {
        let _ = write!(s, "{cat} {ty} {h:X} {}", closed as u8);
        for p in pts {
            let _ = write!(s, " {:?} {:?}", p.x, p.y);
        }
        s.push('\n');
    };
    for e in &dwg.entities {
        if !dwg.is_visible(e) {
            continue;
        }
        let ty = e.type_name();
        if let EntityKind::Hatch(h) = &e.kind
            && !h.solid
        {
            for l in &h.loops {
                line(&mut s, "geom", ty, e.handle, true, &l.flatten(tol));
            }
            for st in h.strokes() {
                line(&mut s, "hatchline", ty, e.handle, false, &[st.a, st.b]);
            }
            continue;
        }
        for mut c in expand(dwg, e, &Xform2::IDENTITY, 0) {
            if !dwg.is_visible(&c) {
                continue;
            }
            // Wide polylines are compared by their centre lines.
            if let EntityKind::Polyline { width, .. } = &mut c.kind {
                *width = 0.0;
            }
            let cat = if matches!(c.kind, EntityKind::Text(_)) { "text" } else { "geom" };
            let mut prims = Vec::new();
            render_simple(dwg, &c, &opts, &mut prims);
            for p in prims {
                match p {
                    Prim::Path { pts, closed, .. } => line(&mut s, cat, ty, e.handle, closed, &pts),
                    Prim::Fill { loops, .. } => {
                        for l in loops {
                            line(&mut s, "fill", ty, e.handle, true, &l);
                        }
                    }
                }
            }
        }
    }
    s
}

/// Bounding box of a primitive list.
pub fn prims_bbox(prims: &[Prim]) -> Bbox2 {
    prims.iter().fold(Bbox2::EMPTY, |b, p| b.union(&p.bbox()))
}

/// A sheet ready for plotting: primitives in millimetres with the origin at the lower-left.
pub struct Sheet {
    pub size: Vec2,
    pub prims: Vec<Prim>,
}

/// Plot model space to fit a sheet (or at a fixed scale `paper mm per drawing unit`).
pub fn plot_model(dwg: &Drawing, paper: Vec2, margin: f64, scale: Option<f64>, window: Option<Bbox2>) -> Sheet {
    let ext = window.unwrap_or_else(|| dwg.extents());
    let avail = paper - v2(2.0 * margin, 2.0 * margin);
    let s = scale.unwrap_or_else(|| if ext.is_empty() || ext.width() <= 0.0 && ext.height() <= 0.0 { 1.0 } else { (avail.x / ext.width().max(1e-12)).min(avail.y / ext.height().max(1e-12)) });
    let center = if ext.is_empty() { Vec2::ZERO } else { ext.center() };
    let view = Xform2::translate(paper * 0.5) * Xform2::scale(s, s) * Xform2::translate(-center);
    let clip = Bbox2::new(v2(margin, margin), paper - v2(margin, margin));
    let opts = RenderOpts { paper: true, tol: 0.02, view, clip: Some(clip), ..Default::default() };
    Sheet { size: paper, prims: render(dwg, &dwg.entities, &opts) }
}

/// Plot a paper-space layout: its own entities at 1:1 plus each viewport's model view, clipped.
pub fn plot_layout(dwg: &Drawing, layout: &Layout) -> Sheet {
    let mut prims = Vec::new();
    // Layout units to millimetres.
    let to_mm = Xform2::scale(layout.unit, layout.unit);
    for vp in &layout.viewports {
        let view = to_mm * vp.model_to_paper();
        let rect = vp.paper_rect();
        let rect = Bbox2::new(rect.min * layout.unit, rect.max * layout.unit);
        let opts = RenderOpts { paper: true, tol: 0.02, view, clip: Some(rect), ltscale: 1.0 / vp.scale().max(1e-12), hidden_layers: vp.frozen_layers.clone(), ..Default::default() };
        for p in render(dwg, &dwg.entities, &opts) {
            prims.extend(clip_prim(&p, &rect));
        }
    }
    let opts = RenderOpts { paper: true, tol: 0.02, view: to_mm, ..Default::default() };
    prims.extend(render(dwg, &layout.entities, &opts));
    Sheet { size: layout.paper, prims }
}

/// Clip a primitive to a rectangle (paths exactly by Liang–Barsky; fills by polygon clipping).
pub fn clip_prim(p: &Prim, r: &Bbox2) -> Vec<Prim> {
    match p {
        Prim::Path { pts, closed, style, handle } => {
            let mut path = pts.clone();
            if *closed && !path.is_empty() {
                path.push(path[0]);
            }
            let mut out = Vec::new();
            let mut cur: Vec<Vec2> = Vec::new();
            for w in path.windows(2) {
                match clip_segment(w[0], w[1], r) {
                    Some((a, b)) => {
                        if cur.last().is_none_or(|q| !q.approx_eq(a, 1e-12)) {
                            if cur.len() >= 2 {
                                out.push(Prim::Path { pts: std::mem::take(&mut cur), closed: false, style: *style, handle: *handle });
                            }
                            cur.clear();
                            cur.push(a);
                        }
                        cur.push(b);
                    }
                    None => {
                        if cur.len() >= 2 {
                            out.push(Prim::Path { pts: std::mem::take(&mut cur), closed: false, style: *style, handle: *handle });
                        }
                        cur.clear();
                    }
                }
            }
            if path.len() == 2 && path[0] == path[1] && r.contains(path[0]) {
                return vec![p.clone()];
            }
            if cur.len() >= 2 {
                out.push(Prim::Path { pts: cur, closed: false, style: *style, handle: *handle });
            }
            out
        }
        Prim::Fill { loops, rgb, handle } => {
            let clipped: Vec<Vec<Vec2>> = loops.iter().map(|l| clip_polygon(l, r)).filter(|l| l.len() >= 3).collect();
            if clipped.is_empty() { vec![] } else { vec![Prim::Fill { loops: clipped, rgb: *rgb, handle: *handle }] }
        }
    }
}

/// Decompose an even–odd filled area into trapezoids with horizontal top and bottom
/// (corners: bottom-left, bottom-right, top-right, top-left). Exact for polygon loops.
pub fn trapezoids(loops: &[Vec<Vec2>]) -> Vec<[Vec2; 4]> {
    let mut edges: Vec<(Vec2, Vec2)> = Vec::new();
    for l in loops {
        let n = l.len();
        for i in 0..n {
            let (a, b) = (l[i], l[(i + 1) % n]);
            if a.y != b.y {
                edges.push(if a.y < b.y { (a, b) } else { (b, a) });
            }
        }
    }
    let mut ys: Vec<f64> = edges.iter().flat_map(|e| [e.0.y, e.1.y]).collect();
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ys.dedup();
    let x_at = |e: &(Vec2, Vec2), y: f64| e.0.x + (e.1.x - e.0.x) * (y - e.0.y) / (e.1.y - e.0.y);
    let mut out = Vec::new();
    for w in ys.windows(2) {
        let (y0, y1) = (w[0], w[1]);
        let ym = (y0 + y1) / 2.0;
        let mut cross: Vec<&(Vec2, Vec2)> = edges.iter().filter(|e| e.0.y <= y0 && e.1.y >= y1).collect();
        cross.sort_by(|a, b| x_at(a, ym).partial_cmp(&x_at(b, ym)).unwrap());
        for pair in cross.chunks(2) {
            if let [l, r] = pair {
                out.push([v2(x_at(l, y0), y0), v2(x_at(r, y0), y0), v2(x_at(r, y1), y1), v2(x_at(l, y1), y1)]);
            }
        }
    }
    out
}

/// Liang–Barsky segment clipping.
pub fn clip_segment(a: Vec2, b: Vec2, r: &Bbox2) -> Option<(Vec2, Vec2)> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-d.x, a.x - r.min.x), (d.x, r.max.x - a.x), (-d.y, a.y - r.min.y), (d.y, r.max.y - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return None;
            }
        }
    }
    Some((a + d * t0, a + d * t1))
}

/// Sutherland–Hodgman polygon clipping to a rectangle.
pub fn clip_polygon(poly: &[Vec2], r: &Bbox2) -> Vec<Vec2> {
    let mut pts = poly.to_vec();
    let edges: [(Box<dyn Fn(Vec2) -> bool>, Box<dyn Fn(Vec2, Vec2) -> Vec2>); 4] = [
        (Box::new(|p: Vec2| p.x >= r.min.x), Box::new(|a: Vec2, b: Vec2| a.lerp(b, (r.min.x - a.x) / (b.x - a.x)))),
        (Box::new(|p: Vec2| p.x <= r.max.x), Box::new(|a: Vec2, b: Vec2| a.lerp(b, (r.max.x - a.x) / (b.x - a.x)))),
        (Box::new(|p: Vec2| p.y >= r.min.y), Box::new(|a: Vec2, b: Vec2| a.lerp(b, (r.min.y - a.y) / (b.y - a.y)))),
        (Box::new(|p: Vec2| p.y <= r.max.y), Box::new(|a: Vec2, b: Vec2| a.lerp(b, (r.max.y - a.y) / (b.y - a.y)))),
    ];
    for (inside, cut) in edges.iter() {
        if pts.is_empty() {
            break;
        }
        let mut out = Vec::new();
        for i in 0..pts.len() {
            let cur = pts[i];
            let prev = pts[(i + pts.len() - 1) % pts.len()];
            match (inside(prev), inside(cur)) {
                (true, true) => out.push(cur),
                (true, false) => out.push(cut(prev, cur)),
                (false, true) => {
                    out.push(cut(prev, cur));
                    out.push(cur);
                }
                (false, false) => {}
            }
        }
        pts = out;
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linetype_dash_lengths() {
        let pts = vec![v2(0.0, 0.0), v2(100.0, 0.0)];
        let d = apply_linetype(&pts, false, &[10.0, -5.0]);
        let drawn: f64 = d.iter().map(|p| p[0].dist(*p.last().unwrap())).sum();
        // 100 = 6 full periods (90) plus 10 left over, centred: 5 + 6×(10 dash) … the drawn share is ≈ 2/3.
        assert!(drawn > 60.0 && drawn < 72.0, "{drawn}");
        // Dashes follow polyline corners.
        let corner = vec![v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 10.0)];
        let dc = apply_linetype(&corner, false, &[3.0, -1.0]);
        assert!(dc.iter().any(|p| p.len() == 3 && p[1] == v2(10.0, 0.0)));
    }

    #[test]
    fn colours_resolve_through_layers() {
        let mut d = Drawing::new();
        d.ensure_layer("Red").color = Color::RED;
        let mut e = Entity::line(v2(0.0, 0.0), v2(1.0, 0.0));
        e.props.layer = "Red".into();
        d.add_raw(e);
        let prims = render(&d, &d.entities, &RenderOpts::default());
        let Prim::Path { style, .. } = &prims[0] else { panic!() };
        assert_eq!(style.rgb, (255, 0, 0));
        // Frozen layers draw nothing.
        d.layer_mut("Red").unwrap().frozen = true;
        assert!(render(&d, &d.entities, &RenderOpts::default()).is_empty());
    }

    #[test]
    fn plot_fits_sheet() {
        let mut d = Drawing::new();
        d.add(Entity::circle(v2(1000.0, 1000.0), 500.0));
        let sheet = plot_model(&d, v2(297.0, 210.0), 10.0, None, None);
        let b = prims_bbox(&sheet.prims);
        assert!((b.height() - 190.0).abs() < 0.1, "{b:?}");
        assert!((b.center().x - 148.5).abs() < 1e-6);
    }

    #[test]
    fn trapezoid_area() {
        let outer = vec![v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 10.0), v2(0.0, 10.0)];
        let hole = vec![v2(3.0, 3.0), v2(3.0, 7.0), v2(7.0, 5.0)];
        let star: Vec<Vec2> = (0..10).map(|i| Vec2::polar(v2(20.0, 5.0), if i % 2 == 0 { 5.0 } else { 2.0 }, i as f64 * std::f64::consts::PI / 5.0)).collect();
        let t = trapezoids(&[outer.clone(), hole.clone(), star.clone()]);
        let area: f64 = t.iter().map(|q| polygon_area(q).abs()).sum();
        let expect = 100.0 - polygon_area(&hole).abs() + polygon_area(&star).abs();
        assert!((area - expect).abs() < 1e-9, "{area} vs {expect}");
    }

    #[test]
    fn clipping() {
        let r = Bbox2::new(v2(0.0, 0.0), v2(10.0, 10.0));
        let s = clip_segment(v2(-5.0, 5.0), v2(15.0, 5.0), &r).unwrap();
        assert!(s.0.approx_eq(v2(0.0, 5.0), 1e-12) && s.1.approx_eq(v2(10.0, 5.0), 1e-12));
        assert!(clip_segment(v2(-5.0, -5.0), v2(-1.0, 20.0), &r).is_none());
        let tri = clip_polygon(&[v2(-5.0, 0.0), v2(5.0, 10.0), v2(15.0, 0.0)], &r);
        assert!((polygon_area(&tri).abs() - (100.0 - 2.0 * 12.5)).abs() < 1e-9);
    }
}
