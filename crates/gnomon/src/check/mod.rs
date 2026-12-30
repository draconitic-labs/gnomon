//! Checking and repairing drawings that are to be cut: laser, plasma, waterjet, router or knife.
//!
//! A cutting machine follows paths. [`Check::new`] turns a drawing into the paths a machine
//! would see (blocks expanded, arcs kept exact, annotation left out), joins them end to end,
//! nests them into outlines and holes, and lists what would go wrong. [`repair`] writes the
//! drawing back with chosen faults put right.

mod graph;
mod overlap;
mod repair;

pub use graph::{Loop, Path};
pub(crate) use repair::scale_drawing;
pub use repair::{Repair, arcs_through, repair};

use crate::geom::*;
use crate::math::*;
use crate::model::explode::expand_noting;
use crate::model::units::decimal;
use crate::model::*;

/// What a layer is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Cut through.
    Cut,
    /// Engraved, etched or scored: measured apart, never part of an outline.
    Mark,
    /// Dimensions, borders, centre lines, bend lines: not for the machine.
    Note,
}

#[derive(Clone, Debug)]
pub struct Options {
    /// Millimetres per drawing unit; `None` uses the units the file states, or a guess when it states none.
    pub unit: Option<f64>,
    /// Ends closer than this (mm) count as touching.
    pub join: f64,
    /// The widest gap (mm) worth pointing at as a gap rather than an open end.
    pub gap: f64,
    /// Loose pieces shorter than this (mm) are specks.
    pub tiny: f64,
    /// Layers whose role the user has set.
    pub roles: Vec<(String, Role)>,
}

impl Default for Options {
    fn default() -> Self {
        Options { unit: None, join: 0.01, gap: 2.0, tiny: 0.1, roles: Vec::new() }
    }
}

/// One line, arc, ellipse or spline of a cut path.
#[derive(Clone, Debug)]
pub struct Piece {
    pub curve: Curve2,
    pub len: f64,
    pub props: Props,
    pub handle: Handle,
    /// Index into [`Check::layers`].
    pub layer: usize,
    /// End nodes: indices into [`Check::nodes`].
    pub n: [usize; 2],
    /// A second copy of an edge that two shapes share: cut twice, but both shapes need it.
    pub shared: bool,
}

impl Piece {
    /// The stretch between two fractions of the piece.
    pub(crate) fn part(&self, t0: f64, t1: f64) -> Piece {
        let curve = self.curve.sub(t0 * self.curve.t_max(), t1 * self.curve.t_max());
        Piece { len: curve.len(), curve, ..self.clone() }
    }
}

/// A length of cut that lies on top of another.
#[derive(Clone, Debug)]
pub struct Extra {
    pub curve: Curve2,
    pub len: f64,
    pub layer: usize,
    /// The whole of another piece, end for end; otherwise a partial overlap.
    pub same: bool,
}

#[derive(Clone, Debug)]
pub struct LayerUse {
    pub name: String,
    pub role: Role,
    /// Length of cuttable curves on the layer, in drawing units, and how many entities.
    pub len: f64,
    pub count: usize,
    pub rgb: (u8, u8, u8),
    pub hidden: bool,
}

/// Text as the file stores it: letters a cutting machine does not see.
#[derive(Clone, Debug)]
pub struct Words {
    pub value: String,
    pub at: Vec2,
    pub height: f64,
    pub layer: usize,
    pub role: Role,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Note,
    Look,
    Problem,
}

/// A place on the drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub p: Vec2,
    pub q: Option<Vec2>,
    /// Gap width, length or count, in drawing units.
    pub v: f64,
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub kind: &'static str,
    pub level: Level,
    pub count: usize,
    pub value: f64,
    pub text: String,
    pub at: Vec<Mark>,
}

/// Two free ends that nearly meet.
#[derive(Clone, Copy, Debug)]
pub struct Gap {
    /// (piece, which end)
    pub a: (usize, usize),
    pub b: (usize, usize),
    pub width: f64,
}

/// The drawing as a cutting machine would see it.
#[derive(Clone, Debug)]
pub struct Check {
    /// Millimetres per drawing unit, and whether the file said so.
    pub unit: f64,
    pub unit_stated: bool,
    /// The geometry came from a paper-space sheet because model space holds none.
    pub from_sheet: bool,
    pub layers: Vec<LayerUse>,
    pub pieces: Vec<Piece>,
    pub extras: Vec<Extra>,
    pub nodes: Vec<Vec2>,
    pub paths: Vec<Path>,
    pub loops: Vec<Loop>,
    pub gaps: Vec<Gap>,
    pub words: Vec<Words>,
    /// Marked and annotation curves, for display.
    pub marks: Vec<(Curve2, usize)>,
    pub notes: Vec<Curve2>,
    pub bbox: Bbox2,
    /// Total length the machine travels cutting, as drawn and with doubled cuts taken once.
    pub len_drawn: f64,
    pub len: f64,
    pub pierces: usize,
    pub parts: usize,
    pub holes: usize,
    /// Area of the parts with their holes taken out.
    pub area: f64,
    pub findings: Vec<Finding>,
    /// The edge of the sheet the parts lie on, when it is drawn too. Its loop has no part in the counts.
    pub frame: Option<Bbox2>,
    pub(crate) specks: Vec<usize>,
    /// Pieces taken out by [`Check::leave_out`].
    pub(crate) dropped: Vec<usize>,
    pub(crate) tol: f64,
}

/// Millimetres in one unit of a DXF INSUNITS code.
pub fn unit_mm(code: i16) -> Option<f64> {
    Some(match code {
        1 => 25.4,
        2 => 304.8,
        3 => 1609344.0,
        4 => 1.0,
        5 => 10.0,
        6 => 1000.0,
        7 => 1e6,
        8 => 25.4e-6,
        9 => 0.0254,
        10 => 914.4,
        11 => 1e-7,
        12 => 1e-6,
        13 => 1e-3,
        14 => 100.0,
        15 => 1e4,
        16 => 1e5,
        21 => 304.800609601,
        _ => return None,
    })
}

/// What a layer is probably for, from its name and linetype.
pub fn guess_role(name: &str, linetype: &str) -> Role {
    let n = name.to_ascii_lowercase();
    let l = linetype.to_ascii_lowercase();
    // Words that end where the letters end, so "bend" matches IV_BEND and "Bend Lines" but not "bender".
    let word = |w: &str| n.split(|c: char| !c.is_alphabetic()).any(|t| t == w || t.strip_suffix('s') == Some(w));
    let has = |w: &str| n.contains(w);
    if has("engrav") || word("etch") || has("etching") || word("score") || word("scribe") || word("mark") || has("marking") {
        return Role::Mark;
    }
    if has("dimension")
        || word("dim")
        || has("defpoint")
        || has("annot")
        || word("text")
        || word("note")
        || word("title")
        || has("titleblock")
        || has("border")
        || word("center")
        || word("centre")
        || has("centerline")
        || has("centreline")
        || has("center mark")
        || word("hidden")
        || word("bend")
        || has("bending")
        || has("bendline")
        || word("fold")
        || has("construction")
        || has("tangent")
        || word("hatch")
        || word("viewport")
        || word("sketch") && has("bend")
        || word("symbol")
        || word("legend")
    {
        return Role::Note;
    }
    if l.contains("center") || l.contains("phantom") || l.contains("hidden") || l.contains("dashdot") {
        return Role::Note;
    }
    Role::Cut
}

/// An entity reduced to its simple parts, with what each is for.
pub(crate) struct Part {
    pub ent: Entity,
    pub role: Role,
    pub layer: usize,
    /// Index of the source entity in its space.
    pub src: usize,
    pub len: f64,
    pub annotation: bool,
}

pub(crate) struct Gathered {
    pub parts: Vec<Part>,
    pub layers: Vec<LayerUse>,
    pub words: Vec<Words>,
    pub sheet: Option<usize>,
    pub zs: (f64, f64),
    pub solids: usize,
    pub missing: Vec<String>,
}

/// True when the space holds something that could be cut.
fn has_curves(dwg: &Drawing, ents: &[Entity]) -> bool {
    ents.iter().any(|e| dwg.is_visible(e) && expand_noting(dwg, e, &Xform2::IDENTITY, 0).iter().any(|(s, note)| !note && s.kind.curve().is_some()))
}

pub(crate) fn gather(dwg: &Drawing, opts: &Options) -> Gathered {
    let mut sheet = None;
    if !has_curves(dwg, &dwg.entities) {
        sheet = dwg.layouts.iter().position(|l| has_curves(dwg, &l.entities));
    }
    let ents = match sheet {
        Some(i) => &dwg.layouts[i].entities,
        None => &dwg.entities,
    };
    let mut layers: Vec<LayerUse> = dwg
        .layers
        .iter()
        .map(|l| {
            let set = opts.roles.iter().find(|(n, _)| n.eq_ignore_ascii_case(&l.name)).map(|r| r.1);
            LayerUse { name: l.name.clone(), role: set.unwrap_or_else(|| guess_role(&l.name, &l.linetype)), len: 0.0, count: 0, rgb: l.color.rgb(false), hidden: !l.visible() }
        })
        .collect();
    let index: std::collections::HashMap<String, usize> = dwg.layers.iter().enumerate().map(|(i, l)| (l.name.to_lowercase(), i)).collect();
    let mut g = Gathered { parts: Vec::new(), layers: Vec::new(), words: Vec::new(), sheet, zs: (f64::MAX, f64::MIN), solids: 0, missing: Vec::new() };
    for (src, e) in ents.iter().enumerate() {
        if !dwg.is_visible(e) {
            continue;
        }
        if let EntityKind::Insert(i) = &e.kind {
            if dwg.block(&i.block).is_none() && !g.missing.contains(&i.block) {
                g.missing.push(i.block.clone());
            }
        }
        for (s, annotation) in expand_noting(dwg, e, &Xform2::IDENTITY, 0) {
            if s.props.invisible || dwg.layer(&s.props.layer).is_some_and(|l| !l.visible()) {
                continue;
            }
            let layer = index.get(&s.props.layer.to_lowercase()).copied().unwrap_or(0);
            let set = opts.roles.iter().any(|(n, _)| n.eq_ignore_ascii_case(&layers[layer].name));
            let mut role = layers[layer].role;
            if annotation {
                role = Role::Note;
            } else if role == Role::Cut && !set && !s.props.linetype.eq_ignore_ascii_case("ByLayer") && guess_role("", &s.props.linetype) == Role::Note {
                role = Role::Note;
            }
            match &s.kind {
                EntityKind::Text(t) => {
                    if !annotation && !t.value.trim().is_empty() {
                        g.words.push(Words { value: t.value.clone(), at: t.at, height: t.height, layer, role });
                    }
                }
                EntityKind::Solid3d(_) | EntityKind::Mesh(_) | EntityKind::Face3d { .. } => g.solids += 1,
                EntityKind::Ray { .. } | EntityKind::XLine { .. } => role = Role::Note,
                _ => {}
            }
            if !annotation {
                let mut z = |v: f64| g.zs = (g.zs.0.min(v), g.zs.1.max(v));
                match &s.kind {
                    EntityKind::Line { a, b } => {
                        z(a.z);
                        z(b.z);
                    }
                    EntityKind::Circle { c, .. } | EntityKind::Arc { c, .. } => z(c.z),
                    EntityKind::Polyline { elevation, .. } => z(*elevation),
                    EntityKind::Polyline3d { pts, .. } => pts.iter().for_each(|p| z(p.z)),
                    _ => {}
                }
            }
            let len = s.kind.curve().map_or(0.0, |c| c.len());
            if !annotation && s.kind.curve().is_some() {
                layers[layer].len += if len.is_finite() { len } else { 0.0 };
                layers[layer].count += 1;
            }
            g.parts.push(Part { ent: s, role, layer, src, len, annotation });
        }
    }
    // Everything on layers that look like notes: then the names say nothing, and it is all for cutting.
    if !g.parts.iter().any(|p| p.role == Role::Cut && p.ent.kind.curve().is_some()) {
        for p in &mut g.parts {
            let set = opts.roles.iter().any(|(n, _)| n.eq_ignore_ascii_case(&layers[p.layer].name));
            if !set && p.role == Role::Note && p.ent.kind.curve().is_some() && !p.annotation {
                p.role = Role::Cut;
                layers[p.layer].role = Role::Cut;
            }
        }
    }
    g.layers = layers;
    g
}

/// Everything visible that is not a cut line, in simple entities: marks, notes, text and fills.
pub fn scenery(dwg: &Drawing, opts: &Options) -> Vec<(Entity, Role)> {
    gather(dwg, opts).parts.into_iter().filter(|p| p.role != Role::Cut || p.ent.kind.curve().is_none()).map(|p| (p.ent, p.role)).collect()
}

impl Check {
    pub fn new(dwg: &Drawing, opts: &Options) -> Check {
        let g = gather(dwg, opts);
        let mut size = Bbox2::EMPTY;
        let mut raw: Vec<Piece> = Vec::new();
        let mut marks = Vec::new();
        let mut notes = Vec::new();
        for p in &g.parts {
            let Some(c) = p.ent.kind.curve() else { continue };
            if !p.len.is_finite() {
                continue;
            }
            match p.role {
                Role::Note => notes.push(c),
                Role::Mark => marks.push((c, p.layer)),
                Role::Cut => {
                    size = size.union(&c.bbox());
                    let mut add = |curve: Curve2, len: f64| raw.push(Piece { curve, len, props: p.ent.props.clone(), handle: p.ent.handle, layer: p.layer, n: [0, 0], shared: false });
                    match &c {
                        // A repeated corner in a polyline is harmless; a polyline of no size at all is a speck.
                        Curve2::Poly(pl) => {
                            let mut any = false;
                            for s in pl.segs() {
                                if s.len() > 1e-9 {
                                    any = true;
                                    let l = s.len();
                                    add(
                                        match s {
                                            Seg::Line(l) => Curve2::Line(l),
                                            Seg::Arc(a) => Curve2::Arc(a),
                                        },
                                        l,
                                    );
                                }
                            }
                            if !any && !pl.verts.is_empty() {
                                add(Curve2::Line(Line2::new(pl.start(), pl.start())), 0.0);
                            }
                        }
                        c => add(c.clone(), p.len),
                    }
                }
            }
        }
        // Units.
        let stated = unit_mm(dwg.header.insunits);
        let span = size.width().max(size.height());
        let unit = opts.unit.or(stated).unwrap_or_else(|| guess_unit(&raw, span));
        let tol = (opts.join / unit).max(span * 1e-9);
        let len_drawn: f64 = raw.iter().map(|p| p.len).sum();

        let mut c = Check {
            unit,
            unit_stated: stated.is_some(),
            from_sheet: g.sheet.is_some(),
            layers: g.layers.clone(),
            pieces: Vec::new(),
            extras: Vec::new(),
            nodes: Vec::new(),
            paths: Vec::new(),
            loops: Vec::new(),
            gaps: Vec::new(),
            words: g.words.clone(),
            marks,
            notes,
            bbox: size,
            len_drawn,
            len: 0.0,
            pierces: 0,
            parts: 0,
            holes: 0,
            area: 0.0,
            findings: Vec::new(),
            frame: None,
            specks: Vec::new(),
            dropped: Vec::new(),
            tol,
        };
        let (kept, extras) = overlap::separate(raw, tol);
        c.pieces = kept;
        c.connect(extras);
        c.find_specks(opts.tiny / unit);
        c.trace();
        c.nest();
        c.find_gaps(opts.gap / unit);
        if !c.gaps.is_empty() {
            // Outlines and holes are told apart as if the gaps were closed.
            let mut whole = c.clone();
            repair::close_gaps(&mut whole, opts.gap / unit);
            (c.loops, c.parts, c.holes, c.area, c.pierces) = (whole.loops, whole.parts, whole.holes, whole.area, whole.pierces);
        }
        c.len = c.pieces.iter().enumerate().filter(|(i, _)| !c.specks.contains(i)).map(|(_, p)| p.len).sum();
        c.list_findings(dwg, &g, opts);
        c
    }

    fn add(&mut self, kind: &'static str, level: Level, count: usize, value: f64, text: String, at: Vec<Mark>) {
        self.findings.push(Finding { kind, level, count, value, text, at });
    }

    fn list_findings(&mut self, dwg: &Drawing, g: &Gathered, opts: &Options) {
        let spot = |p: Vec2, v: f64| Mark { p, q: None, v };
        if self.pieces.is_empty() && self.extras.is_empty() {
            self.add("empty", Level::Problem, 1, 0.0, String::new(), vec![]);
        }
        // Gaps and other open ends.
        let mut taken: Vec<(usize, usize)> = Vec::new();
        let mut at = Vec::new();
        let mut widest = 0.0f64;
        for gap in &self.gaps {
            taken.push(gap.a);
            taken.push(gap.b);
            widest = widest.max(gap.width);
            at.push(Mark { p: self.end(gap.a), q: Some(self.end(gap.b)), v: gap.width });
        }
        if !at.is_empty() {
            self.add("gap", Level::Problem, at.len(), widest, String::new(), at);
        }
        let taken: std::collections::HashSet<(usize, usize)> = taken.into_iter().collect();
        let open: Vec<Mark> = self.free_ends().into_iter().filter(|e| !taken.contains(e)).map(|e| spot(self.end(e), 0.0)).collect();
        if !open.is_empty() {
            let paths = self.paths.iter().filter(|p| !p.closed).count();
            self.add("open", Level::Problem, paths.max(1), open.len() as f64, String::new(), open);
        }
        // Corners taken as closed whose ends are a hair apart.
        let deg = self.degrees();
        let mut loose: std::collections::BTreeMap<usize, Mark> = std::collections::BTreeMap::new();
        for (i, p) in self.pieces.iter().enumerate() {
            for e in 0..2 {
                let k = p.n[e];
                if k == graph::NONE || deg[k] != 2 {
                    continue;
                }
                let (at, end) = (self.nodes[k], self.end((i, e)));
                let d = at.dist(end);
                if d * self.unit > 0.004 && loose.get(&k).is_none_or(|m| m.v < d) {
                    loose.insert(k, Mark { p: at, q: Some(end), v: d });
                }
            }
        }
        if !loose.is_empty() {
            let widest = loose.values().fold(0.0f64, |w, m| w.max(m.v));
            self.add("loose", Level::Note, loose.len(), widest, String::new(), loose.into_values().collect());
        }
        // The same line cut twice.
        let same: Vec<Mark> = self.extras.iter().filter(|e| e.same).map(|e| spot(e.curve.at(e.curve.t_max() * 0.5), e.len)).collect();
        if !same.is_empty() {
            let tot = same.iter().map(|m| m.v).sum();
            self.add("duplicate", Level::Problem, same.len(), tot, String::new(), same);
        }
        let part: Vec<Mark> = self.extras.iter().filter(|e| !e.same).map(|e| spot(e.curve.at(e.curve.t_max() * 0.5), e.len)).collect();
        if !part.is_empty() {
            let tot = part.iter().map(|m| m.v).sum();
            self.add("overlap", Level::Problem, part.len(), tot, String::new(), part);
        }
        let shared: Vec<Mark> = self.pieces.iter().filter(|p| p.shared).map(|p| spot(p.curve.at(p.curve.t_max() * 0.5), p.len)).collect();
        if !shared.is_empty() {
            let tot = shared.iter().map(|m| m.v).sum();
            self.add("shared", Level::Note, shared.len(), tot, String::new(), shared);
        }
        let specks: Vec<Mark> = self.specks.iter().map(|&i| spot(self.pieces[i].curve.start(), self.pieces[i].len)).collect();
        if !specks.is_empty() {
            self.add("speck", Level::Problem, specks.len(), 0.0, String::new(), specks);
        }
        let (cross, pairs) = self.crossings();
        if !cross.is_empty() {
            self.add("crossing", Level::Problem, pairs, cross.len() as f64, String::new(), cross);
        }
        let branch: Vec<Mark> = self.branches().into_iter().map(|p| spot(p, 0.0)).collect();
        if !branch.is_empty() {
            self.add("branch", Level::Look, branch.len(), 0.0, String::new(), branch);
        }
        let cut_words: Vec<&Words> = self.words.iter().filter(|w| w.role != Role::Note).collect();
        if !cut_words.is_empty() {
            let at = cut_words.iter().map(|w| spot(w.at, w.height)).collect();
            let sample = cut_words.iter().take(3).map(|w| w.value.trim().to_string()).collect::<Vec<_>>().join(" / ");
            // Writing beside the part is a note to the reader; on the part it is meant to be made.
            let on_part = cut_words.iter().any(|w| self.loops.iter().any(|l| self.frame != Some(l.bbox) && l.poly.contains(w.at)));
            self.add("text", if on_part { Level::Problem } else { Level::Note }, cut_words.len(), 0.0, sample, at);
        }
        if !self.unit_stated && opts.unit.is_none() && !self.pieces.is_empty() {
            self.add("units", Level::Look, 1, self.unit, String::new(), vec![]);
        }
        if let Some(b) = self.frame {
            let n = self.loops.iter().filter(|l| l.depth == 0).count() - 1;
            self.add("frame", Level::Look, n, 0.0, String::new(), vec![spot(v2(b.center().x, b.min.y), b.width())]);
        }
        let loose: Vec<Mark> = self.loops.iter().filter(|l| l.depth >= 2 && l.depth % 2 == 0).map(|l| spot(l.bbox.center(), l.area)).collect();
        if !loose.is_empty() {
            self.add("island", Level::Look, loose.len(), 0.0, String::new(), loose);
        }
        let facets: Vec<Mark> = self.loops.iter().filter(|l| l.facets > 0).map(|l| spot(l.bbox.center(), l.facets as f64)).collect();
        if !facets.is_empty() {
            let v = facets.iter().map(|m| m.v).fold(0.0, f64::max);
            self.add("facets", Level::Look, facets.len(), v, String::new(), facets);
        }
        if g.zs.0 <= g.zs.1 && g.zs.1 - g.zs.0 > self.tol.max(1e-6) {
            self.add("height", Level::Look, 1, g.zs.1 - g.zs.0, String::new(), vec![]);
        }
        if g.solids > 0 {
            self.add("solid", Level::Look, g.solids, 0.0, String::new(), vec![]);
        }
        if !g.missing.is_empty() {
            self.add("missing", Level::Problem, g.missing.len(), 0.0, g.missing.join(", "), vec![]);
        }
        if g.sheet.is_some() {
            self.add("sheet", Level::Look, 1, 0.0, String::new(), vec![]);
        }
        let hidden = dwg.layers.iter().filter(|l| !l.visible() && dwg.entities.iter().any(|e| e.props.layer.eq_ignore_ascii_case(&l.name))).map(|l| l.name.clone()).collect::<Vec<_>>();
        if !hidden.is_empty() {
            self.add("hidden", Level::Note, hidden.len(), 0.0, hidden.join(", "), vec![]);
        }
        self.findings.sort_by_key(|f| std::cmp::Reverse(f.level));
    }

    /// Indices of the pieces that are specks.
    pub fn specks(&self) -> &[usize] {
        &self.specks
    }

    /// Take pieces out, as if they had never been drawn.
    pub fn leave_out(&mut self, gone: &[usize]) {
        for &i in gone {
            self.pieces[i].n = [usize::MAX, usize::MAX];
            self.pieces[i].shared = false;
            if !self.specks.contains(&i) {
                self.specks.push(i);
            }
        }
        self.dropped.extend(gone);
        self.trace();
        self.nest();
    }

    /// How close counts as touching, in drawing units.
    pub fn tolerance(&self) -> f64 {
        self.tol
    }

    /// The place of one end of a piece.
    pub fn end(&self, e: (usize, usize)) -> Vec2 {
        let c = &self.pieces[e.0].curve;
        if e.1 == 0 { c.start() } else { c.end() }
    }

    /// A length in drawing units as people write it.
    pub fn show(&self, v: f64, inch: bool) -> String {
        let mm = v * self.unit;
        if inch {
            return format!("{} in", decimal(mm / 25.4, if mm < 0.254 { 4 } else { 3 }, true, '.'));
        }
        if mm >= 10_000.0 { format!("{} m", decimal(mm / 1000.0, 2, true, '.')) } else { format!("{} mm", decimal(mm, if mm < 10.0 { 3 } else { 2 }, true, '.')) }
    }

    /// A finding in plain words: what is wrong, and what it does.
    pub fn say(&self, f: &Finding, inch: bool) -> (String, String) {
        let n = f.count;
        let many = |one: &str, more: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {more}") };
        let len = |v: f64| self.show(v, inch);
        let (a, b): (String, &str) = match f.kind {
            "empty" => ("Nothing here to cut".into(), "The file opened, but it holds no lines, arcs or curves on a visible layer."),
            "gap" => (
                format!("{}, {}", many("gap", "gaps"), if n == 1 { len(f.value) } else { format!("up to {}", len(f.value)) }),
                "The outline stops short of closing, so a machine can't tell the part from the scrap.",
            ),
            "loose" => (
                format!("{}, {}", many("corner doesn't quite meet", "corners don't quite meet"), if n == 1 { len(f.value) } else { format!("up to {}", len(f.value)) }),
                "Most programs take this as closed. A strict one won't. Repair joins the ends.",
            ),
            "open" => (many("open path", "open paths"), "These ends touch nothing. Right for an engraved line or a slit, wrong for an outline."),
            "duplicate" => (format!("{}, {}", many("line drawn twice", "lines drawn twice"), len(f.value)), "The same cut is made again, and paid for again."),
            "overlap" => (format!("{}, {}", many("line lies on another", "lines lie on others"), len(f.value)), "Part of the cut would be made twice."),
            "shared" => (many("edge shared by two shapes", "edges shared by two shapes"), "Each shape has its own copy, so both stay closed. It will be cut twice."),
            "speck" => (many("speck", "specks"), "Bits too short to see. Each one makes the machine stop and pierce."),
            "crossing" => (many("shape crosses another", "places where shapes cross"), "Cut as drawn, one goes through the other."),
            "branch" => (many("place where three lines meet", "places where three or more lines meet"), "Some programs can't follow an outline past a T."),
            "text" if f.level == Level::Note => (format!("Text beside the part: {}", f.text), "It is stored as typing, not as lines. A machine skips it."),
            "text" => (format!("Text that won't be cut: {}", f.text), "It is stored as typing, not as lines. A machine skips it."),
            "units" => ("The file doesn't say its units".into(), "Check the size. The shop's program will guess, and may guess otherwise."),
            "frame" => (format!("A rectangle round {}", many("part", "parts")), "It looks like the edge of the sheet, and it would be cut too."),
            "island" => (many("piece will fall out", "pieces will fall out"), "Inside a hole with nothing to hold on to, like the middle of an O."),
            "facets" => (format!("{} made of straight lines", many("circle", "circles")), "Cut as drawn, a round hole comes out many-sided."),
            "height" => (format!("Not flat, {} from lowest to highest", len(f.value)), "Lines at different heights often won't join in cutting programs."),
            "solid" => (many("3D shape in the file", "3D shapes in the file"), "Only the flat lines are measured here."),
            "missing" => (format!("Missing: {}", f.text), "The drawing refers to a block that isn't in the file. It may be a linked drawing."),
            "sheet" => ("Drawn on a paper sheet".into(), "Model space is empty. Most cutting programs look only there, and would show nothing."),
            "hidden" => (format!("Switched off: {}", f.text), "These layers are in the file but not shown or measured."),
            k => (k.into(), ""),
        };
        (a, b.into())
    }

    /// Round holes by size: diameter and count, smallest first.
    pub fn hole_sizes(&self) -> Vec<(f64, usize)> {
        let mut v: Vec<(f64, usize)> = Vec::new();
        for l in self.loops.iter().filter(|l| l.depth % 2 == 1) {
            if let Some((_, r)) = l.circle {
                match v.iter_mut().find(|x| (x.0 - 2.0 * r).abs() <= 2.0 * self.tol) {
                    Some(x) => x.1 += 1,
                    None => v.push((2.0 * r, 1)),
                }
            }
        }
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }

    /// Everything measured and found, as JSON. Lengths are in millimetres, places in drawing units.
    pub fn json(&self, inch: bool) -> String {
        let q = |s: &str| {
            let mut o = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' | '\\' => {
                        o.push('\\');
                        o.push(c);
                    }
                    c if (c as u32) < 0x20 => o.push(' '),
                    c => o.push(c),
                }
            }
            o.push('"');
            o
        };
        let n = |v: f64| if v.is_finite() { format!("{v}") } else { "0".into() };
        let k = self.unit;
        let (w, h) = if self.bbox.is_empty() { (0.0, 0.0) } else { (self.bbox.width(), self.bbox.height()) };
        let list = |v: Vec<String>| format!("[{}]", v.join(","));
        let layers = self.layers.iter().filter(|l| l.count > 0).map(|l| {
            let role = match l.role {
                Role::Cut => "cut",
                Role::Mark => "mark",
                Role::Note => "note",
            };
            format!("{{\"name\":{},\"role\":\"{role}\",\"length\":{},\"count\":{},\"color\":\"#{:02x}{:02x}{:02x}\"}}", q(&l.name), n(l.len * k), l.count, l.rgb.0, l.rgb.1, l.rgb.2)
        });
        let findings = self.findings.iter().map(|f| {
            let (a, b) = self.say(f, inch);
            let at = f.at.iter().take(2000).map(|m| match m.q {
                Some(p) => format!("[{},{},{},{}]", n(m.p.x), n(m.p.y), n(p.x), n(p.y)),
                None => format!("[{},{}]", n(m.p.x), n(m.p.y)),
            });
            let level = ["note", "look", "problem"][f.level as usize];
            format!("{{\"kind\":\"{}\",\"level\":\"{level}\",\"count\":{},\"title\":{},\"why\":{},\"at\":{}}}", f.kind, f.count, q(&a), q(&b), list(at.collect()))
        });
        let sizes = self.hole_sizes().into_iter().map(|(d, c)| format!("[{},{c}]", n(d * k)));
        format!(
            "{{\"unit_mm\":{},\"unit_stated\":{},\"width\":{},\"height\":{},\"cut_length\":{},\"cut_length_as_drawn\":{},\"pierces\":{},\"parts\":{},\"holes\":{},\"area\":{},\"hole_sizes\":{},\"layers\":{},\"findings\":{}}}",
            n(k),
            self.unit_stated,
            n(w * k),
            n(h * k),
            n(self.len * k),
            n(self.len_drawn * k),
            self.pierces,
            self.parts,
            self.holes,
            n(self.area * k * k),
            list(sizes.collect()),
            list(layers.collect()),
            list(findings.collect())
        )
    }

    /// True when nothing is in the way of cutting.
    pub fn ok(&self) -> bool {
        self.findings.iter().all(|f| f.level < Level::Problem)
    }
}

/// Without stated units: inches when the sizes fall on inch fractions or are too small to be
/// millimetres, otherwise millimetres.
fn guess_unit(raw: &[Piece], span: f64) -> f64 {
    if span <= 0.0 || raw.is_empty() {
        return 1.0;
    }
    // Radii and lengths that are round numbers in one system and not in the other.
    let (mut inch, mut mm) = (0usize, 0usize);
    for p in raw.iter().take(20_000) {
        let v = match &p.curve {
            Curve2::Arc(a) => 2.0 * a.r,
            Curve2::Line(l) => l.len(),
            _ => continue,
        };
        if v < 1e-6 {
            continue;
        }
        let round = |x: f64, eps: f64| (x - x.round()).abs() < eps;
        // Halves of a millimetre against sixteenths of an inch, both read from the bare number.
        let as_mm = round(v * 2.0, 1e-3);
        let as_in = round(v * 16.0, 2e-3) || round(v * 100.0, 1e-3) && v < 1.0;
        match (as_mm, as_in) {
            (true, false) => mm += 1,
            (false, true) => inch += 1,
            _ => {}
        }
    }
    if span < 6.0 || span < 60.0 && inch > 2 * mm { 25.4 } else { 1.0 }
}
