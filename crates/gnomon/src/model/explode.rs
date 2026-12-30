//! Expansion of compound entities (block references, dimensions, hatches,
//! multi-line text, leaders, regions) into simple entities, with transforms
//! applied and ByBlock / layer-0 properties inherited the way AutoCAD does.

use super::Drawing;
use super::color::Color;
use super::dim;
use super::entity::*;
use super::font;
use crate::geom::*;
use crate::math::*;

const MAX_DEPTH: u32 = 16;

/// Child properties inside a block reference or generated geometry.
pub fn inherit(child: &Props, parent: &Props) -> Props {
    let mut p = child.clone();
    if p.layer == "0" {
        p.layer = parent.layer.clone();
    }
    if p.color == Color::ByBlock {
        p.color = parent.color;
    }
    if p.linetype.eq_ignore_ascii_case("ByBlock") {
        p.linetype = parent.linetype.clone();
    }
    if p.lineweight == -2 {
        p.lineweight = parent.lineweight;
    }
    p.ltscale *= parent.ltscale;
    p
}

/// Simple kinds draw directly: points, curves, single-line text, fills, 3D faces and meshes.
pub fn is_simple(k: &EntityKind) -> bool {
    match k {
        EntityKind::Hatch(h) => h.solid,
        EntityKind::Insert(_) | EntityKind::Dimension(_) | EntityKind::MText(_) | EntityKind::Leader(_) | EntityKind::Region(_) | EntityKind::AttDef(_) => false,
        _ => true,
    }
}

/// Expand `e` (transformed by `x`) into simple entities.
pub fn expand(dwg: &Drawing, e: &Entity, x: &Xform2, depth: u32) -> Vec<Entity> {
    expand_noting(dwg, e, x, depth).into_iter().map(|p| p.0).collect()
}

/// Like [`expand`], telling for each part whether it came from annotation (a dimension, leader or
/// hatch), at whatever depth of block that was.
pub fn expand_noting(dwg: &Drawing, e: &Entity, x: &Xform2, depth: u32) -> Vec<(Entity, bool)> {
    let mut out = Out { parts: Vec::new(), note: false };
    expand_into(dwg, e, x, depth, &mut out);
    out.parts
}

struct Out {
    parts: Vec<(Entity, bool)>,
    note: bool,
}

fn push(out: &mut Out, kind: EntityKind, props: &Props, x: &Xform2, handle: Handle) {
    let k = if *x == Xform2::IDENTITY { kind } else { kind.transform(x) };
    out.parts.push((Entity { handle, props: props.clone(), kind: k }, out.note));
}

fn expand_into(dwg: &Drawing, e: &Entity, x: &Xform2, depth: u32, out: &mut Out) {
    let outer = out.note;
    out.note |= matches!(e.kind, EntityKind::Dimension(_) | EntityKind::Leader(_) | EntityKind::Hatch(_));
    expand_kind(dwg, e, x, depth, out);
    out.note = outer;
}

fn expand_kind(dwg: &Drawing, e: &Entity, x: &Xform2, depth: u32, out: &mut Out) {
    if depth > MAX_DEPTH {
        return;
    }
    match &e.kind {
        EntityKind::Insert(ins) => {
            let Some(b) = dwg.block(&ins.block) else { return };
            let base = b.base.xy();
            for col in 0..ins.cols.max(1) {
                for row in 0..ins.rows.max(1) {
                    let cx = *x * ins.xform(base, col, row);
                    for child in &b.entities {
                        if let EntityKind::AttDef(a) = &child.kind {
                            // Attribute definitions show through only when constant.
                            if !a.constant {
                                continue;
                            }
                        }
                        let c = Entity { handle: e.handle, props: inherit(&child.props, &e.props), kind: child.kind.clone() };
                        expand_into(dwg, &c, &cx, depth + 1, out);
                    }
                }
            }
            for a in &ins.attribs {
                if !a.invisible {
                    push(out, EntityKind::Text(a.text.clone()), &e.props, x, e.handle);
                }
            }
        }
        EntityKind::Dimension(d) => {
            // A stored graphics block (from a file) is authoritative until the dimension is edited.
            let ents = match dwg.block(&d.block).filter(|_| !d.block.is_empty()) {
                Some(b) => b.entities.clone(),
                None => dim::graphics(dwg, d).0,
            };
            for c in ents {
                let p = inherit(&c.props, &e.props);
                let c = Entity { handle: e.handle, props: p, kind: c.kind };
                expand_into(dwg, &c, x, depth + 1, out);
            }
        }
        EntityKind::Hatch(h) if !h.solid => {
            for s in h.strokes() {
                push(out, EntityKind::Line { a: s.a.to3(h.elevation), b: s.b.to3(h.elevation) }, &e.props, x, e.handle);
            }
        }
        EntityKind::MText(m) => {
            for t in mtext_lines(m) {
                push(out, EntityKind::Text(t), &e.props, x, e.handle);
            }
        }
        EntityKind::Leader(l) => {
            if l.pts.len() >= 2 {
                push(out, EntityKind::Polyline { pl: Polyline2::from_points(&l.pts, false), width: 0.0, elevation: 0.0 }, &e.props, x, e.handle);
                if l.arrow {
                    let ds = dwg.dim_style(&l.style);
                    let a = ds.s(ds.dimasz);
                    let tip = l.pts[0];
                    let dir = (l.pts[0] - l.pts[1]).norm();
                    let n = dir.perp();
                    let b1 = tip - dir * a + n * (a / 6.0);
                    let b2 = tip - dir * a - n * (a / 6.0);
                    push(out, EntityKind::Solid2d { pts: [tip, b1, b2, b2] }, &e.props, x, e.handle);
                }
            }
        }
        EntityKind::Region(r) => {
            for l in &r.loops {
                push(out, EntityKind::Polyline { pl: l.clone(), width: 0.0, elevation: 0.0 }, &e.props, x, e.handle);
            }
        }
        EntityKind::AttDef(a) => {
            // Outside a block an attribute definition displays its tag.
            let mut t = a.text.clone();
            t.value = a.tag.clone();
            push(out, EntityKind::Text(t), &e.props, x, e.handle);
        }
        k => push(out, k.clone(), &e.props, x, e.handle),
    }
}

/// Explode one level (EXPLODE): block references to their transformed entities, polylines to
/// lines and arcs, dimensions and hatches to their graphics, multi-line text to text lines.
pub fn explode_once(dwg: &Drawing, e: &Entity) -> Option<Vec<Entity>> {
    let mut out = Vec::new();
    match &e.kind {
        EntityKind::Insert(ins) => {
            let b = dwg.block(&ins.block)?;
            let base = b.base.xy();
            for col in 0..ins.cols.max(1) {
                for row in 0..ins.rows.max(1) {
                    let cx = ins.xform(base, col, row);
                    for child in &b.entities {
                        if matches!(child.kind, EntityKind::AttDef(_)) {
                            continue;
                        }
                        out.push(Entity { handle: 0, props: inherit(&child.props, &e.props), kind: child.kind.transform(&cx) });
                    }
                }
            }
            for a in &ins.attribs {
                out.push(Entity { handle: 0, props: e.props.clone(), kind: EntityKind::Text(a.text.clone()) });
            }
        }
        EntityKind::Polyline { pl, elevation, .. } => {
            for s in pl.segs() {
                let c = match s {
                    Seg::Line(l) => Curve2::Line(l),
                    Seg::Arc(a) => Curve2::Arc(a),
                };
                out.push(Entity { handle: 0, props: e.props.clone(), kind: EntityKind::from_curve(&c, *elevation) });
            }
        }
        EntityKind::Polyline3d { pts, closed } => {
            let n = pts.len();
            let m = if *closed { n } else { n.saturating_sub(1) };
            for i in 0..m {
                out.push(Entity { handle: 0, props: e.props.clone(), kind: EntityKind::Line { a: pts[i], b: pts[(i + 1) % n] } });
            }
        }
        EntityKind::Dimension(_) | EntityKind::Hatch(_) | EntityKind::MText(_) | EntityKind::Leader(_) | EntityKind::Region(_) => {
            for mut c in expand(dwg, e, &Xform2::IDENTITY, 0) {
                c.handle = 0;
                out.push(c);
            }
        }
        _ => return None,
    }
    Some(out)
}

/// Strip MTEXT format codes and split into paragraphs.
pub fn mtext_plain(s: &str) -> Vec<String> {
    let mut paras = vec![String::new()];
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '\\' if i + 1 < c.len() => {
                let k = c[i + 1];
                match k {
                    'P' | 'X' => {
                        paras.push(String::new());
                        i += 2;
                    }
                    '~' => {
                        paras.last_mut().unwrap().push(' ');
                        i += 2;
                    }
                    '\\' | '{' | '}' => {
                        paras.last_mut().unwrap().push(k);
                        i += 2;
                    }
                    'L' | 'l' | 'O' | 'o' | 'K' | 'k' => i += 2,
                    'S' => {
                        // Stacked fraction \Snum^den; → num/den
                        let mut j = i + 2;
                        let mut t = String::new();
                        while j < c.len() && c[j] != ';' {
                            t.push(if c[j] == '^' || c[j] == '#' { '/' } else { c[j] });
                            j += 1;
                        }
                        paras.last_mut().unwrap().push_str(&t);
                        i = j + 1;
                    }
                    _ => {
                        // Codes with an argument up to ';' (\H, \W, \f, \C, \T, \Q, \A, \p).
                        let mut j = i + 2;
                        while j < c.len() && c[j] != ';' {
                            j += 1;
                        }
                        i = j + 1;
                    }
                }
            }
            '{' | '}' => i += 1,
            '\n' => {
                paras.push(String::new());
                i += 1;
            }
            ch => {
                paras.last_mut().unwrap().push(ch);
                i += 1;
            }
        }
    }
    paras
}

/// Lay out multi-line text into single-line text entities (word wrap at the reference width).
pub fn mtext_lines(m: &MText) -> Vec<Text> {
    let h = m.height;
    let mut lines: Vec<String> = Vec::new();
    for para in mtext_plain(&m.value) {
        if m.width <= 0.0 {
            lines.push(para);
            continue;
        }
        let mut cur = String::new();
        for word in para.split(' ') {
            let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if !cur.is_empty() && font::text_width(&cand, h, 1.0) > m.width {
                lines.push(std::mem::take(&mut cur));
                cur = word.to_string();
            } else {
                cur = cand;
            }
        }
        lines.push(cur);
    }
    let spacing = h * 5.0 / 3.0 * if m.line_spacing > 0.0 { m.line_spacing } else { 1.0 };
    let n = lines.len();
    let total = h + spacing * (n.saturating_sub(1)) as f64;
    let attach = m.attach.clamp(1, 9);
    let row = (attach - 1) / 3; // 0 top, 1 middle, 2 bottom
    let colm = (attach - 1) % 3; // 0 left, 1 centre, 2 right
    let first_base = match row {
        0 => -h,
        1 => -h + total / 2.0,
        _ => -h + total,
    };
    let rot = Xform2::translate(m.at) * Xform2::rotate(m.rotation);
    lines
        .into_iter()
        .enumerate()
        .map(|(i, s)| {
            let w = font::text_width(&s, h, 1.0);
            let x = match colm {
                0 => 0.0,
                1 => -w / 2.0,
                _ => -w,
            };
            let y = first_base - spacing * i as f64;
            let mut t = Text::new(rot.apply(v2(x, y)), h, &s);
            t.rotation = m.rotation;
            t.style = m.style.clone();
            t
        })
        .collect()
}

/// Baseline-left origin, direction angle, height and width factor of a text after justification.
pub fn text_placement(t: &Text) -> (Vec2, f64, f64, f64) {
    let mut h = t.height;
    let mut wf = if t.width_factor > 0.0 { t.width_factor } else { 1.0 };
    let mut rot = t.rotation;
    let w = font::text_width(&t.value, h, wf);
    if t.is_left_baseline() {
        return (t.at, rot, h, wf);
    }
    match t.halign {
        HAlign::Aligned | HAlign::Fit => {
            let d = t.align_pt - t.at;
            let len = d.len();
            if len > 1e-12 && w > 1e-12 {
                rot = d.angle();
                if t.halign == HAlign::Aligned {
                    h *= len / w;
                } else {
                    wf *= len / w;
                }
            }
            return (t.at, rot, h, wf);
        }
        _ => {}
    }
    let u = Vec2::from_angle(rot);
    let v = u.perp();
    let p = t.align_pt;
    let dx = match t.halign {
        HAlign::Center | HAlign::Middle => -w / 2.0,
        HAlign::Right => -w,
        _ => 0.0,
    };
    let dy = if t.halign == HAlign::Middle {
        -h / 2.0
    } else {
        match t.valign {
            VAlign::Baseline => 0.0,
            VAlign::Bottom => h * 3.0 / font::CAP,
            VAlign::Middle => -h / 2.0,
            VAlign::Top => -h,
        }
    };
    (p + u * dx + v * dy, rot, h, wf)
}

/// Stroke polylines of a text entity in world coordinates.
pub fn text_world_strokes(t: &Text) -> Vec<Vec<Vec2>> {
    let (o, rot, h, wf) = text_placement(t);
    let mut x = Xform2::translate(o) * Xform2::rotate(rot);
    if t.backward || t.upside_down {
        let w = font::text_width(&t.value, h, wf);
        let sx = if t.backward { -1.0 } else { 1.0 };
        let sy = if t.upside_down { -1.0 } else { 1.0 };
        let shift = if t.backward { w } else { 0.0 };
        x = x * Xform2::translate(v2(shift, 0.0)) * Xform2::scale(sx, sy);
    }
    font::text_strokes(&t.value, h, wf, t.oblique).into_iter().map(|s| s.into_iter().map(|p| x.apply(p)).collect()).collect()
}

/// Bounding box of a simple entity.
pub fn simple_bbox(e: &Entity) -> Bbox2 {
    match &e.kind {
        EntityKind::Point { p, .. } => Bbox2::from_points([p.xy()]),
        EntityKind::Text(t) => {
            let (o, rot, h, wf) = text_placement(t);
            let w = font::text_width(&t.value, h, wf);
            let u = Vec2::from_angle(rot);
            let v = u.perp();
            Bbox2::from_points([o, o + u * w, o + v * h, o + u * w + v * h])
        }
        EntityKind::Solid2d { pts } => Bbox2::from_points(pts.iter().copied()),
        EntityKind::Face3d { pts } => Bbox2::from_points(pts.iter().map(|p| p.xy())),
        EntityKind::Mesh(m) => Bbox2::from_points(m.verts.iter().map(|p| p.xy())),
        EntityKind::Solid3d(b) => Bbox2::from_points(b.verts.iter().map(|p| p.xy())),
        EntityKind::Hatch(h) => h.loops.iter().fold(Bbox2::EMPTY, |b, l| b.union(&l.bbox())),
        EntityKind::Ray { base, .. } | EntityKind::XLine { base, .. } => Bbox2::from_points([base.xy()]),
        EntityKind::Viewport(v) => Bbox2::new(v.center - v2(v.width, v.height) * 0.5, v.center + v2(v.width, v.height) * 0.5),
        k => k.curve().map(|c| c.bbox()).unwrap_or(Bbox2::EMPTY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_blocks_inherit() {
        let mut d = Drawing::new();
        let mut inner = Entity::circle(v2(0.0, 0.0), 1.0);
        inner.props.color = Color::ByBlock;
        d.define_block("IN", v2(0.0, 0.0), vec![inner]);
        let mut ins = Insert::new("IN", v2(5.0, 0.0));
        ins.rotation = std::f64::consts::FRAC_PI_2;
        // ByBlock passes through only when the intermediate reference is ByBlock as well.
        let mut mid = Entity::new(EntityKind::Insert(Box::new(ins)));
        mid.props.color = Color::ByBlock;
        d.define_block("OUT", v2(0.0, 0.0), vec![mid]);
        let mut top = Entity::new(EntityKind::Insert(Box::new(Insert::new("OUT", v2(100.0, 0.0)))));
        top.props.layer = "L1".into();
        top.props.color = Color::RED;
        let ents = expand(&d, &top, &Xform2::IDENTITY, 0);
        assert_eq!(ents.len(), 1);
        let EntityKind::Circle { c, .. } = ents[0].kind else { panic!() };
        assert!(c.xy().approx_eq(v2(105.0, 0.0), 1e-12));
        assert_eq!(ents[0].props.layer, "L1");
        assert_eq!(ents[0].props.color, Color::RED);
        // With a ByLayer intermediate reference the circle shows ByLayer.
        if let EntityKind::Insert(_) = &d.blocks[1].entities[0].kind {
            d.blocks[1].entities[0].props.color = Color::ByLayer;
        }
        let ents = expand(&d, &top, &Xform2::IDENTITY, 0);
        assert_eq!(ents[0].props.color, Color::ByLayer);
    }

    #[test]
    fn minsert_array() {
        let mut d = Drawing::new();
        d.define_block("P", v2(0.0, 0.0), vec![Entity::new(EntityKind::Point { p: Vec3::ZERO, angle: 0.0 })]);
        let mut ins = Insert::new("P", v2(0.0, 0.0));
        ins.cols = 3;
        ins.rows = 2;
        ins.col_spacing = 10.0;
        ins.row_spacing = 5.0;
        let ents = expand(&d, &Entity::new(EntityKind::Insert(Box::new(ins))), &Xform2::IDENTITY, 0);
        assert_eq!(ents.len(), 6);
        let b = ents.iter().fold(Bbox2::EMPTY, |b, e| b.union(&simple_bbox(e)));
        assert!(b.max.approx_eq(v2(20.0, 5.0), 1e-12));
    }

    #[test]
    fn mtext_wrap_and_codes() {
        assert_eq!(mtext_plain("A\\PB{\\H2.5;C}\\~D"), vec!["A".to_string(), "BC D".to_string()]);
        let m = MText { at: v2(0.0, 0.0), height: 9.0, width: 30.0, attach: 1, rotation: 0.0, value: "HH HH HH".into(), style: "Standard".into(), line_spacing: 1.0 };
        let lines = mtext_lines(&m);
        // "HH" is 13.5 wide; "HH HH" = 13.5+1.5+3+1.5+13.5 = 33 > 30 → one word per line.
        assert_eq!(lines.len(), 3);
        assert!((lines[0].at.y + 9.0).abs() < 1e-12);
        assert!((lines[1].at.y + 9.0 + 15.0).abs() < 1e-12);
    }

    #[test]
    fn text_justification() {
        let t = Text::justified(v2(10.0, 10.0), 9.0, "H", HAlign::Center, VAlign::Top);
        let (o, _, _, _) = text_placement(&t);
        assert!(o.approx_eq(v2(7.0, 1.0), 1e-12));
        let m = Text::justified(v2(0.0, 0.0), 9.0, "HH", HAlign::Middle, VAlign::Baseline);
        let b = simple_bbox(&Entity::text(m));
        assert!(b.center().approx_eq(v2(0.0, 0.0), 1e-12));
        let mut a = Text::new(v2(0.0, 0.0), 9.0, "H");
        a.halign = HAlign::Fit;
        a.align_pt = v2(12.0, 0.0);
        let (_, _, h, wf) = text_placement(&a);
        assert!((h - 9.0).abs() < 1e-12 && (wf - 2.0).abs() < 1e-12);
    }
}
