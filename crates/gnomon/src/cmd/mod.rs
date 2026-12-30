//! The command line: AutoCAD-style commands typed or run from script files.
//!
//! Scripts follow AutoCAD's script rules: a space or a line break ends an input, so a blank
//! line or a doubled space answers a prompt with Enter, and a line starting with `;` is a
//! comment. Text prompts (TEXT, MTEXT, attribute values) take the rest of the line.
//! At the command prompt an empty input does nothing (AutoCAD repeats the last command).
//!
//! Points: `x,y` absolute, `@dx,dy` relative to the last point, `d<a` and `@d<a` polar,
//! `#x,y` absolute; lengths in decimal or architectural form (`3'-6 1/2"`); angles in degrees
//! or with `r`/`g`/DMS/surveyor forms. An object snap name before a point (`END 10,0`,
//! `CEN 5,5`, `INT ...`) snaps to the nearest such point within the aperture.

mod annot;
mod draw;
mod model3d;
mod modify;

use crate::geom::*;
use crate::math::*;
use crate::model::explode::{expand, simple_bbox, text_world_strokes};
use crate::model::units::{parse_angle, parse_length};
use crate::model::*;
use std::path::PathBuf;

pub use annot::save_drawing;

pub type CmdResult = Result<(), String>;

/// Script input: AutoCAD tokenization (each space or newline is one Enter).
pub struct Input {
    chars: Vec<char>,
    pos: usize,
    pub line: usize,
    /// The line the last input started on.
    pub tok_line: usize,
    at_line_start: bool,
}

impl Input {
    pub fn new(text: &str) -> Input {
        Input { chars: text.replace("\r\n", "\n").replace('\t', " ").chars().collect(), pos: 0, line: 1, tok_line: 1, at_line_start: true }
    }

    pub fn eof(&self) -> bool {
        self.pos >= self.chars.len()
    }

    fn skip_comments(&mut self) {
        while self.at_line_start && self.pos < self.chars.len() && self.chars[self.pos] == ';' {
            while self.pos < self.chars.len() && self.chars[self.pos] != '\n' {
                self.pos += 1;
            }
            if self.pos < self.chars.len() {
                self.pos += 1;
                self.line += 1;
            }
        }
    }

    /// The next input; `Some("")` is Enter, `None` the end of the script.
    pub fn token(&mut self) -> Option<String> {
        self.skip_comments();
        if self.eof() {
            return None;
        }
        self.tok_line = self.line;
        let mut s = String::new();
        if self.chars[self.pos] == '"' {
            // Quoted input (file names with spaces).
            self.pos += 1;
            while self.pos < self.chars.len() && self.chars[self.pos] != '"' && self.chars[self.pos] != '\n' {
                s.push(self.chars[self.pos]);
                self.pos += 1;
            }
            if self.pos < self.chars.len() && self.chars[self.pos] == '"' {
                self.pos += 1;
            }
        } else {
            while self.pos < self.chars.len() && self.chars[self.pos] != ' ' && self.chars[self.pos] != '\n' {
                s.push(self.chars[self.pos]);
                self.pos += 1;
            }
        }
        // One separator ends the input.
        self.at_line_start = false;
        if self.pos < self.chars.len() {
            if self.chars[self.pos] == '\n' {
                self.line += 1;
                self.at_line_start = true;
            }
            self.pos += 1;
        }
        Some(s)
    }

    /// The rest of the current line (for text prompts).
    pub fn rest_of_line(&mut self) -> Option<String> {
        self.skip_comments();
        if self.eof() {
            return None;
        }
        let mut s = String::new();
        while self.pos < self.chars.len() && self.chars[self.pos] != '\n' {
            s.push(self.chars[self.pos]);
            self.pos += 1;
        }
        if self.pos < self.chars.len() {
            self.pos += 1;
            self.line += 1;
        }
        self.at_line_start = true;
        Some(s)
    }

    /// Look at the next input without taking it.
    pub fn peek(&mut self) -> Option<String> {
        let save = (self.pos, self.line, self.at_line_start);
        let t = self.token();
        (self.pos, self.line, self.at_line_start) = save;
        t
    }
}

/// Object snap modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    End,
    Mid,
    Cen,
    Nod,
    Qua,
    Int,
    Ins,
    Per,
    Tan,
    Nea,
}

impl Snap {
    pub fn parse(s: &str) -> Option<Snap> {
        let u = s.to_ascii_uppercase();
        let u = u.trim_start_matches('_');
        Some(match u {
            "END" | "ENDP" | "ENDPOINT" => Snap::End,
            "MID" | "MIDPOINT" => Snap::Mid,
            "CEN" | "CENTER" => Snap::Cen,
            "NOD" | "NODE" => Snap::Nod,
            "QUA" | "QUAD" | "QUADRANT" => Snap::Qua,
            "INT" | "INTERSECTION" => Snap::Int,
            "INS" | "INSERT" => Snap::Ins,
            "PER" | "PERP" | "PERPENDICULAR" => Snap::Per,
            "TAN" | "TANGENT" => Snap::Tan,
            "NEA" | "NEAR" | "NEAREST" => Snap::Nea,
            _ => return None,
        })
    }
}

pub struct Session {
    pub dwg: Drawing,
    /// Current space: model or a paper-space layout.
    pub space: Space,
    /// In a layout, the viewport being worked through (MSPACE), if any.
    pub active_vp: Option<usize>,
    undo: Vec<(Drawing, Space)>,
    redo: Vec<(Drawing, Space)>,
    pub previous: Vec<Handle>,
    pub last: Vec2,
    /// Messages from inquiry commands and warnings.
    pub log: Vec<String>,
    /// Directory relative file names are resolved against.
    pub dir: PathBuf,
    /// Pick and snap aperture in drawing units; 0 chooses 1% of the drawing size.
    pub pickbox: f64,
    pub hatch: (String, f64, f64),
    pub last_dim: Option<Handle>,
    pub dimdli: f64,
    pub polyline_width: f64,
    /// Entities removed by the last ERASE (for OOPS).
    pub oops: Vec<Entity>,
    /// The window or polygon of the last W/C/WP/CP selection (for STRETCH).
    pub last_window: Option<Vec<Vec2>>,
    /// Script nesting depth.
    pub depth: usize,
    /// The DXF file last saved to (QSAVE).
    pub file: Option<PathBuf>,
    /// Elevation of the last 3D point entered.
    pub last_z: f64,
    /// Chord deviation of curved solid faces, relative to the radius (FACETDEV).
    pub facetdev: f64,
}

impl Default for Session {
    fn default() -> Self {
        Session::new(Drawing::new())
    }
}

impl Session {
    pub fn new(dwg: Drawing) -> Session {
        Session {
            dwg,
            space: Space::Model,
            active_vp: None,
            undo: Vec::new(),
            redo: Vec::new(),
            previous: Vec::new(),
            last: Vec2::ZERO,
            log: Vec::new(),
            dir: PathBuf::from("."),
            pickbox: 0.0,
            hatch: ("ANSI31".into(), 1.0, 0.0),
            last_dim: None,
            dimdli: 3.75,
            polyline_width: 0.0,
            oops: Vec::new(),
            last_window: None,
            depth: 0,
            file: None,
            last_z: 0.0,
            facetdev: 0.002,
        }
    }

    pub fn msg(&mut self, s: impl Into<String>) {
        self.log.push(s.into());
    }

    /// Entities of the current space.
    pub fn ents(&self) -> &Vec<Entity> {
        match self.space {
            Space::Model => &self.dwg.entities,
            Space::Layout(i) => &self.dwg.layouts[i].entities,
        }
    }

    pub fn ents_mut(&mut self) -> &mut Vec<Entity> {
        match self.space {
            Space::Model => &mut self.dwg.entities,
            Space::Layout(i) => &mut self.dwg.layouts[i].entities,
        }
    }

    /// Add an entity to the current space with the current properties.
    pub fn add(&mut self, kind: EntityKind) -> Handle {
        let mut e = Entity::with_props(kind, self.dwg.current_props());
        e.handle = self.dwg.new_handle();
        let h = e.handle;
        self.ents_mut().push(e);
        h
    }

    /// Add an entity keeping its properties (new handle).
    pub fn add_entity(&mut self, mut e: Entity) -> Handle {
        e.handle = self.dwg.new_handle();
        let h = e.handle;
        let layer = e.props.layer.clone();
        self.dwg.ensure_layer(&layer);
        self.ents_mut().push(e);
        h
    }

    pub fn get(&self, h: Handle) -> Option<&Entity> {
        self.ents().iter().find(|e| e.handle == h)
    }

    pub fn get_mut(&mut self, h: Handle) -> Option<&mut Entity> {
        self.ents_mut().iter_mut().find(|e| e.handle == h)
    }

    pub fn remove(&mut self, h: Handle) -> Option<Entity> {
        let v = self.ents_mut();
        let i = v.iter().position(|e| e.handle == h)?;
        Some(v.remove(i))
    }

    /// Replace an entity's geometry, keeping its handle and properties.
    pub fn set_kind(&mut self, h: Handle, kind: EntityKind) {
        if let Some(e) = self.get_mut(h) {
            e.kind = kind;
        }
    }

    fn locked(&self, e: &Entity) -> bool {
        self.dwg.entity_layer(e).locked
    }

    pub fn aperture(&self) -> f64 {
        if self.pickbox > 0.0 {
            return self.pickbox;
        }
        let b = self.dwg.extents();
        if b.is_empty() { 1.0 } else { (b.diag() * 0.01).max(1e-6) }
    }

    pub fn undo(&mut self, n: usize) -> usize {
        let mut k = 0;
        while k < n {
            let Some((d, s)) = self.undo.pop() else { break };
            self.redo.push((std::mem::replace(&mut self.dwg, d), self.space));
            self.space = s;
            k += 1;
        }
        k
    }

    /// Put a changed drawing in place of the current one, as one step that can be undone.
    pub fn replace(&mut self, dwg: Drawing) {
        self.redo.clear();
        self.undo.push((std::mem::replace(&mut self.dwg, dwg), self.space));
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some((d, s)) => {
                self.undo.push((std::mem::replace(&mut self.dwg, d), self.space));
                self.space = s;
                true
            }
            None => false,
        }
    }

    /// Run a script; stops at the first failing command.
    pub fn run_script(&mut self, text: &str) -> CmdResult {
        let mut inp = Input::new(text);
        while let Some(tok) = inp.token() {
            if tok.is_empty() {
                continue;
            }
            let line = inp.tok_line;
            self.command(&tok, &mut inp).map_err(|e| format!("line {line}: {tok}: {e}"))?;
        }
        Ok(())
    }

    /// Run one command line (as typed at the prompt).
    pub fn execute(&mut self, line: &str) -> CmdResult {
        self.run_script(&format!("{line}\n"))
    }

    pub fn command(&mut self, name: &str, inp: &mut Input) -> CmdResult {
        let up = name.to_ascii_uppercase();
        let cmd = up.trim_start_matches(['_', '-', '.']);
        // Undo bookkeeping happens around commands that can change the drawing.
        match cmd {
            "U" => {
                self.undo(1);
                return Ok(());
            }
            "UNDO" => {
                let n = inp.token().and_then(|t| t.parse::<usize>().ok()).unwrap_or(1);
                self.undo(n);
                return Ok(());
            }
            "REDO" => {
                self.redo();
                return Ok(());
            }
            _ => {}
        }
        // Snapshot for undo; dropped again if the command changes nothing.
        let redo = std::mem::take(&mut self.redo);
        self.undo.push((self.dwg.clone(), self.space));
        let r = self.dispatch(cmd, inp);
        let unchanged = self.undo.last().is_some_and(|(d, sp)| *d == self.dwg && *sp == self.space);
        if r.is_err() || unchanged {
            // A failed command leaves the drawing as it was.
            let (d, sp) = self.undo.pop().unwrap();
            self.dwg = d;
            self.space = sp;
            self.redo = redo;
        } else if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        r
    }

    fn dispatch(&mut self, cmd: &str, inp: &mut Input) -> CmdResult {
        if draw::run(self, cmd, inp)? || modify::run(self, cmd, inp)? || annot::run(self, cmd, inp)? || model3d::run(self, cmd, inp)? {
            return Ok(());
        }
        // A system variable name sets that variable.
        if annot::is_variable(cmd) {
            let v = inp.token().ok_or("value expected")?;
            return annot::setvar(self, cmd, &v);
        }
        Err(format!("unknown command {cmd:?}"))
    }

    // ---------------------------------------------------------------- prompts

    fn need(&mut self, inp: &mut Input, what: &str) -> Result<String, String> {
        inp.token().ok_or_else(|| format!("script ended: expected {what}"))
    }

    /// Parse a coordinate; `base` is the reference for relative input.
    pub fn parse_point(&self, s: &str, base: Vec2) -> Option<Vec2> {
        let (rel, s) = match s.strip_prefix('@') {
            Some(r) => (true, r),
            None => (false, s.strip_prefix('#').unwrap_or(s)),
        };
        if rel && s.is_empty() {
            return Some(base);
        }
        let origin = if rel { base } else { Vec2::ZERO };
        if let Some((d, a)) = s.split_once('<') {
            let d = parse_length(d)?;
            let a = parse_angle(a)?;
            return Some(origin + Vec2::from_angle(a) * d);
        }
        let parts: Vec<&str> = s.split(',').collect();
        if parts.len() < 2 || parts.len() > 3 {
            return None;
        }
        let x = parse_length(parts[0])?;
        let y = parse_length(parts[1])?;
        Some(origin + v2(x, y))
    }

    /// A point, with object snaps and FROM; `None` on Enter.
    pub fn point_opt(&mut self, inp: &mut Input, base: Option<Vec2>) -> Result<Option<Vec2>, String> {
        let t = self.need(inp, "a point")?;
        if t.is_empty() {
            return Ok(None);
        }
        self.point_from_token(&t, inp, base).map(Some)
    }

    pub fn point_from_token(&mut self, t: &str, inp: &mut Input, base: Option<Vec2>) -> Result<Vec2, String> {
        let base_pt = base.unwrap_or(self.last);
        if t.eq_ignore_ascii_case("FROM") || t.eq_ignore_ascii_case("_FROM") {
            let b = self.point(inp, base)?;
            let off = self.need(inp, "an offset")?;
            let p = self.parse_point(&off, b).ok_or_else(|| format!("bad offset {off:?}"))?;
            self.last = p;
            return Ok(p);
        }
        if let Some(mode) = Snap::parse(t) {
            let pick_tok = self.need(inp, "a point to snap from")?;
            let pick = self.parse_point(&pick_tok, base_pt).ok_or_else(|| format!("bad point {pick_tok:?}"))?;
            let p = self.snap(mode, pick, base).ok_or_else(|| format!("no {mode:?} snap point near {pick_tok}"))?;
            self.last = p;
            return Ok(p);
        }
        let p = self.parse_point(t, base_pt).ok_or_else(|| format!("point expected, got {t:?}"))?;
        self.last = p;
        Ok(p)
    }

    pub fn point(&mut self, inp: &mut Input, base: Option<Vec2>) -> Result<Vec2, String> {
        self.point_opt(inp, base)?.ok_or_else(|| "a point is required".to_string())
    }

    /// A distance: a number, or a point whose distance from `base` is taken.
    pub fn dist_opt(&mut self, inp: &mut Input, base: Option<Vec2>) -> Result<Option<f64>, String> {
        let t = self.need(inp, "a distance")?;
        if t.is_empty() {
            return Ok(None);
        }
        self.dist_from_token(&t, inp, base).map(Some)
    }

    pub fn dist_from_token(&mut self, t: &str, inp: &mut Input, base: Option<Vec2>) -> Result<f64, String> {
        if let Some(v) = parse_length(t) {
            return Ok(v);
        }
        let b = base.ok_or_else(|| format!("distance expected, got {t:?}"))?;
        let save = self.last;
        let p = self.point_from_token(t, inp, Some(b))?;
        self.last = save;
        Ok(b.dist(p))
    }

    pub fn dist(&mut self, inp: &mut Input, base: Option<Vec2>) -> Result<f64, String> {
        self.dist_opt(inp, base)?.ok_or_else(|| "a distance is required".to_string())
    }

    /// An angle (radians): typed, or the direction from `base` to a point.
    pub fn angle_opt(&mut self, inp: &mut Input, base: Option<Vec2>) -> Result<Option<f64>, String> {
        let t = self.need(inp, "an angle")?;
        if t.is_empty() {
            return Ok(None);
        }
        if let Some(a) = parse_angle(&t) {
            return Ok(Some(a));
        }
        let b = base.ok_or_else(|| format!("angle expected, got {t:?}"))?;
        let save = self.last;
        let p = self.point_from_token(&t, inp, Some(b))?;
        self.last = save;
        Ok(Some((p - b).angle()))
    }

    pub fn real_opt(&mut self, inp: &mut Input) -> Result<Option<f64>, String> {
        let t = self.need(inp, "a number")?;
        if t.is_empty() {
            return Ok(None);
        }
        parse_length(&t).map(Some).ok_or_else(|| format!("number expected, got {t:?}"))
    }

    pub fn int_opt(&mut self, inp: &mut Input) -> Result<Option<i64>, String> {
        let t = self.need(inp, "an integer")?;
        if t.is_empty() {
            return Ok(None);
        }
        t.parse::<i64>().map(Some).map_err(|_| format!("integer expected, got {t:?}"))
    }

    pub fn text_line(&mut self, inp: &mut Input) -> Result<String, String> {
        inp.rest_of_line().ok_or_else(|| "script ended: expected text".to_string())
    }

    // ---------------------------------------------------------------- picking

    /// Distance from a point to an entity as drawn.
    pub fn entity_distance(&self, e: &Entity, p: Vec2) -> f64 {
        let mut best = f64::INFINITY;
        for s in expand(&self.dwg, e, &Xform2::IDENTITY, 0) {
            let d = match &s.kind {
                EntityKind::Point { p: q, .. } => q.xy().dist(p),
                EntityKind::Text(t) => {
                    let b = simple_bbox(&s);
                    if b.contains(p) { 0.0 } else { text_world_strokes(t).iter().flat_map(|st| st.windows(2)).map(|w| point_segment_dist(p, w[0], w[1]).0).fold(f64::INFINITY, f64::min) }
                }
                EntityKind::Solid2d { pts } => {
                    let poly = [pts[0], pts[1], pts[3], pts[2]];
                    if winding_number(&poly, p) != 0 { 0.0 } else { (0..4).map(|i| point_segment_dist(p, poly[i], poly[(i + 1) % 4]).0).fold(f64::INFINITY, f64::min) }
                }
                EntityKind::Hatch(h) => h.loops.iter().map(|l| l.closest(p).1.dist(p)).fold(f64::INFINITY, f64::min),
                EntityKind::Face3d { pts } => (0..4).map(|i| point_segment_dist(p, pts[i].xy(), pts[(i + 1) % 4].xy()).0).fold(f64::INFINITY, f64::min),
                EntityKind::Solid3d(b) => b.edges().into_iter().map(|(i, j)| point_segment_dist(p, b.verts[i].xy(), b.verts[j].xy()).0).fold(f64::INFINITY, f64::min),
                EntityKind::Mesh(m) => m
                    .faces
                    .iter()
                    .flat_map(|f| (0..f.len()).map(move |i| (f[i], f[(i + 1) % f.len()])))
                    .map(|(a, b)| point_segment_dist(p, m.verts[a as usize].xy(), m.verts[b as usize].xy()).0)
                    .fold(f64::INFINITY, f64::min),
                EntityKind::Ray { base, dir } => {
                    let d = dir.xy().norm();
                    let t = (p - base.xy()).dot(d).max(0.0);
                    (base.xy() + d * t).dist(p)
                }
                EntityKind::XLine { base, dir } => {
                    let d = dir.xy().norm();
                    (base.xy() + d * (p - base.xy()).dot(d)).dist(p)
                }
                k => match k.curve() {
                    Some(c) => c.closest(p).1.dist(p),
                    None => f64::INFINITY,
                },
            };
            best = best.min(d);
        }
        best
    }

    /// The selectable entity nearest a pick point within the aperture.
    pub fn pick(&self, p: Vec2) -> Option<Handle> {
        let ap = self.aperture();
        self.ents()
            .iter()
            .filter(|e| self.dwg.is_visible(e) && !self.locked(e))
            .map(|e| (e.handle, self.entity_distance(e, p)))
            .filter(|(_, d)| *d <= ap)
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map(|(h, _)| h)
    }

    /// Pick one object; returns its handle and the pick point.
    pub fn pick_object(&mut self, inp: &mut Input) -> Result<Option<(Handle, Vec2)>, String> {
        let Some(p) = self.point_opt(inp, None)? else { return Ok(None) };
        let h = self.pick(p).ok_or_else(|| format!("no object at {},{}", p.x, p.y))?;
        Ok(Some((h, p)))
    }

    /// Curve of an entity (circles as full arcs, polylines, splines ...).
    pub fn curve_of(&self, h: Handle) -> Option<Curve2> {
        self.get(h)?.kind.curve()
    }

    /// A selection set. Accepts point picks and the options ALL, L(ast), P(revious),
    /// W(indow), C(rossing), WP, CP, F(ence), R(emove), A(dd); Enter ends.
    pub fn select(&mut self, inp: &mut Input) -> Result<Vec<Handle>, String> {
        let mut set: Vec<Handle> = Vec::new();
        let mut removing = false;
        loop {
            let t = self.need(inp, "objects")?;
            if t.is_empty() {
                break;
            }
            let found: Vec<Handle> = match t.to_ascii_uppercase().as_str() {
                "ALL" => self.ents().iter().filter(|e| self.dwg.is_visible(e) && !self.locked(e)).map(|e| e.handle).collect(),
                "L" | "LAST" => self.ents().iter().rev().find(|e| self.dwg.is_visible(e)).map(|e| vec![e.handle]).unwrap_or_default(),
                "P" | "PREVIOUS" => self.previous.clone(),
                "R" | "REMOVE" => {
                    removing = true;
                    continue;
                }
                "A" | "ADD" => {
                    removing = false;
                    continue;
                }
                "W" | "WINDOW" | "C" | "CROSSING" => {
                    let a = self.point(inp, None)?;
                    let b = self.point(inp, Some(a))?;
                    let crossing = t.to_ascii_uppercase().starts_with('C');
                    let rect = vec![v2(a.x.min(b.x), a.y.min(b.y)), v2(a.x.max(b.x), a.y.min(b.y)), v2(a.x.max(b.x), a.y.max(b.y)), v2(a.x.min(b.x), a.y.max(b.y))];
                    let found = self.in_polygon(&rect, crossing);
                    self.last_window = Some(rect);
                    found
                }
                "WP" | "CP" => {
                    let mut poly = Vec::new();
                    while let Some(p) = self.point_opt(inp, poly.last().copied())? {
                        poly.push(p);
                    }
                    if poly.len() < 3 {
                        return Err("a polygon needs three points".into());
                    }
                    let found = self.in_polygon(&poly, t.eq_ignore_ascii_case("CP"));
                    self.last_window = Some(poly);
                    found
                }
                "F" | "FENCE" => {
                    let mut fence: Vec<Vec2> = Vec::new();
                    while let Some(p) = self.point_opt(inp, fence.last().copied())? {
                        fence.push(p);
                    }
                    let fc: Vec<Curve2> = fence.windows(2).map(|w| Curve2::Line(Line2::new(w[0], w[1]))).collect();
                    self.ents()
                        .iter()
                        .filter(|e| self.dwg.is_visible(e) && !self.locked(e))
                        .filter(|e| expand(&self.dwg, e, &Xform2::IDENTITY, 0).iter().filter_map(|s| s.kind.curve()).any(|c| fc.iter().any(|f| !intersect(&c, f, 1e-9).is_empty())))
                        .map(|e| e.handle)
                        .collect()
                }
                _ => {
                    let p = self.point_from_token(&t, inp, None)?;
                    match self.pick(p) {
                        Some(h) => vec![h],
                        None => return Err(format!("nothing selected at {t}")),
                    }
                }
            };
            for h in found {
                if removing {
                    set.retain(|x| *x != h);
                } else if !set.contains(&h) {
                    set.push(h);
                }
            }
        }
        self.previous = set.clone();
        Ok(set)
    }

    /// Entities inside a polygon (window) or inside/crossing it (crossing).
    fn in_polygon(&self, poly: &[Vec2], crossing: bool) -> Vec<Handle> {
        let edges: Vec<Curve2> = (0..poly.len()).map(|i| Curve2::Line(Line2::new(poly[i], poly[(i + 1) % poly.len()]))).collect();
        let inside = |p: Vec2| winding_number(poly, p) != 0;
        self.ents()
            .iter()
            .filter(|e| self.dwg.is_visible(e) && !self.locked(e))
            .filter(|e| {
                let parts = expand(&self.dwg, e, &Xform2::IDENTITY, 0);
                let mut pts: Vec<Vec2> = Vec::new();
                let mut curves: Vec<Curve2> = Vec::new();
                for s in &parts {
                    match s.kind.curve() {
                        Some(c) => {
                            pts.extend(c.flatten(c.bbox().diag().max(1e-9) * 1e-3));
                            curves.push(c);
                        }
                        None => {
                            let b = simple_bbox(s);
                            if !b.is_empty() {
                                pts.extend([b.min, b.max, v2(b.min.x, b.max.y), v2(b.max.x, b.min.y)]);
                            }
                        }
                    }
                }
                if pts.is_empty() {
                    return false;
                }
                let all_in = pts.iter().all(|p| inside(*p));
                if !crossing {
                    return all_in;
                }
                all_in || pts.iter().any(|p| inside(*p)) || curves.iter().any(|c| edges.iter().any(|f| !intersect(c, f, 1e-9).is_empty()))
            })
            .map(|e| e.handle)
            .collect()
    }

    // ---------------------------------------------------------------- snapping

    /// Simple entities (blocks and dimensions expanded) near a point.
    fn near_parts(&self, p: Vec2, ap: f64) -> Vec<Entity> {
        let mut out = Vec::new();
        for e in self.ents() {
            if !self.dwg.is_visible(e) {
                continue;
            }
            for s in expand(&self.dwg, e, &Xform2::IDENTITY, 0) {
                let b = simple_bbox(&s);
                if b.is_empty() || b.expand(ap).contains(p) {
                    out.push(s);
                }
            }
        }
        out
    }

    /// Resolve an object snap near `pick`; `from` is the previous point (PER, TAN).
    pub fn snap(&self, mode: Snap, pick: Vec2, from: Option<Vec2>) -> Option<Vec2> {
        let ap = self.aperture();
        let parts = self.near_parts(pick, ap);
        let mut cands: Vec<Vec2> = Vec::new();
        let curves: Vec<Curve2> = parts.iter().filter_map(|s| s.kind.curve()).filter(|c| c.closest(pick).1.dist(pick) <= ap).collect();
        match mode {
            Snap::End => {
                for c in &curves {
                    match c {
                        Curve2::Poly(pl) => cands.extend(pl.verts.iter().map(|v| v.p)),
                        _ if !c.is_closed() => cands.extend([c.at(0.0), c.at(c.t_max())]),
                        _ => {}
                    }
                }
                for s in &parts {
                    match &s.kind {
                        EntityKind::Solid2d { pts } => cands.extend(pts.iter().copied()),
                        EntityKind::Face3d { pts } => cands.extend(pts.iter().map(|q| q.xy())),
                        _ => {}
                    }
                }
            }
            Snap::Mid => {
                for c in &curves {
                    match c {
                        Curve2::Poly(pl) => cands.extend(pl.segs().map(|s| s.at(0.5))),
                        _ if !c.is_closed() => cands.push(c.at(c.param_at_len(c.len() / 2.0))),
                        _ => {}
                    }
                }
            }
            Snap::Cen => {
                for c in &curves {
                    match c {
                        Curve2::Arc(a) => cands.push(a.c),
                        Curve2::Ellipse(e) => cands.push(e.c),
                        Curve2::Poly(pl) => cands.extend(pl.segs().filter_map(|s| if let Seg::Arc(a) = s { Some(a.c) } else { None })),
                        _ => {}
                    }
                }
            }
            Snap::Qua => {
                for c in &curves {
                    if let Curve2::Arc(a) = c {
                        for k in 0..4 {
                            let ang = k as f64 * std::f64::consts::FRAC_PI_2;
                            if a.contains_angle(ang, 1e-12) {
                                cands.push(Vec2::polar(a.c, a.r, ang));
                            }
                        }
                    }
                }
            }
            Snap::Nod => {
                for s in &parts {
                    if let EntityKind::Point { p, .. } = &s.kind {
                        cands.push(p.xy());
                    }
                }
            }
            Snap::Ins => {
                for e in self.ents() {
                    match &e.kind {
                        EntityKind::Insert(i) => cands.push(i.at.xy()),
                        EntityKind::Text(t) => cands.push(if t.is_left_baseline() { t.at } else { t.align_pt }),
                        EntityKind::MText(m) => cands.push(m.at),
                        _ => {}
                    }
                }
                cands.retain(|q| q.dist(pick) <= ap);
            }
            Snap::Int => {
                for i in 0..curves.len() {
                    for j in i + 1..curves.len() {
                        cands.extend(intersect(&curves[i], &curves[j], 1e-9).iter().map(|h| h.p));
                    }
                    cands.extend(self_intersect(&curves[i], 1e-9).iter().map(|h| h.p));
                }
                cands.retain(|q| q.dist(pick) <= ap);
            }
            Snap::Nea => cands.extend(curves.iter().map(|c| c.closest(pick).1)),
            Snap::Per => {
                let f = from?;
                for c in &curves {
                    match c {
                        Curve2::Line(l) => {
                            let d = l.dir().norm();
                            cands.push(l.a + d * (f - l.a).dot(d));
                        }
                        Curve2::Arc(a) => {
                            let u = (f - a.c).norm();
                            cands.extend([a.c + u * a.r, a.c - u * a.r]);
                        }
                        other => {
                            // Feet of perpendiculars: stationary points of the distance from `f`.
                            let pts = other.flatten_params(other.len().max(1e-9) * 1e-3);
                            for w in pts.windows(3) {
                                let d0 = w[0].1.dist(f);
                                let d1 = w[1].1.dist(f);
                                let d2 = w[2].1.dist(f);
                                if (d1 <= d0 && d1 <= d2) || (d1 >= d0 && d1 >= d2) {
                                    cands.push(w[1].1);
                                }
                            }
                        }
                    }
                }
            }
            Snap::Tan => {
                let f = from?;
                for c in &curves {
                    if let Curve2::Arc(a) = c {
                        let d = f.dist(a.c);
                        if d > a.r {
                            let base = (f - a.c).angle();
                            let off = (a.r / d).acos();
                            for ang in [base + off, base - off] {
                                if a.contains_angle(ang, 1e-12) || a.sweep.abs() >= std::f64::consts::TAU - 1e-12 {
                                    cands.push(Vec2::polar(a.c, a.r, ang));
                                }
                            }
                        }
                    }
                }
            }
        }
        cands.into_iter().min_by(|a, b| a.dist(pick).partial_cmp(&b.dist(pick)).unwrap())
    }
}

/// Match an input against keyword options written AutoCAD-style, the capital letters being
/// the accepted abbreviation (`"CEnter"` accepts `CE` or `CENTER`). Returns the option.
pub fn keyword<'a>(t: &str, options: &[&'a str]) -> Option<&'a str> {
    let u = t.trim_start_matches('_').to_ascii_uppercase();
    if u.is_empty() {
        return None;
    }
    options.iter().copied().find(|opt| {
        let abbr: String = opt.chars().take_while(|c| !c.is_ascii_lowercase()).collect();
        u == opt.to_ascii_uppercase() || (!abbr.is_empty() && u == abbr.to_ascii_uppercase())
    })
}

#[cfg(test)]
mod tests;
