//! Drawing entities and their geometric operations.

use super::color::Color;
use crate::geom::*;
use crate::math::*;

pub type Handle = u64;

/// Properties every entity carries.
#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub layer: String,
    pub color: Color,
    /// "ByLayer", "ByBlock" or a linetype name.
    pub linetype: String,
    /// Hundredths of a millimetre; -1 ByLayer, -2 ByBlock, -3 default.
    pub lineweight: i16,
    pub ltscale: f64,
    pub invisible: bool,
}

impl Default for Props {
    fn default() -> Self {
        Props { layer: "0".into(), color: Color::ByLayer, linetype: "ByLayer".into(), lineweight: -1, ltscale: 1.0, invisible: false }
    }
}

impl Props {
    pub fn on_layer(layer: &str) -> Props {
        Props { layer: layer.into(), ..Props::default() }
    }
}

/// Horizontal text justification (DXF group 72).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HAlign {
    #[default]
    Left = 0,
    Center = 1,
    Right = 2,
    Aligned = 3,
    Middle = 4,
    Fit = 5,
}

/// Vertical text justification (DXF group 73).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VAlign {
    #[default]
    Baseline = 0,
    Bottom = 1,
    Middle = 2,
    Top = 3,
}

impl HAlign {
    pub fn from_code(c: i32) -> HAlign {
        match c {
            1 => HAlign::Center,
            2 => HAlign::Right,
            3 => HAlign::Aligned,
            4 => HAlign::Middle,
            5 => HAlign::Fit,
            _ => HAlign::Left,
        }
    }
}

impl VAlign {
    pub fn from_code(c: i32) -> VAlign {
        match c {
            1 => VAlign::Bottom,
            2 => VAlign::Middle,
            3 => VAlign::Top,
            _ => VAlign::Baseline,
        }
    }
}

/// Single-line text (TEXT).
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// First alignment point (the insertion point for left/baseline text).
    pub at: Vec2,
    /// Second alignment point, used by every justification except left/baseline.
    pub align_pt: Vec2,
    pub height: f64,
    pub rotation: f64,
    pub value: String,
    pub style: String,
    pub width_factor: f64,
    pub oblique: f64,
    pub halign: HAlign,
    pub valign: VAlign,
    /// Mirrored in X (DXF generation flag 2).
    pub backward: bool,
    pub upside_down: bool,
}

impl Text {
    pub fn new(at: Vec2, height: f64, value: &str) -> Text {
        Text {
            at,
            align_pt: at,
            height,
            rotation: 0.0,
            value: value.into(),
            style: "Standard".into(),
            width_factor: 1.0,
            oblique: 0.0,
            halign: HAlign::Left,
            valign: VAlign::Baseline,
            backward: false,
            upside_down: false,
        }
    }
    pub fn is_left_baseline(&self) -> bool {
        self.halign == HAlign::Left && self.valign == VAlign::Baseline
    }
    /// Text justified at `p` (centre, middle, right ...), like the TEXT command's Justify option.
    pub fn justified(p: Vec2, height: f64, value: &str, h: HAlign, v: VAlign) -> Text {
        let mut t = Text::new(p, height, value);
        t.halign = h;
        t.valign = v;
        t.align_pt = p;
        t
    }
}

/// Multi-line text (MTEXT). `value` may hold MTEXT format codes (`\P` paragraph breaks etc.).
#[derive(Clone, Debug, PartialEq)]
pub struct MText {
    pub at: Vec2,
    pub height: f64,
    /// Reference rectangle width; 0 means no wrapping.
    pub width: f64,
    /// Attachment point 1–9: top/middle/bottom × left/centre/right.
    pub attach: u8,
    pub rotation: f64,
    pub value: String,
    pub style: String,
    pub line_spacing: f64,
}

/// Dimension types (DXF group 70, low bits).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DimKind {
    /// Rotated linear dimension; rotation 0 is horizontal, π/2 vertical.
    Linear {
        rotation: f64,
    },
    Aligned,
    /// Angle between two lines: (p13, p14) first line, (p15, def) second; p16 locates the arc.
    Angular,
    /// Angle at vertex p15 from p13 to p14; def locates the arc.
    Angular3p,
    /// p15 a point on the circle, def the opposite point.
    Diameter,
    /// def the centre, p15 the point on the circle.
    Radius,
    /// def the datum origin, p13 the feature, p14 the leader end; `x` measures along x.
    Ordinate {
        x: bool,
    },
}

/// A dimension, stored with the DXF definition points.
#[derive(Clone, Debug, PartialEq)]
pub struct Dimension {
    pub kind: DimKind,
    pub style: String,
    /// DXF 10: the definition point (on the dimension line for linear types).
    pub def: Vec2,
    /// DXF 11: the middle of the text.
    pub text_mid: Vec2,
    /// True when `text_mid` was placed by the user rather than computed.
    pub text_user: bool,
    pub p13: Vec2,
    pub p14: Vec2,
    pub p15: Vec2,
    pub p16: Vec2,
    /// "" for the measurement, otherwise the text with "<>" standing for the measurement.
    pub text: String,
    pub text_rotation: f64,
    /// Name of the block holding the dimension's graphics (assigned when saving).
    pub block: String,
}

impl Dimension {
    pub fn new(kind: DimKind) -> Dimension {
        Dimension {
            kind,
            style: "Standard".into(),
            def: Vec2::ZERO,
            text_mid: Vec2::ZERO,
            text_user: false,
            p13: Vec2::ZERO,
            p14: Vec2::ZERO,
            p15: Vec2::ZERO,
            p16: Vec2::ZERO,
            text: String::new(),
            text_rotation: 0.0,
            block: String::new(),
        }
    }
    /// A linear dimension between `p1` and `p2` with the dimension line through `at`.
    pub fn linear(p1: Vec2, p2: Vec2, at: Vec2, rotation: f64) -> Dimension {
        let mut d = Dimension::new(DimKind::Linear { rotation });
        d.p13 = p1;
        d.p14 = p2;
        // The definition point is where the dimension line meets the second extension line.
        let u = Vec2::from_angle(rotation);
        let n = u.perp();
        d.def = p2 + n * (at - p2).dot(n);
        d
    }
    pub fn aligned(p1: Vec2, p2: Vec2, at: Vec2) -> Dimension {
        let mut d = Dimension::new(DimKind::Aligned);
        d.p13 = p1;
        d.p14 = p2;
        let u = (p2 - p1).norm();
        let n = u.perp();
        d.def = p2 + n * (at - p2).dot(n);
        d
    }
    pub fn radius(c: Vec2, on_circle: Vec2) -> Dimension {
        let mut d = Dimension::new(DimKind::Radius);
        d.def = c;
        d.p15 = on_circle;
        d
    }
    pub fn diameter(c: Vec2, r: f64, angle: f64) -> Dimension {
        let mut d = Dimension::new(DimKind::Diameter);
        d.p15 = Vec2::polar(c, r, angle);
        d.def = Vec2::polar(c, r, angle + std::f64::consts::PI);
        d
    }
    /// Angle at `vertex` from `p1` to `p2`, arc through `at`.
    pub fn angular3p(vertex: Vec2, p1: Vec2, p2: Vec2, at: Vec2) -> Dimension {
        let mut d = Dimension::new(DimKind::Angular3p);
        d.p15 = vertex;
        d.p13 = p1;
        d.p14 = p2;
        d.def = at;
        d
    }
    pub fn ordinate(origin: Vec2, feature: Vec2, leader_end: Vec2, x: bool) -> Dimension {
        let mut d = Dimension::new(DimKind::Ordinate { x });
        d.def = origin;
        d.p13 = feature;
        d.p14 = leader_end;
        d
    }
}

/// A hatch: boundary loops filled with a pattern or solid.
#[derive(Clone, Debug, PartialEq)]
pub struct Hatch {
    pub loops: Vec<Polyline2>,
    pub pattern: String,
    pub solid: bool,
    pub scale: f64,
    pub angle: f64,
    pub origin: Vec2,
    /// The pattern definition (resolved from the name, written to DXF).
    pub lines: Vec<PatternLine>,
    pub elevation: f64,
}

impl Hatch {
    pub fn new(loops: Vec<Polyline2>, pattern: &str, scale: f64, angle: f64) -> Hatch {
        let pat = Pattern::builtin(pattern);
        let solid = pattern.eq_ignore_ascii_case("SOLID");
        Hatch { loops, pattern: pattern.to_uppercase(), solid, scale, angle, origin: Vec2::ZERO, lines: pat.map(|p| p.lines).unwrap_or_default(), elevation: 0.0 }
    }
    pub fn region(&self) -> Region {
        Region::from_loops(self.loops.clone())
    }
    pub fn strokes(&self) -> Vec<Stroke> {
        if self.solid {
            return vec![];
        }
        let pat = Pattern { name: self.pattern.clone(), description: String::new(), lines: self.lines.clone() };
        hatch_strokes(&self.region(), &pat, self.scale, self.angle, self.origin)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attrib {
    pub tag: String,
    pub text: Text,
    pub invisible: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttDef {
    pub tag: String,
    pub prompt: String,
    pub text: Text,
    pub invisible: bool,
    pub constant: bool,
}

/// A block reference (INSERT), optionally a rectangular array of references (MINSERT).
#[derive(Clone, Debug, PartialEq)]
pub struct Insert {
    pub block: String,
    pub at: Vec3,
    pub scale: Vec3,
    pub rotation: f64,
    pub cols: u16,
    pub rows: u16,
    pub col_spacing: f64,
    pub row_spacing: f64,
    pub attribs: Vec<Attrib>,
}

impl Insert {
    pub fn new(block: &str, at: Vec2) -> Insert {
        Insert { block: block.into(), at: at.to3(0.0), scale: v3(1.0, 1.0, 1.0), rotation: 0.0, cols: 1, rows: 1, col_spacing: 0.0, row_spacing: 0.0, attribs: Vec::new() }
    }
    /// Transform from block coordinates (relative to the block base) to the parent space, for array cell (col, row).
    pub fn xform(&self, base: Vec2, col: u16, row: u16) -> Xform2 {
        let off = v2(col as f64 * self.col_spacing, row as f64 * self.row_spacing);
        Xform2::translate(self.at.xy()) * Xform2::rotate(self.rotation) * Xform2::translate(off) * Xform2::scale(self.scale.x, self.scale.y) * Xform2::translate(-base)
    }
}

/// A leader: a polyline with an arrowhead at its first point.
#[derive(Clone, Debug, PartialEq)]
pub struct Leader {
    pub pts: Vec<Vec2>,
    pub arrow: bool,
    pub style: String,
}

/// A paper-space viewport entity.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewportEnt {
    pub center: Vec2,
    pub width: f64,
    pub height: f64,
    pub view_center: Vec2,
    pub view_height: f64,
    pub id: i32,
}

/// A polyhedral 3D solid or mesh, stored as vertices and faces.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mesh3 {
    pub verts: Vec<Vec3>,
    pub faces: Vec<Vec<u32>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EntityKind {
    Point {
        p: Vec3,
        angle: f64,
    },
    Line {
        a: Vec3,
        b: Vec3,
    },
    Ray {
        base: Vec3,
        dir: Vec3,
    },
    XLine {
        base: Vec3,
        dir: Vec3,
    },
    Circle {
        c: Vec3,
        r: f64,
    },
    /// Counter-clockwise from `start` to `end` (radians).
    Arc {
        c: Vec3,
        r: f64,
        start: f64,
        end: f64,
    },
    Ellipse(Ellipse2),
    /// Lightweight polyline with optional constant width and elevation.
    Polyline {
        pl: Polyline2,
        width: f64,
        elevation: f64,
    },
    Polyline3d {
        pts: Vec<Vec3>,
        closed: bool,
    },
    Spline(Nurbs2),
    Text(Text),
    MText(MText),
    Dimension(Box<Dimension>),
    Leader(Leader),
    Hatch(Box<Hatch>),
    Insert(Box<Insert>),
    AttDef(Box<AttDef>),
    /// 2D filled triangle or quadrilateral (DXF SOLID), corners in drawing order.
    Solid2d {
        pts: [Vec2; 4],
    },
    Face3d {
        pts: [Vec3; 4],
    },
    /// Polyface mesh (DXF POLYLINE with flag 64) or MESH.
    Mesh(Box<Mesh3>),
    /// A closed polyhedral 3D solid (DXF 3DSOLID, stored as ACIS SAT).
    Solid3d(Box<crate::solid::Solid>),
    Region(Box<Region>),
    Viewport(Box<ViewportEnt>),
}

/// An entity: properties, geometry, and a handle unique within the drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub handle: Handle,
    pub props: Props,
    pub kind: EntityKind,
}

impl Entity {
    pub fn new(kind: EntityKind) -> Entity {
        Entity { handle: 0, props: Props::default(), kind }
    }
    pub fn with_props(kind: EntityKind, props: Props) -> Entity {
        Entity { handle: 0, props, kind }
    }
    pub fn line(a: Vec2, b: Vec2) -> Entity {
        Entity::new(EntityKind::Line { a: a.to3(0.0), b: b.to3(0.0) })
    }
    pub fn circle(c: Vec2, r: f64) -> Entity {
        Entity::new(EntityKind::Circle { c: c.to3(0.0), r })
    }
    pub fn arc(c: Vec2, r: f64, start: f64, end: f64) -> Entity {
        Entity::new(EntityKind::Arc { c: c.to3(0.0), r, start: norm_angle(start), end: norm_angle(end) })
    }
    pub fn polyline(pl: Polyline2) -> Entity {
        Entity::new(EntityKind::Polyline { pl, width: 0.0, elevation: 0.0 })
    }
    pub fn text(t: Text) -> Entity {
        Entity::new(EntityKind::Text(t))
    }
    pub fn from_curve(c: &Curve2) -> Entity {
        Entity::new(EntityKind::from_curve(c, 0.0))
    }
    pub fn type_name(&self) -> &'static str {
        self.kind.type_name()
    }
    pub fn curve(&self) -> Option<Curve2> {
        self.kind.curve()
    }
}

impl EntityKind {
    /// The DXF entity type name.
    pub fn type_name(&self) -> &'static str {
        match self {
            EntityKind::Point { .. } => "POINT",
            EntityKind::Line { .. } => "LINE",
            EntityKind::Ray { .. } => "RAY",
            EntityKind::XLine { .. } => "XLINE",
            EntityKind::Circle { .. } => "CIRCLE",
            EntityKind::Arc { .. } => "ARC",
            EntityKind::Ellipse(_) => "ELLIPSE",
            EntityKind::Polyline { .. } => "LWPOLYLINE",
            EntityKind::Polyline3d { .. } => "POLYLINE",
            EntityKind::Spline(_) => "SPLINE",
            EntityKind::Text(_) => "TEXT",
            EntityKind::MText(_) => "MTEXT",
            EntityKind::Dimension(_) => "DIMENSION",
            EntityKind::Leader(_) => "LEADER",
            EntityKind::Hatch(_) => "HATCH",
            EntityKind::Insert(_) => "INSERT",
            EntityKind::AttDef(_) => "ATTDEF",
            EntityKind::Solid2d { .. } => "SOLID",
            EntityKind::Face3d { .. } => "3DFACE",
            EntityKind::Mesh(_) => "MESH",
            EntityKind::Solid3d(_) => "3DSOLID",
            EntityKind::Region(_) => "REGION",
            EntityKind::Viewport(_) => "VIEWPORT",
        }
    }

    /// The curve this entity traces in the XY plane, if it is a curve.
    pub fn curve(&self) -> Option<Curve2> {
        Some(match self {
            EntityKind::Line { a, b } => Curve2::Line(Line2::new(a.xy(), b.xy())),
            EntityKind::Circle { c, r } => Curve2::Arc(Arc2::circle(c.xy(), *r)),
            EntityKind::Arc { c, r, start, end } => Curve2::Arc(Arc2::ccw(c.xy(), *r, *start, *end)),
            EntityKind::Ellipse(e) => Curve2::Ellipse(*e),
            EntityKind::Polyline { pl, .. } => Curve2::Poly(pl.clone()),
            EntityKind::Polyline3d { pts, closed } => Curve2::Poly(Polyline2::from_points(&pts.iter().map(|p| p.xy()).collect::<Vec<_>>(), *closed)),
            EntityKind::Spline(s) => Curve2::Spline(s.clone()),
            _ => return None,
        })
    }

    /// The entity for a kernel curve (full arcs become circles, arcs are normalized counter-clockwise).
    pub fn from_curve(c: &Curve2, z: f64) -> EntityKind {
        match c {
            Curve2::Line(l) => EntityKind::Line { a: l.a.to3(z), b: l.b.to3(z) },
            Curve2::Arc(a) => {
                if a.is_full() {
                    EntityKind::Circle { c: a.c.to3(z), r: a.r }
                } else {
                    let (s, e) = a.ccw_angles();
                    EntityKind::Arc { c: a.c.to3(z), r: a.r, start: s, end: e }
                }
            }
            Curve2::Ellipse(e) => {
                let mut e = *e;
                if e.sweep < 0.0 {
                    e = e.reversed();
                }
                e.e0 = norm_angle(e.e0);
                EntityKind::Ellipse(e)
            }
            Curve2::Poly(p) => EntityKind::Polyline { pl: p.clone(), width: 0.0, elevation: z },
            Curve2::Spline(s) => EntityKind::Spline(s.clone()),
        }
    }

    /// Apply a plane affine map. Some kinds change: circles become ellipses under non-uniform
    /// scale, and polylines with arcs become exact rational splines.
    pub fn transform(&self, x: &Xform2) -> EntityKind {
        let s = x.scale_factor();
        let rot = x.rotation();
        let mirror = x.is_mirroring();
        let p3 = |p: &Vec3| x.apply(p.xy()).to3(p.z);
        match self {
            EntityKind::Point { p, angle } => EntityKind::Point { p: p3(p), angle: angle + rot },
            EntityKind::Line { a, b } => EntityKind::Line { a: p3(a), b: p3(b) },
            EntityKind::Ray { base, dir } => EntityKind::Ray { base: p3(base), dir: x.apply_vec(dir.xy()).norm().to3(0.0) },
            EntityKind::XLine { base, dir } => EntityKind::XLine { base: p3(base), dir: x.apply_vec(dir.xy()).norm().to3(0.0) },
            EntityKind::Circle { .. } | EntityKind::Arc { .. } | EntityKind::Ellipse(..) | EntityKind::Spline(..) => {
                let z = if let EntityKind::Circle { c, .. } | EntityKind::Arc { c, .. } = self { c.z } else { 0.0 };
                let cv = self.curve().unwrap().transform(x);
                EntityKind::from_curve(&cv, z)
            }
            EntityKind::Polyline { pl, width, elevation } => match pl.transform(x) {
                Some(q) => EntityKind::Polyline { pl: q, width: width * s, elevation: *elevation },
                None => EntityKind::from_curve(&Curve2::Poly(pl.clone()).transform(x), *elevation),
            },
            EntityKind::Polyline3d { pts, closed } => EntityKind::Polyline3d { pts: pts.iter().map(p3).collect(), closed: *closed },
            EntityKind::Text(t) => EntityKind::Text(transform_text(t, x)),
            EntityKind::MText(m) => EntityKind::MText(MText { at: x.apply(m.at), height: m.height * s, width: m.width * s, rotation: x.apply_vec(Vec2::from_angle(m.rotation)).angle(), ..m.clone() }),
            EntityKind::Dimension(d) => {
                let mut n = (**d).clone();
                for p in [&mut n.def, &mut n.text_mid, &mut n.p13, &mut n.p14, &mut n.p15, &mut n.p16] {
                    *p = x.apply(*p);
                }
                if let DimKind::Linear { rotation } = n.kind {
                    n.kind = DimKind::Linear { rotation: x.apply_vec(Vec2::from_angle(rotation)).angle() };
                }
                if mirror {
                    // Keep the angular dimension's sense by swapping its rays.
                    if matches!(n.kind, DimKind::Angular3p) {
                        std::mem::swap(&mut n.p13, &mut n.p14);
                    }
                }
                n.block.clear();
                EntityKind::Dimension(Box::new(n))
            }
            EntityKind::Leader(l) => EntityKind::Leader(Leader { pts: l.pts.iter().map(|p| x.apply(*p)).collect(), ..l.clone() }),
            EntityKind::Hatch(h) => {
                let loops: Vec<Polyline2> =
                    h.loops.iter().map(|l| l.transform(x).unwrap_or_else(|| Polyline2::from_points(&l.flatten(1e-3).iter().map(|p| x.apply(*p)).collect::<Vec<_>>(), true))).collect();
                EntityKind::Hatch(Box::new(Hatch { loops, scale: h.scale * s, angle: h.angle + rot, origin: x.apply(h.origin), ..(**h).clone() }))
            }
            EntityKind::Insert(ins) => EntityKind::Insert(Box::new(transform_insert(ins, x))),
            EntityKind::AttDef(a) => EntityKind::AttDef(Box::new(AttDef { text: transform_text(&a.text, x), ..(**a).clone() })),
            EntityKind::Solid2d { pts } => EntityKind::Solid2d { pts: pts.map(|p| x.apply(p)) },
            EntityKind::Face3d { pts } => EntityKind::Face3d { pts: pts.map(|p| x.apply(p.xy()).to3(p.z)) },
            EntityKind::Mesh(m) => {
                let mut faces = m.faces.clone();
                if mirror {
                    faces.iter_mut().for_each(|f| f.reverse());
                }
                EntityKind::Mesh(Box::new(Mesh3 { verts: m.verts.iter().map(|p| x.apply(p.xy()).to3(p.z * s)).collect(), faces }))
            }
            EntityKind::Solid3d(b) => EntityKind::Solid3d(Box::new(b.transform(&lift_xform(x)))),
            EntityKind::Region(r) => EntityKind::Region(Box::new(r.transform(x))),
            EntityKind::Viewport(v) => EntityKind::Viewport(v.clone()),
        }
    }

    /// Apply a space affine map (3D move/rotate/scale of 3D entities; plane entities use its xy part).
    pub fn transform3(&self, x: &Xform3) -> EntityKind {
        match self {
            EntityKind::Line { a, b } => EntityKind::Line { a: x.apply(*a), b: x.apply(*b) },
            EntityKind::Point { p, angle } => EntityKind::Point { p: x.apply(*p), angle: *angle },
            EntityKind::Polyline3d { pts, closed } => EntityKind::Polyline3d { pts: pts.iter().map(|p| x.apply(*p)).collect(), closed: *closed },
            EntityKind::Face3d { pts } => EntityKind::Face3d { pts: pts.map(|p| x.apply(p)) },
            EntityKind::Mesh(m) => {
                let mut faces = m.faces.clone();
                if x.det() < 0.0 {
                    faces.iter_mut().for_each(|f| f.reverse());
                }
                EntityKind::Mesh(Box::new(Mesh3 { verts: m.verts.iter().map(|p| x.apply(*p)).collect(), faces }))
            }
            EntityKind::Solid3d(b) => EntityKind::Solid3d(Box::new(b.transform(x))),
            other => other.transform(&x.to_2d()),
        }
    }
}

/// A plane transform acting on space: x and y as given, z scaled by the plane scale factor.
pub fn lift_xform(x: &Xform2) -> Xform3 {
    let o = x.apply(Vec2::ZERO);
    Xform3::from_frame(o.to3(0.0), x.apply_vec(Vec2::X).to3(0.0), x.apply_vec(v2(0.0, 1.0)).to3(0.0), v3(0.0, 0.0, x.scale_factor()))
}

fn transform_text(t: &Text, x: &Xform2) -> Text {
    let s = x.scale_factor();
    let dir = x.apply_vec(Vec2::from_angle(t.rotation));
    let mut n = t.clone();
    n.at = x.apply(t.at);
    n.align_pt = x.apply(t.align_pt);
    n.height = t.height * s;
    n.rotation = norm_angle(dir.angle());
    if x.is_mirroring() {
        n.backward = !n.backward;
    }
    n
}

fn transform_insert(ins: &Insert, x: &Xform2) -> Insert {
    let s = x.scale_factor();
    let mut n = ins.clone();
    n.at = x.apply(ins.at.xy()).to3(ins.at.z);
    if x.is_mirroring() {
        // x = s·R(α)·F with F = diag(1, −1): F·R(θ) = R(−θ)·F, so the new rotation is α − θ
        // and the y scale flips.
        n.rotation = norm_angle(x.rotation() - ins.rotation);
        n.scale = v3(ins.scale.x * s, -ins.scale.y * s, ins.scale.z * s);
    } else {
        n.rotation = norm_angle(ins.rotation + x.rotation());
        n.scale = ins.scale * s;
    }
    n.col_spacing *= s;
    n.row_spacing *= s;
    n.attribs = ins.attribs.iter().map(|a| Attrib { text: transform_text(&a.text, x), ..a.clone() }).collect();
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn circle_scales_to_ellipse() {
        let c = EntityKind::Circle { c: v3(1.0, 1.0, 0.0), r: 2.0 };
        assert!(matches!(c.transform(&Xform2::scale_about(v2(0.0, 0.0), 3.0)), EntityKind::Circle { r, .. } if (r - 6.0).abs() < 1e-12));
        assert!(matches!(c.transform(&Xform2::scale(2.0, 1.0)), EntityKind::Ellipse(_)));
    }

    #[test]
    fn mirrored_arc_stays_ccw() {
        let a = EntityKind::Arc { c: v3(0.0, 0.0, 0.0), r: 1.0, start: 0.0, end: PI / 2.0 };
        let m = a.transform(&Xform2::mirror(v2(0.0, 0.0), v2(0.0, 1.0)));
        let EntityKind::Arc { start, end, .. } = m else { panic!() };
        // Quarter in the first quadrant mirrors to the second: 90°→180°.
        assert!((start - PI / 2.0).abs() < 1e-12 && (end - PI).abs() < 1e-12);
    }

    #[test]
    fn mirrored_insert_matches_pointwise() {
        let mut rng = Rng::new(31);
        for _ in 0..200 {
            let mut ins = Insert::new("B", rng.point2(-5.0, 5.0));
            ins.rotation = rng.range(0.0, 6.0);
            ins.scale = v3(rng.range(0.5, 2.0), rng.range(0.5, 2.0), 1.0);
            let base = rng.point2(-1.0, 1.0);
            let x = Xform2::mirror(rng.point2(-3.0, 3.0), rng.point2(-3.0, 3.0)) * Xform2::rotate(rng.range(0.0, 6.0)) * Xform2::scale(1.7, 1.7);
            let t = transform_insert(&ins, &x);
            for _ in 0..5 {
                let p = rng.point2(-2.0, 2.0);
                let want = x.apply(ins.xform(base, 0, 0).apply(p));
                let got = t.xform(base, 0, 0).apply(p);
                assert!(want.approx_eq(got, 1e-9), "{want:?} {got:?}");
            }
        }
    }
}
