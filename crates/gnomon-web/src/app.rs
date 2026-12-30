//! The open drawing and what the page can ask of it.

use crate::draw::{self, Group, Stream};
use gnomon::check::{Check, Options, Repair, Role, repair, scenery, unit_mm};
use gnomon::cmd::Session;
use gnomon::geom::*;
use gnomon::io::{dxf, plot};
use gnomon::math::*;
use gnomon::model::*;
use gnomon::render::{RenderOpts, Sheet, render};
use gnomon::sheet::{self, SheetOptions};

type Answer = Result<Vec<u8>, String>;

#[derive(Default)]
pub struct App {
    s: Session,
    opts: Options,
    check: Option<Check>,
    inch: bool,
    /// Damaged places read past, and entity types not understood.
    mended: Vec<(usize, String)>,
    skipped: Vec<(String, usize)>,
    version: String,
    /// The picked path: pieces of the check.
    picked: Vec<usize>,
}

/// `key=value` lines.
struct Args<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Args<'a> {
    fn new(b: &'a [u8]) -> Args<'a> {
        Args(std::str::from_utf8(b).unwrap_or("").lines().filter_map(|l| l.split_once('=')).collect())
    }
    fn get(&self, k: &str) -> Option<&'a str> {
        self.0.iter().find(|x| x.0 == k).map(|x| x.1)
    }
    fn num(&self, k: &str) -> Option<f64> {
        self.get(k)?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
    }
    fn on(&self, k: &str) -> bool {
        self.get(k) == Some("1")
    }
}

fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => o.extend(['\\', c]),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

impl App {
    pub fn call(&mut self, op: u32, req: &[u8]) -> Answer {
        let a = Args::new(req);
        match op {
            1 => self.open(req),
            2 => self.settings(&a),
            3 => self.geometry(),
            4 => self.repair(&a),
            5 => self.save(&a),
            6 => self.sheet(&a),
            7 => self.template(&a),
            8 => self.command(std::str::from_utf8(req).unwrap_or("")),
            9 => {
                self.s.undo(1);
                self.report()
            }
            10 => {
                self.s.redo();
                self.report()
            }
            11 => self.snap(&a),
            12 => self.pick(&a),
            13 => self.erase(),
            14 => self.dimension(&a),
            15 => self.fresh(&a),
            16 => self.tiles(&a),
            17 => self.resize(&a),
            _ => Err("unknown request".into()),
        }
    }

    fn start(&mut self, d: Drawing) {
        self.inch = matches!(d.header.insunits, 1 | 2 | 8 | 9 | 10);
        let stated = unit_mm(d.header.insunits).is_some();
        self.s = Session::new(d);
        self.opts = Options::default();
        self.picked.clear();
        self.check = None;
        if !stated {
            // Without stated units, show the size in whichever unit was guessed.
            self.inch = (Check::new(&self.s.dwg, &self.opts).unit - 25.4).abs() < 1e-9;
        }
    }

    fn open(&mut self, bytes: &[u8]) -> Answer {
        let (d, r) = dxf::read_with_report(bytes).map_err(|e| if e.at > 1 { format!("Line {}: {}", e.at, e.msg) } else { e.msg })?;
        self.mended = r.mended;
        self.skipped = r.skipped.into_iter().collect();
        self.version = r.version;
        self.start(d);
        self.report()
    }

    fn fresh(&mut self, a: &Args) -> Answer {
        (self.mended, self.skipped, self.version) = (vec![], vec![], String::new());
        let mut d = Drawing::new();
        d.header.insunits = if a.on("inch") { 1 } else { 4 };
        self.start(d);
        self.report()
    }

    /// `unit` in millimetres (or 0 for what the file says), `inch` for display, `gap`, and a line
    /// `role=LAYER<tab>cut|mark|note` for each layer the user has set.
    fn settings(&mut self, a: &Args) -> Answer {
        self.opts.unit = a.num("unit").filter(|u| *u > 0.0);
        self.inch = a.on("inch");
        self.opts.gap = a.num("gap").unwrap_or(2.0).clamp(0.0, 1000.0);
        self.opts.roles =
            a.0.iter()
                .filter(|x| x.0 == "role")
                .filter_map(|x| x.1.rsplit_once('\t'))
                .map(|(n, r)| {
                    let role = match r {
                        "mark" => Role::Mark,
                        "note" => Role::Note,
                        _ => Role::Cut,
                    };
                    (n.to_string(), role)
                })
                .collect();
        self.report()
    }

    fn look(&mut self) -> &Check {
        if self.check.is_none() {
            self.check = Some(Check::new(&self.s.dwg, &self.opts));
        }
        self.check.as_ref().unwrap()
    }

    fn report(&mut self) -> Answer {
        self.check = None;
        self.picked.clear();
        let inch = self.inch;
        let c = self.look();
        let check = c.json(inch);
        let curves = c.pieces.iter().filter(|p| matches!(p.curve, Curve2::Spline(_) | Curve2::Ellipse(_))).count();
        // Separate entities among the cuts, which joining would bring down to one a path.
        let mut handles: Vec<Handle> = c.pieces.iter().map(|p| p.handle).collect();
        handles.sort_unstable();
        handles.dedup();
        let loose = handles.len();
        let mut b = c.bbox;
        if b.is_empty() {
            b = self.s.dwg.extents();
        }
        let extent = if b.is_empty() { "null".into() } else { format!("[{},{},{},{}]", b.min.x, b.min.y, b.max.x, b.max.y) };
        let log: Vec<String> = std::mem::take(&mut self.s.log).iter().map(|l| quote(l)).collect();
        let mended: Vec<String> = self.mended.iter().take(20).map(|(l, m)| format!("[{l},{}]", quote(m))).collect();
        let skipped: Vec<String> = self.skipped.iter().map(|(k, n)| format!("[{},{n}]", quote(k))).collect();
        Ok(format!(
            "{{\"check\":{check},\"inch\":{},\"version\":{},\"extent\":{extent},\"curves\":{curves},\"loose\":{loose},\"entities\":{},\"undo\":{},\"redo\":{},\"mended\":[{}],\"mended_count\":{},\"skipped\":[{}],\"log\":[{}]}}",
            self.inch,
            quote(&self.version),
            self.s.dwg.entities.len(),
            self.s.undo_depth(),
            self.s.redo_depth(),
            mended.join(","),
            self.mended.len(),
            skipped.join(","),
            log.join(",")
        )
        .into_bytes())
    }

    fn geometry(&mut self) -> Answer {
        self.look();
        let c = self.check.as_ref().unwrap();
        let others = scenery(&self.s.dwg, &self.opts);
        let mut b = c.bbox;
        if b.is_empty() {
            b = self.s.dwg.extents();
        }
        Ok(draw::drawing(c, &others, b))
    }

    fn repair(&mut self, a: &Args) -> Answer {
        self.look();
        let r = Repair {
            gaps: if a.on("gaps") { self.opts.gap } else { 0.0 },
            doubles: a.on("doubles"),
            specks: a.on("specks"),
            join: a.on("join"),
            rounds: a.on("rounds"),
            arcs: if a.on("arcs") { a.num("within").unwrap_or(0.02).clamp(1e-4, 10.0) } else { 0.0 },
            letters: a.on("letters"),
            frame: a.on("frame"),
            drop_notes: a.on("drop"),
            unit: None,
        };
        let fixed = repair(&self.s.dwg, self.check.as_ref().unwrap(), &self.opts, &r);
        // The repaired drawing states its units.
        self.opts.unit = None;
        self.s.replace(fixed);
        self.report()
    }

    /// `as=dxf|svg|png-size`, `version=R12|R2000|R2007`, `code` the INSUNITS code to write in.
    fn save(&mut self, a: &Args) -> Answer {
        self.look();
        let c = self.check.as_ref().unwrap();
        if a.get("as") == Some("svg") {
            // The part at true size, cut lines only as thin strokes.
            let u = c.unit;
            let b = c.bbox;
            if b.is_empty() {
                return Err("There is nothing to save.".into());
            }
            let m = 1.0;
            let view = Xform2::translate(v2(m, m)) * Xform2::scale(u, u) * Xform2::translate(-b.min);
            let o = RenderOpts { paper: true, tol: 0.01, view, linetypes: false, ..RenderOpts::default() };
            let prims = render(&self.s.dwg, &self.s.dwg.entities, &o);
            return Ok(plot::to_svg(&Sheet { size: v2(b.width() * u + 2.0 * m, b.height() * u + 2.0 * m), prims }, None).into_bytes());
        }
        let v = dxf::Version::parse(a.get("version").unwrap_or("R2000")).ok_or("unknown DXF version")?;
        let mut d = self.s.dwg.clone();
        let code = a.num("code").unwrap_or(0.0) as i16;
        if let Some(to) = unit_mm(code) {
            let k = c.unit / to;
            if (k - 1.0).abs() > 1e-12 {
                sheet::rescale(&mut d, k);
            }
            d.header.insunits = code;
            d.header.measurement = i16::from(!matches!(code, 1 | 2));
        }
        Ok(dxf::write(&d, v).into_bytes())
    }

    /// `as=svg|pdf|dxf`, `w`, `h` in millimetres, `title`, `dims`, and `cell=LABEL<tab>VALUE` lines.
    fn sheet(&mut self, a: &Args) -> Answer {
        self.look();
        let c = self.check.as_ref().unwrap();
        if c.bbox.is_empty() {
            return Err("There is nothing to draw.".into());
        }
        let title = a.get("title").unwrap_or("Part").to_string();
        let cells = a.0.iter().filter(|x| x.0 == "cell").filter_map(|x| x.1.split_once('\t')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let o = SheetOptions { paper: v2(a.num("w").unwrap_or(297.0), a.num("h").unwrap_or(210.0)), inch: self.inch, title: title.clone(), cells, dims: a.on("dims") };
        let d = sheet::drawing_sheet(&self.s.dwg, c, &o);
        let plot = |d: &Drawing| sheet::plot_first(d).ok_or("There is nothing to draw.".to_string());
        Ok(match a.get("as") {
            Some("dxf") => dxf::write(&d, dxf::Version::R2000).into_bytes(),
            Some("pdf") => plot::to_pdf(&[plot(&d)?], &title),
            _ => plot::to_svg(&plot(&d)?, Some((255, 255, 255))).into_bytes(),
        })
    }

    fn template(&mut self, a: &Args) -> Answer {
        self.look();
        let c = self.check.as_ref().unwrap();
        if c.bbox.is_empty() {
            return Err("There is nothing to print.".into());
        }
        let paper = v2(a.num("w").unwrap_or(297.0), a.num("h").unwrap_or(210.0));
        let n = sheet::template_count(c.unit, c.bbox, paper);
        if a.get("as") == Some("count") {
            return Ok(n.to_string().into_bytes());
        }
        if n > 400 {
            return Err(format!("At full size this takes {n} sheets."));
        }
        Ok(plot::to_pdf(&sheet::template(&self.s.dwg, c.unit, c.bbox, paper, self.inch), a.get("title").unwrap_or("Template")))
    }

    /// Where the sheets of a full-size template fall: `[[x0,y0,x1,y1],...]` in drawing units.
    fn tiles(&mut self, a: &Args) -> Answer {
        self.look();
        let c = self.check.as_ref().unwrap();
        if c.bbox.is_empty() {
            return Ok(b"[]".to_vec());
        }
        let (_, t) = sheet::template_tiles(c.unit, c.bbox, v2(a.num("w").unwrap_or(297.0), a.num("h").unwrap_or(210.0)));
        let t: Vec<String> = t.iter().take(400).map(|b| format!("[{},{},{},{}]", b.min.x, b.min.y, b.max.x, b.max.y)).collect();
        Ok(format!("[{}]", t.join(",")).into_bytes())
    }

    /// Scale the drawing so that it measures `width` millimetres across.
    fn resize(&mut self, a: &Args) -> Answer {
        let c = self.look();
        let now = c.bbox.width() * c.unit;
        let k = a.num("width").unwrap_or(0.0) / now;
        if !(k.is_finite() && (1e-6..=1e6).contains(&k)) {
            return Err("The width has to be more than zero.".into());
        }
        let mut d = self.s.dwg.clone();
        sheet::rescale(&mut d, k);
        self.s.replace(d);
        self.report()
    }

    fn command(&mut self, line: &str) -> Answer {
        self.s.execute(line)?;
        self.report()
    }

    /// The point a click near `x`, `y` means: an end, a middle, a centre, or a place on a line.
    fn snap(&mut self, a: &Args) -> Answer {
        let p = v2(a.num("x").unwrap_or(0.0), a.num("y").unwrap_or(0.0));
        let r = a.num("r").unwrap_or(1.0);
        let c = self.look();
        let mut best: Option<(f64, Vec2, &str, Option<Arc2>)> = None;
        let mut try_at = |q: Vec2, kind: &'static str, handicap: f64, round: Option<Arc2>| {
            let d = q.dist(p);
            if d <= r && best.is_none_or(|b| d + handicap * r < b.0) {
                best = Some((d + handicap * r, q, kind, round));
            }
        };
        for x in c.pieces.iter().map(|x| &x.curve).chain(c.marks.iter().map(|m| &m.0)).chain(&c.notes) {
            let round = if let Curve2::Arc(a) = x { Some(*a) } else { None };
            if let Some(a) = round {
                try_at(a.c, "centre", 0.0, round);
            }
            if !x.bbox().expand(r).contains(p) {
                continue;
            }
            let full = round.is_some_and(|a| a.is_full());
            if !full {
                try_at(x.start(), "end", 0.0, None);
                try_at(x.end(), "end", 0.0, None);
                x.midpoints().iter().for_each(|m| try_at(*m, "middle", 0.1, None));
            }
            let near = x.closest(p).1;
            try_at(near, "on line", 0.8, round);
        }
        Ok(match best {
            Some((_, q, kind, Some(a))) => format!("{{\"x\":{},\"y\":{},\"kind\":\"{kind}\",\"r\":{},\"cx\":{},\"cy\":{}}}", q.x, q.y, a.r, a.c.x, a.c.y),
            Some((_, q, kind, None)) => format!("{{\"x\":{},\"y\":{},\"kind\":\"{kind}\",\"r\":0}}", q.x, q.y),
            None => "null".into(),
        }
        .into_bytes())
    }

    /// The path under a click: what it is, and its shape to highlight.
    fn pick(&mut self, a: &Args) -> Answer {
        let p = v2(a.num("x").unwrap_or(0.0), a.num("y").unwrap_or(0.0));
        let r = a.num("r").unwrap_or(1.0);
        self.look();
        let c = self.check.as_ref().unwrap();
        let mut best = (r, usize::MAX);
        for (i, x) in c.pieces.iter().enumerate() {
            if x.curve.bbox().expand(best.0).contains(p) {
                let d = x.curve.dist(p);
                if d <= best.0 {
                    best = (d, i);
                }
            }
        }
        self.picked.clear();
        let hit = best.1;
        if hit == usize::MAX {
            return Ok(Vec::new());
        }
        let of_loop = c.loops.iter().find(|l| l.run.iter().any(|x| x.0 == hit) && l.run.iter().all(|x| x.0 < c.pieces.len()));
        let of_path = c.paths.iter().find(|q| q.run.iter().any(|x| x.0 == hit));
        let run: Vec<usize> = match (of_loop, of_path) {
            (Some(l), _) => l.run.iter().map(|x| x.0).collect(),
            (_, Some(q)) => q.run.iter().map(|x| x.0).collect(),
            _ => vec![hit],
        };
        let len: f64 = run.iter().map(|&i| c.pieces[i].len).sum();
        let k = c.unit;
        let bb = run.iter().fold(Bbox2::EMPTY, |b, &i| b.union(&c.pieces[i].curve.bbox()));
        let one = match &c.pieces[hit].curve {
            Curve2::Line(l) => format!("{{\"kind\":\"line\",\"length\":{}}}", l.len() * k),
            Curve2::Arc(a) => format!("{{\"kind\":\"{}\",\"length\":{},\"radius\":{}}}", if a.is_full() { "circle" } else { "arc" }, a.len() * k, a.r * k),
            Curve2::Ellipse(e) => format!("{{\"kind\":\"ellipse\",\"length\":{},\"width\":{},\"height\":{}}}", e.len() * k, 2.0 * e.a() * k, 2.0 * e.b() * k),
            x => format!("{{\"kind\":\"spline\",\"length\":{}}}", x.len() * k),
        };
        let closed = of_loop.is_some() && of_path.is_none_or(|q| q.closed || !q.loose);
        let round = of_loop.and_then(|l| l.circle).map_or("null".into(), |x| format!("{}", 2.0 * x.1 * k));
        let json = format!(
            "{{\"piece\":{one},\"pieces\":{},\"length\":{},\"closed\":{closed},\"hole\":{},\"diameter\":{round},\"area\":{},\"width\":{},\"height\":{},\"layer\":{}}}",
            run.len(),
            len * k,
            of_loop.is_some_and(|l| l.depth % 2 == 1),
            if closed { of_loop.map_or(0.0, |l| l.area) * k * k } else { 0.0 },
            bb.width() * k,
            bb.height() * k,
            quote(&c.layers[c.pieces[hit].layer].name),
        );
        let mut s = Stream::new(c.bbox.center(), c.bbox.diag() * 1e-5);
        s.group(Group::Outline);
        run.iter().for_each(|&i| s.curve(&c.pieces[i].curve));
        self.picked = run;
        // The description, a zero byte, padding to a whole number of words, then the shape.
        let mut out = json.into_bytes();
        out.push(0);
        while out.len() % 8 != 0 {
            out.push(0);
        }
        out.extend(s.bytes());
        Ok(out)
    }

    /// Delete the picked path. Entities that hold more than the path are taken apart first.
    fn erase(&mut self) -> Answer {
        if self.picked.is_empty() {
            return Err("Nothing is picked.".into());
        }
        self.look();
        let c = self.check.as_ref().unwrap();
        let handles: Vec<Handle> = self.picked.iter().map(|&i| c.pieces[i].handle).collect();
        let whole = c.pieces.iter().enumerate().all(|(i, p)| self.picked.contains(&i) || !handles.contains(&p.handle));
        let mut d = self.s.dwg.clone();
        if whole {
            d.entities.retain(|e| !handles.contains(&e.handle));
        } else {
            let mut rest = c.clone();
            rest.leave_out(&self.picked);
            d = repair(&self.s.dwg, &rest, &self.opts, &Repair { gaps: 0.0, doubles: false, specks: false, rounds: false, frame: false, ..Repair::default() });
            if !c.unit_stated {
                d.header.insunits = self.s.dwg.header.insunits;
            }
        }
        self.s.replace(d);
        self.report()
    }

    /// Add a dimension: `x1 y1 x2 y2` what it measures, `x3 y3` where it goes; or `r` for a circle
    /// round `x1 y1`.
    fn dimension(&mut self, a: &Args) -> Answer {
        let n = |k: &str| a.num(k).ok_or("a point is missing".to_string());
        let c = self.look();
        let size = c.bbox.diag().max(1e-9);
        let (p1, p3) = (v2(n("x1")?, n("y1")?), v2(n("x3")?, n("y3")?));
        let mut dim = if let Some(r) = a.num("r").filter(|r| *r > 0.0) {
            Dimension::diameter(p1, r, (p3 - p1).angle())
        } else {
            let p2 = v2(n("x2")?, n("y2")?);
            // Across, up, or along: whichever side of the two points the dimension is put on.
            let b = Bbox2::from_points([p1, p2]);
            let (ox, oy) = ((p3.x - b.max.x).max(b.min.x - p3.x), (p3.y - b.max.y).max(b.min.y - p3.y));
            let flat = (p1.y - p2.y).abs() < 1e-9 * size;
            let upright = (p1.x - p2.x).abs() < 1e-9 * size;
            if flat || !upright && oy > 0.0 && oy >= ox {
                Dimension::linear(p1, p2, p3, 0.0)
            } else if upright || ox > 0.0 {
                Dimension::linear(p1, p2, p3, std::f64::consts::FRAC_PI_2)
            } else {
                Dimension::aligned(p1, p2, p3)
            }
        };
        let inch = self.inch;
        let unit = self.look().unit;
        dim.style = sheet::OWN_STYLE.into();
        let mut d = self.s.dwg.clone();
        if d.layer(sheet::DIM_LAYER).is_none() {
            d.layers.push(Layer { color: Color::Aci(5), lineweight: 18, ..Layer::new(sheet::DIM_LAYER) });
        }
        if !d.dim_styles.iter().any(|s| s.name == sheet::OWN_STYLE) {
            // Shown in the unit the page shows, whatever the file is drawn in.
            let show = if inch { 25.4 } else { 1.0 };
            d.dim_styles.push(DimStyle { name: sheet::OWN_STYLE.into(), dimscale: size / 220.0, dimdec: if inch { 3 } else { 2 }, dimlfac: unit / show, ..DimStyle::standard() });
        }
        d.add_raw(Entity::with_props(EntityKind::Dimension(Box::new(dim)), Props { layer: sheet::DIM_LAYER.into(), ..Props::default() }));
        self.s.replace(d);
        self.report()
    }
}
