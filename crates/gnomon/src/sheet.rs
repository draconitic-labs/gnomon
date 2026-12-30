//! Drawing sheets made from a flat part: dimensions laid out by themselves on a bordered sheet
//! with a title block, and full-size templates tiled over ordinary paper.

use crate::check::Check;
use crate::check::scale_drawing;
use crate::geom::*;
use crate::math::*;
use crate::model::font::text_width;
use crate::model::units::decimal;
use crate::model::*;
use crate::render::{Prim, Sheet, Style, plot_layout, plot_model};

#[derive(Clone, Debug)]
pub struct SheetOptions {
    /// Sheet size in millimetres.
    pub paper: Vec2,
    /// Dimension in inches rather than millimetres.
    pub inch: bool,
    /// Title block cells after the first: label and value.
    pub title: String,
    pub cells: Vec<(String, String)>,
    /// Add dimensions; otherwise only those already in the drawing show.
    pub dims: bool,
}

pub const DIM_LAYER: &str = "Dimensions";
/// The style of dimensions a person places on the part; a sheet sizes them to suit its scale.
pub const OWN_STYLE: &str = "gnomon";
const DIM_STYLE: &str = "Sheet";
const TXT: f64 = 2.5;

/// Standard drawing scales, paper to part, largest first.
const SCALES: [(f64, &str); 19] = [
    (20.0, "20:1"),
    (10.0, "10:1"),
    (5.0, "5:1"),
    (4.0, "4:1"),
    (2.0, "2:1"),
    (1.0, "1:1"),
    (0.5, "1:2"),
    (0.4, "1:2.5"),
    (0.25, "1:4"),
    (0.2, "1:5"),
    (0.1, "1:10"),
    (0.05, "1:20"),
    (0.04, "1:25"),
    (0.02, "1:50"),
    (0.01, "1:100"),
    (0.005, "1:200"),
    (0.002, "1:500"),
    (0.001, "1:1000"),
    (0.0002, "1:5000"),
];

/// Move wanted positions apart to at least `gap` between neighbours, as little as possible.
/// Each item has a half-width; positions come back in the same order.
fn spread(want: &[(f64, f64)], gap: f64) -> Vec<f64> {
    // Blocks of touching items settle at the mean of what their members want.
    let mut order: Vec<usize> = (0..want.len()).collect();
    order.sort_by(|&a, &b| want[a].0.total_cmp(&want[b].0));
    struct B {
        items: Vec<usize>,
        sum: f64,
        width: f64,
    }
    let mut blocks: Vec<B> = Vec::new();
    let w = |i: usize| 2.0 * want[i].1 + gap;
    for &i in &order {
        blocks.push(B { items: vec![i], sum: want[i].0, width: w(i) });
        while blocks.len() > 1 {
            let n = blocks.len();
            let (a, b) = (&blocks[n - 2], &blocks[n - 1]);
            let (ca, cb) = (a.sum / a.items.len() as f64, b.sum / b.items.len() as f64);
            if ca + a.width / 2.0 <= cb - b.width / 2.0 {
                break;
            }
            let b = blocks.pop().unwrap();
            let a = blocks.last_mut().unwrap();
            // Shift the wants of the joined items to the centre of the joint block.
            a.sum += b.sum;
            a.width += b.width;
            a.items.extend(b.items);
        }
    }
    let mut out = vec![0.0; want.len()];
    for b in blocks {
        let mut x = b.sum / b.items.len() as f64 - b.width / 2.0;
        for i in b.items {
            out[i] = x + w(i) / 2.0;
            x += w(i);
        }
    }
    out
}

/// Distinct values, most wanted first in `v`, no two closer than `apart`, at most `max`, sorted.
fn pick(v: Vec<f64>, apart: f64, max: usize) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for x in v {
        if out.len() < max && out.iter().all(|o| (o - x).abs() > apart) {
            out.push(x);
        }
    }
    out.sort_by(|a, b| a.total_cmp(b));
    out
}

/// A round-ended slot: overall length, width, and the centre.
fn slot(c: &Check, l: &crate::check::Loop) -> Option<(f64, f64, Vec2)> {
    let (mut lines, mut arcs) = (vec![], vec![]);
    for r in &l.run {
        match &c.pieces.get(r.0)?.curve {
            Curve2::Line(x) => lines.push(*x),
            Curve2::Arc(a) => arcs.push(*a),
            _ => return None,
        }
    }
    let t = 1e-3 * l.len;
    let r = arcs.first()?.r;
    let turned: f64 = arcs.iter().map(|a| a.sweep.abs()).sum();
    if lines.len() != 2 || arcs.iter().any(|a| (a.r - r).abs() > t) || (turned - std::f64::consts::TAU).abs() > 1e-2 || (lines[0].len() - lines[1].len()).abs() > t {
        return None;
    }
    Some((lines[0].len() + 2.0 * r, 2.0 * r, l.bbox.center()))
}

/// A copy of the drawing in millimetres or inches with a dimensioned sheet as its first layout.
pub fn drawing_sheet(dwg: &Drawing, check: &Check, o: &SheetOptions) -> Drawing {
    let mut d = dwg.clone();
    let unit = if o.inch { 25.4 } else { 1.0 };
    let k = check.unit / unit;
    if (k - 1.0).abs() > 1e-12 {
        scale_drawing(&mut d, k);
    }
    d.header.insunits = if o.inch { 1 } else { 4 };
    d.header.measurement = i16::from(!o.inch);
    let b = if check.bbox.is_empty() { d.extents() } else { Bbox2::new(check.bbox.min * k, check.bbox.max * k) };
    if o.dims {
        // The sheet has its own dimensions and callouts; the file's would sit under them.
        let own = |e: &Entity| matches!(&e.kind, EntityKind::Dimension(x) if x.style == OWN_STYLE);
        d.entities.retain(|e| own(e) || !matches!(e.kind, EntityKind::Dimension(_) | EntityKind::Leader(_) | EntityKind::Text(_) | EntityKind::MText(_) | EntityKind::Hatch(_)));
    }
    // Extents include notes the file already has around the part.
    let all = d.extents();
    let extra = if all.is_empty() { b } else { b.union(&all) };
    let shown = if extra.diag() < 2.5 * b.diag() { extra } else { b };

    // Room for dimensions round the part, in millimetres of paper: left, bottom, right, top.
    let (edge, block) = (8.0, 16.0);
    let g = if o.dims { [27.0, 27.0, 32.0, 17.0] } else { [6.0; 4] };
    let avail = o.paper - v2(2.0 * edge + g[0] + g[2], 2.0 * edge + block + g[1] + g[3]);
    let fit = (avail.x / (shown.width() * unit).max(1e-9)).min(avail.y / (shown.height() * unit).max(1e-9));
    let (ratio, scale_name) = SCALES.iter().copied().find(|s| s.0 <= fit * 1.0001).unwrap_or(SCALES[SCALES.len() - 1]);
    // Paper millimetres per drawing unit.
    let s = ratio * unit;

    if let Some(own) = d.dim_styles.iter_mut().find(|x| x.name == OWN_STYLE) {
        own.dimscale = 1.0 / s;
        own.dimlfac = 1.0;
        own.dimdec = if o.inch { 3 } else { 2 };
    }
    if o.dims {
        dimension(&mut d, check, k, b, s, o.inch, g);
    }

    let name = "Drawing";
    let mut lay = Layout::new(name, o.paper.x, o.paper.y);
    let (w, h) = (o.paper.x, o.paper.y);
    let port = v2(w - 2.0 * edge, h - 2.0 * edge - block);
    let vc = v2(edge + port.x / 2.0, edge + block + port.y / 2.0);
    // The part sits in the middle of the room left by its dimensions.
    let shift = v2((g[0] - g[2]) / 2.0, (g[1] - g[3]) / 2.0) * (1.0 / s);
    lay.viewports.push(Viewport { center: vc, width: port.x - 0.4, height: port.y - 0.4, view_center: shown.center() - shift, view_height: (port.y - 0.4) / s, frozen_layers: vec![], locked: true });
    // Border and title block.
    let props = |lw: i16| Props { lineweight: lw, color: Color::Aci(7), ..Props::default() };
    let rect = |a: Vec2, b: Vec2, lw: i16| Entity::with_props(EntityKind::Polyline { pl: Polyline2::rect(a, b), width: 0.0, elevation: 0.0 }, props(lw));
    let line = |a: Vec2, b: Vec2| Entity::with_props(EntityKind::Line { a: a.to3(0.0), b: b.to3(0.0) }, props(18));
    lay.entities.push(rect(v2(edge, edge), v2(w - edge, h - edge), 50));
    lay.entities.push(rect(v2(edge, edge), v2(w - edge, edge + block), 35));
    let show = |v: f64| if o.inch { decimal(v, 3, true, '.') } else { decimal(v, 2, true, '.') };
    let u = if o.inch { "in" } else { "mm" };
    let mut cells: Vec<(String, String)> = vec![("Part".into(), o.title.clone()), ("Size".into(), format!("{} x {} {u}", show(b.width()), show(b.height())))];
    cells.extend(o.cells.iter().cloned());
    cells.push(("Scale".into(), scale_name.into()));
    // Column widths follow the text; long values are set smaller.
    let val = 3.0;
    let need: Vec<f64> = cells.iter().map(|c| text_width(&c.1, val, 1.0).max(text_width(&c.0, 1.8, 1.0)) + 5.0).collect();
    let room = w - 2.0 * edge;
    let total: f64 = need.iter().sum();
    let mut x = edge;
    for (i, (label, value)) in cells.iter().enumerate() {
        let cw = if total <= room { need[i] + (room - total) * if i == 0 { 1.0 } else { 0.0 } } else { need[i] * room / total };
        if i > 0 {
            lay.entities.push(line(v2(x, edge), v2(x, edge + block)));
        }
        let th = val * ((cw - 4.0) / text_width(value, val, 1.0).max(1e-9)).min(1.0);
        lay.entities.push(Entity::with_props(EntityKind::Text(Text::new(v2(x + 2.0, edge + block - 4.6), 1.8, label)), props(13)));
        lay.entities.push(Entity::with_props(EntityKind::Text(Text::new(v2(x + 2.0, edge + 4.0), th, value)), props(25)));
        x += cw;
    }
    d.layouts.retain(|l| !l.name.eq_ignore_ascii_case(name) && !(l.viewports.is_empty() && l.entities.is_empty()));
    d.layouts.insert(0, lay);
    d
}

/// Dimensions for the part: ordinates along two sides, overall sizes, and a callout for each
/// size of hole, slot and corner. `k` scales the check's coordinates into the drawing's.
fn dimension(d: &mut Drawing, c: &Check, k: f64, b: Bbox2, s: f64, inch: bool, room: [f64; 4]) {
    let mm = 1.0 / s; // one millimetre of paper, in drawing units
    if d.layer(DIM_LAYER).is_none() {
        d.layers.push(Layer { color: Color::Aci(5), lineweight: 18, ..Layer::new(DIM_LAYER) });
    }
    d.dim_styles.retain(|x| x.name != DIM_STYLE);
    d.dim_styles.push(DimStyle { name: DIM_STYLE.into(), dimscale: mm, dimtxt: TXT, dimasz: 2.2, dimexo: 1.0, dimdec: if inch { 3 } else { 2 }, ..DimStyle::standard() });
    let props = Props { layer: DIM_LAYER.into(), ..Props::default() };
    let mut out: Vec<EntityKind> = Vec::new();
    let mut dim = |mut x: Dimension| {
        x.style = DIM_STYLE.into();
        out.push(EntityKind::Dimension(Box::new(x)));
    };

    // Where things are: the ends first, then holes, then straight edges of the outline.
    let (mut xs, mut ys) = (vec![b.min.x, b.max.x], vec![b.min.y, b.max.y]);
    for l in c.loops.iter().filter(|l| l.depth % 2 == 1) {
        let p = l.circle.map(|x| x.0).unwrap_or_else(|| l.bbox.center()) * k;
        xs.push(p.x);
        ys.push(p.y);
    }
    for l in c.loops.iter().filter(|l| l.depth % 2 == 0) {
        for r in &l.run {
            if let Some(Curve2::Line(x)) = c.pieces.get(r.0).map(|p| &p.curve) {
                let v = x.dir();
                if x.len() * k * s > 2.0 {
                    if v.x.abs() < 1e-6 * x.len() {
                        xs.push(x.a.x * k);
                    }
                    if v.y.abs() < 1e-6 * x.len() {
                        ys.push(x.a.y * k);
                    }
                }
            }
        }
    }
    let pitch = TXT * 1.7;
    let most = |len: f64| ((len * s + 16.0) / pitch) as usize;
    let xs = pick(xs, 0.004 * 25.4_f64.powi(-i32::from(inch)), most(b.width()).clamp(2, 40));
    let ys = pick(ys, 0.004 * 25.4_f64.powi(-i32::from(inch)), most(b.height()).clamp(2, 40));
    let origin = b.min;
    let half = pitch / 2.0 * mm;
    let at = spread(&xs.iter().map(|&x| (x, half)).collect::<Vec<_>>(), 0.0);
    for (x, p) in xs.iter().zip(&at) {
        dim(Dimension::ordinate(origin, v2(*x, b.min.y), v2(*p, b.min.y - 8.0 * mm), true));
    }
    let at = spread(&ys.iter().map(|&y| (y, half)).collect::<Vec<_>>(), 0.0);
    for (y, p) in ys.iter().zip(&at) {
        dim(Dimension::ordinate(origin, v2(b.min.x, *y), v2(b.min.x - 8.0 * mm, *p), false));
    }
    // Overall sizes, their extension lines starting clear of the ordinates.
    let (low, left) = (b.min.y - (room[1] - 7.0) * mm, b.min.x - (room[0] - 7.0) * mm);
    dim(Dimension::linear(v2(b.min.x, low), v2(b.max.x, low), v2(b.min.x, low - 3.0 * mm), 0.0));
    dim(Dimension::linear(v2(left, b.min.y), v2(left, b.max.y), v2(left - 3.0 * mm, b.min.y), std::f64::consts::FRAC_PI_2));

    // Callouts. Holes and slots are named along the top, corner radii down the right.
    let tol = (4.0 * c.tolerance() * k).max(1e-9);
    let show = |v: f64| decimal(v, if inch { 3 } else { 2 }, true, '.');
    let times = |n: usize| if n > 1 { format!("{n}x ") } else { String::new() };
    struct Group {
        key: (f64, f64),
        n: usize,
        /// Centre and radius of the member the leader goes to.
        p: Vec2,
        r: f64,
        ang: f64,
    }
    let mut top: Vec<Group> = Vec::new();
    let mut side: Vec<Group> = Vec::new();
    let join = |v: &mut Vec<Group>, key: (f64, f64), p: Vec2, r: f64, ang: f64, better: &dyn Fn(Vec2, Vec2) -> bool| match v
        .iter_mut()
        .find(|g| (g.key.0 - key.0).abs() <= tol && (g.key.1 - key.1).abs() <= tol)
    {
        Some(g) => {
            g.n += 1;
            if better(p, g.p) {
                (g.p, g.r, g.ang) = (p, r, ang);
            }
        }
        None => v.push(Group { key, n: 1, p, r, ang }),
    };
    let higher = |a: Vec2, b: Vec2| a.y > b.y + tol || (a.y - b.y).abs() <= tol && a.x < b.x;
    let righter = |a: Vec2, b: Vec2| a.x > b.x + tol || (a.x - b.x).abs() <= tol && a.y > b.y;
    for l in &c.loops {
        if let Some((o, r)) = l.circle {
            if l.depth % 2 == 1 || c.loops.len() > 1 {
                join(&mut top, (2.0 * r * k, 0.0), o * k, r * k, 0.0, &higher);
            }
        } else if let Some((len, wid, o)) = slot(c, l) {
            join(&mut top, (len * k, wid * k), o * k, wid * k / 2.0, 0.0, &higher);
        } else {
            for r in &l.run {
                if let Some(Curve2::Arc(a)) = c.pieces.get(r.0).map(|p| &p.curve) {
                    let m = a.mid() * k;
                    join(&mut side, (a.r * k, 0.0), m, 0.0, (a.mid() - a.c).angle(), &righter);
                }
            }
        }
    }
    top.sort_by(|a, b| b.n.cmp(&a.n));
    side.sort_by(|a, b| b.n.cmp(&a.n));
    side.truncate((((b.height() * s) + 10.0) / (TXT * 2.0)) as usize);
    let text = |p: Vec2, t: &str, h: HAlign| {
        let mut x = Text::justified(p, TXT * mm, t, h, VAlign::Middle);
        x.style = "Standard".into();
        x
    };
    let mut notes: Vec<EntityKind> = Vec::new();
    let labels: Vec<String> = top.iter().map(|g| if g.key.1 > 0.0 { format!("{}{} x {}", times(g.n), show(g.key.0), show(g.key.1)) } else { format!("{}%%c{}", times(g.n), show(g.key.0)) }).collect();
    // Keep as many callouts as fit across the sheet.
    let wide = (b.width() * s + room[0] + room[2] - 10.0).max(40.0);
    let mut used = 0.0;
    let keep = labels.iter().take_while(|t| {
        used += text_width(t, TXT, 1.0) + 4.0;
        used <= wide
    });
    let keep = keep.count();
    let want: Vec<(f64, f64)> = (0..keep).map(|i| (top[i].p.x + 6.0 * mm, text_width(&labels[i], TXT, 1.0) / 2.0 * mm)).collect();
    let row = b.max.y + 11.0 * mm;
    for (i, x) in spread(&want, 4.0 * mm).into_iter().enumerate() {
        let g = &top[i];
        let foot = v2(x, row - TXT * 0.5 * mm - 1.0 * mm);
        let tip = g.p + (foot - g.p).norm() * g.r;
        notes.push(EntityKind::Leader(Leader { pts: vec![tip, foot], arrow: true, style: DIM_STYLE.into() }));
        notes.push(EntityKind::Text(text(v2(x, row), &labels[i], HAlign::Center)));
    }
    let want: Vec<(f64, f64)> = side.iter().map(|g| (g.p.y + 5.0 * mm, TXT * 0.8 * mm)).collect();
    let col = b.max.x + 11.0 * mm;
    for (i, y) in spread(&want, 0.0).into_iter().enumerate() {
        let g = &side[i];
        let foot = v2(col - 1.0 * mm, y);
        notes.push(EntityKind::Leader(Leader { pts: vec![g.p, foot], arrow: true, style: DIM_STYLE.into() }));
        notes.push(EntityKind::Text(text(v2(col, y), &format!("{}R{}", times(g.n), show(g.key.0)), HAlign::Left)));
    }
    // Centre marks.
    for l in &c.loops {
        if let Some((o, r)) = l.circle {
            let (o, r) = (o * k, r * k);
            if r * s > 0.8 && c.loops.len() <= 400 {
                let e = r + (1.5 * mm).min(r * 0.5);
                for v in [v2(e, 0.0), v2(0.0, e)] {
                    notes.push(EntityKind::Line { a: (o - v).to3(0.0), b: (o + v).to3(0.0) });
                }
            }
        }
    }
    for kind in out.into_iter().chain(notes) {
        d.add_raw(Entity::with_props(kind, props.clone()));
    }
}

/// The first layout as a sheet ready to plot.
pub fn plot_first(d: &Drawing) -> Option<Sheet> {
    let mut s = d.layouts.first().map(|l| plot_layout(d, l))?;
    darken(&mut s);
    Some(s)
}

/// Colours picked for a black screen, made dark enough to read on white paper.
pub fn darken(s: &mut Sheet) {
    for p in &mut s.prims {
        let c = match p {
            Prim::Path { style, .. } => &mut style.rgb,
            Prim::Fill { rgb, .. } => rgb,
        };
        let light = 0.3 * c.0 as f64 + 0.59 * c.1 as f64 + 0.11 * c.2 as f64;
        if light > 100.0 {
            let k = |v: u8| (v as f64 * 100.0 / light) as u8;
            *c = if c.0 == c.1 && c.1 == c.2 { (0, 0, 0) } else { (k(c.0), k(c.1), k(c.2)) };
        }
    }
}

/// Scale a drawing about the origin, annotation with it.
pub fn rescale(d: &mut Drawing, k: f64) {
    scale_drawing(d, k);
}

/// How the sheets of a full-size template fall: the paper as turned, sheets across and up.
fn tiling(unit: f64, area: Bbox2, paper: Vec2) -> (Vec2, usize, usize) {
    let size = v2(area.width(), area.height()) * unit;
    let tiles = |p: Vec2| {
        let a = page(p);
        let n = |len: f64, a: f64| if len <= a { 1 } else { ((len - LAP) / (a - LAP)).ceil().max(1.0) as usize };
        (n(size.x, a.x), n(size.y, a.y))
    };
    // Whichever way round takes fewer sheets.
    let turned = v2(paper.y, paper.x);
    let (t1, t2) = (tiles(paper), tiles(turned));
    if t1.0 * t1.1 <= t2.0 * t2.1 { (paper, t1.0, t1.1) } else { (turned, t2.0, t2.1) }
}

/// How many sheets [`template`] takes.
pub fn template_count(unit: f64, area: Bbox2, paper: Vec2) -> usize {
    let (_, nx, ny) = tiling(unit, area, paper);
    nx * ny
}

/// The paper as turned, and the part of the drawing each sheet of [`template`] shows, in order.
pub fn template_tiles(unit: f64, area: Bbox2, paper: Vec2) -> (Vec2, Vec<Bbox2>) {
    let (paper, nx, ny) = tiling(unit, area, paper);
    let a = page(paper);
    let step = v2(a.x - LAP, a.y - LAP);
    // The part in the middle of the grid.
    let whole = v2(a.x + step.x * (nx - 1) as f64, a.y + step.y * (ny - 1) as f64);
    let start = area.center() - whole * (0.5 / unit);
    let tile = |i: usize, j: usize| {
        let lo = start + v2(step.x * i as f64, step.y * j as f64) * (1.0 / unit);
        Bbox2::new(lo, lo + a * (1.0 / unit))
    };
    (paper, (0..ny).rev().flat_map(|j| (0..nx).map(move |i| (i, j))).map(|(i, j)| tile(i, j)).collect())
}

const MARGIN: f64 = 8.0;
const LAP: f64 = 10.0;
const FOOT: f64 = 7.0;

/// The part of a template sheet that shows the drawing.
fn page(p: Vec2) -> Vec2 {
    v2(p.x - 2.0 * MARGIN, p.y - 2.0 * MARGIN - FOOT)
}

/// The drawing at full size over as many sheets as it takes, overlapping by 10 mm, each with
/// corner marks to line up by, its place in the grid, and a 100 mm (or 4 inch) line to measure.
pub fn template(d: &Drawing, unit: f64, area: Bbox2, paper: Vec2, inch: bool) -> Vec<Sheet> {
    let (margin, lap, foot) = (MARGIN, LAP, FOOT);
    let (_, nx, ny) = tiling(unit, area, paper);
    let (paper, tiles) = template_tiles(unit, area, paper);
    let thin = Style { rgb: (120, 120, 120), width: 0.1 };
    let dark = Style { rgb: (0, 0, 0), width: 0.18 };
    let path = |pts: Vec<Vec2>, style: Style| Prim::Path { pts, closed: false, style, handle: 0 };
    let mut out = Vec::new();
    for j in (0..ny).rev() {
        for i in 0..nx {
            let win = tiles[out.len()];
            // plot_model centres its window on the sheet; the footer pushes the page area up.
            let c = win.center() - v2(0.0, foot / 2.0) * (1.0 / unit);
            let mut sh = plot_model(d, paper, margin, Some(unit), Some(Bbox2::new(c, c)));
            let clip = Bbox2::new(v2(margin, margin + foot), v2(paper.x - margin, paper.y - margin));
            sh.prims = sh.prims.iter().flat_map(|p| crate::render::clip_prim(p, &clip)).collect();
            darken(&mut sh);
            if nx * ny > 1 {
                // Trim lines half way into each overlap, with crosses where four sheets meet.
                for (on, x) in [(i > 0, clip.min.x + lap / 2.0), (i + 1 < nx, clip.max.x - lap / 2.0)] {
                    if on {
                        sh.prims.push(path(vec![v2(x, clip.min.y), v2(x, clip.max.y)], thin));
                    }
                }
                for (on, y) in [(j > 0, clip.min.y + lap / 2.0), (j + 1 < ny, clip.max.y - lap / 2.0)] {
                    if on {
                        sh.prims.push(path(vec![v2(clip.min.x, y), v2(clip.max.x, y)], thin));
                    }
                }
            }
            let (len, parts, label) = if inch { (101.6, 8, "4 in at full size: check with a ruler") } else { (100.0, 10, "100 mm at full size: check with a ruler") };
            let y = margin + 2.0;
            sh.prims.push(path(vec![v2(margin, y), v2(margin + len, y)], dark));
            for t in 0..=parts {
                let x = margin + len * t as f64 / parts as f64;
                sh.prims.push(path(vec![v2(x, y), v2(x, y + if t % (parts / 2) == 0 { 2.4 } else { 1.4 })], dark));
            }
            let mut say = |t: &str, p: Vec2, h: HAlign| {
                for st in explode::text_world_strokes(&Text::justified(p, 2.4, t, h, VAlign::Baseline)) {
                    sh.prims.push(path(st, dark));
                }
            };
            say(label, v2(margin + len + 4.0, y), HAlign::Left);
            if nx * ny > 1 {
                say(&format!("Row {} of {ny}, sheet {} of {nx}", ny - j, i + 1), v2(paper.x - margin, y), HAlign::Right);
            }
            out.push(sh);
        }
    }
    out
}
