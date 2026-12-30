//! The drawing as a stream of canvas path operations: 32-bit numbers, measured from a nearby
//! origin so that a part drawn far from zero keeps its shape.

use gnomon::check::Check;
use gnomon::geom::*;
use gnomon::math::*;
use gnomon::model::explode::text_world_strokes;
use gnomon::model::*;

/// What a run of path operations is for. The page has the same list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Material = 0,
    Outline = 1,
    Hole = 2,
    Open = 3,
    Mark = 4,
    Note = 5,
    Doubled = 6,
    Speck = 7,
    Words = 8,
    Fill = 9,
}

pub struct Stream {
    o: Vec2,
    tol: f64,
    f: Vec<f32>,
    /// Where the running group's length is written.
    head: usize,
    pen: Option<Vec2>,
}

impl Stream {
    pub fn new(o: Vec2, tol: f64) -> Stream {
        Stream { o, tol, f: Vec::new(), head: usize::MAX, pen: None }
    }
    pub fn group(&mut self, g: Group) {
        self.close_group();
        self.f.push(g as u32 as f32);
        self.head = self.f.len();
        self.f.push(0.0);
        self.pen = None;
    }
    fn close_group(&mut self) {
        if self.head != usize::MAX {
            // A length in 32-bit float is exact to 16 million; it travels as bits instead.
            self.f[self.head] = f32::from_bits((self.f.len() - self.head - 1) as u32);
        }
    }
    fn xy(&mut self, p: Vec2) {
        let q = p - self.o;
        self.f.extend([q.x as f32, q.y as f32]);
    }
    fn go(&mut self, p: Vec2) {
        if self.pen != Some(p) {
            self.f.push(0.0);
            self.xy(p);
        }
        self.pen = Some(p);
    }
    fn to(&mut self, p: Vec2) {
        self.f.push(1.0);
        self.xy(p);
        self.pen = Some(p);
    }
    pub fn end(&mut self) {
        self.f.push(3.0);
        self.pen = None;
    }
    pub fn seg(&mut self, s: &Seg) {
        self.go(s.start());
        match s {
            Seg::Line(l) => self.to(l.b),
            Seg::Arc(a) => {
                self.f.push(2.0);
                self.xy(a.c);
                self.f.extend([a.r as f32, a.a0 as f32, a.a1() as f32, if a.sweep > 0.0 { 0.0 } else { 1.0 }]);
                self.pen = Some(a.end());
            }
        }
    }
    pub fn pts(&mut self, p: &[Vec2]) {
        if let Some(a) = p.first() {
            self.go(*a);
            p[1..].iter().for_each(|q| self.to(*q));
        }
    }
    pub fn curve(&mut self, c: &Curve2) {
        match c {
            Curve2::Line(l) => self.seg(&Seg::Line(*l)),
            Curve2::Arc(a) => self.seg(&Seg::Arc(*a)),
            Curve2::Poly(p) => {
                p.segs().for_each(|s| self.seg(&s));
            }
            c => self.pts(&c.flatten(self.tol)),
        }
    }
    pub fn poly(&mut self, p: &Polyline2) {
        for (i, s) in p.segs().enumerate() {
            if i > 0 {
                // One outline, whatever the last digits of its joints say.
                self.pen = Some(s.start());
            }
            self.seg(&s);
        }
        self.end();
    }
    /// The origin as two 64-bit numbers, then the operations.
    pub fn bytes(mut self) -> Vec<u8> {
        self.close_group();
        let mut out = Vec::with_capacity(16 + 4 * self.f.len());
        out.extend(self.o.x.to_le_bytes());
        out.extend(self.o.y.to_le_bytes());
        self.f.iter().for_each(|v| out.extend(v.to_le_bytes()));
        out
    }
}

/// The whole drawing: the part's area, then its cuts by kind, then everything else.
pub fn drawing(c: &Check, others: &[(Entity, gnomon::check::Role)], extent: Bbox2) -> Vec<u8> {
    let size = extent.diag().max(1e-9);
    let mut s = Stream::new(if extent.is_empty() { Vec2::ZERO } else { extent.center() }, size * 1e-5);
    s.group(Group::Material);
    for l in c.loops.iter().filter(|l| !(l.depth == 0 && c.frame == Some(l.bbox))) {
        s.poly(&l.poly);
    }
    let mut kind = vec![Group::Open; c.pieces.len()];
    for l in &c.loops {
        for r in &l.run {
            if let Some(k) = kind.get_mut(r.0) {
                *k = if l.depth % 2 == 0 { Group::Outline } else { Group::Hole };
            }
        }
    }
    // Loops may have been told apart with their gaps closed; the paths that hold a gap are still open.
    for g in &c.gaps {
        for p in c.paths.iter().filter(|p| p.run.iter().any(|r| r.0 == g.a.0 || r.0 == g.b.0)) {
            p.run.iter().for_each(|r| kind[r.0] = Group::Open);
        }
    }
    for g in [Group::Outline, Group::Hole, Group::Open] {
        s.group(g);
        for (i, p) in c.pieces.iter().enumerate() {
            if kind[i] == g && !c.specks().contains(&i) {
                s.curve(&p.curve);
            }
        }
    }
    s.group(Group::Doubled);
    c.extras.iter().for_each(|e| s.curve(&e.curve));
    s.group(Group::Speck);
    for &i in c.specks() {
        s.curve(&c.pieces[i].curve);
    }
    for (g, role) in [(Group::Mark, gnomon::check::Role::Mark), (Group::Note, gnomon::check::Role::Note), (Group::Words, gnomon::check::Role::Cut)] {
        s.group(g);
        for (e, r) in others {
            if *r == role || g == Group::Words && *r == gnomon::check::Role::Mark && matches!(e.kind, EntityKind::Text(_)) {
                match &e.kind {
                    EntityKind::Text(_) if g == Group::Mark => {}
                    EntityKind::Text(t) => text_world_strokes(t).iter().for_each(|p| s.pts(p)),
                    k => {
                        if let Some(c) = k.curve() {
                            s.curve(&c);
                        }
                    }
                }
            }
        }
    }
    s.group(Group::Fill);
    for (e, _) in others {
        match &e.kind {
            EntityKind::Solid2d { pts } => {
                s.pts(&[pts[0], pts[1], pts[3], pts[2]]);
                s.end();
            }
            EntityKind::Hatch(h) => h.loops.iter().for_each(|l| s.poly(l)),
            _ => {}
        }
    }
    s.bytes()
}
