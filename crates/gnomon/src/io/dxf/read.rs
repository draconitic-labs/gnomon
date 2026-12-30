//! DXF reader: R12 through R2018 ASCII and binary files.

use super::tags::{DxfError, Tag, not_dxf, tokenize_mending, unescape_unicode};
use crate::geom::*;
use crate::math::*;
use crate::model::*;
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::TAU;

/// What the reader could not represent.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ReadReport {
    pub version: String,
    /// Entity types skipped, with counts.
    pub skipped: BTreeMap<String, usize>,
    pub entities: usize,
    /// Damaged places that were read past: line number and what was there.
    pub mended: Vec<(usize, String)>,
}

/// One entity or object record: its type and its tags (without the leading 0 group).
struct Rec<'a> {
    kind: &'a str,
    tags: &'a [Tag],
}

impl<'a> Rec<'a> {
    fn get(&self, code: i32) -> Option<&'a Tag> {
        self.tags.iter().find(|t| t.code == code)
    }
    fn f(&self, code: i32, d: f64) -> f64 {
        self.get(code).map(|t| t.f()).unwrap_or(d)
    }
    fn i(&self, code: i32, d: i64) -> i64 {
        self.get(code).map(|t| t.i()).unwrap_or(d)
    }
    fn s(&self, code: i32) -> &'a str {
        self.get(code).map(|t| t.s()).unwrap_or("")
    }
    fn p3(&self, code: i32) -> Vec3 {
        v3(self.f(code, 0.0), self.f(code + 10, 0.0), self.f(code + 20, 0.0))
    }
    fn p2(&self, code: i32) -> Vec2 {
        v2(self.f(code, 0.0), self.f(code + 10, 0.0))
    }
    fn has(&self, code: i32) -> bool {
        self.get(code).is_some()
    }
    /// Tags after the given subclass marker (100), up to the next marker.
    fn subclass(&self, name: &str) -> Rec<'a> {
        let Some(i) = self.tags.iter().position(|t| t.code == 100 && t.value == name) else { return Rec { kind: self.kind, tags: &[] } };
        let rest = &self.tags[i + 1..];
        let end = rest.iter().position(|t| t.code == 100).unwrap_or(rest.len());
        Rec { kind: self.kind, tags: &rest[..end] }
    }
    /// Extrusion direction → OCS-to-WCS transform, when it is not the world Z axis.
    fn ocs(&self) -> Option<Xform3> {
        let n = v3(self.f(210, 0.0), self.f(220, 0.0), self.f(230, 1.0));
        if n.len() < 1e-12 || (n.norm() - Vec3::Z).len() < 1e-12 { None } else { Some(ocs_to_wcs(n)) }
    }
}

/// Split tags into records at each group 0.
fn records(tags: &[Tag]) -> Vec<Rec<'_>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < tags.len() {
        if tags[i].code != 0 {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut j = start;
        while j < tags.len() && tags[j].code != 0 {
            j += 1;
        }
        out.push(Rec { kind: tags[i].value.as_str(), tags: &tags[start..j] });
        i = j;
    }
    out
}

struct Ctx {
    layer_handles: HashMap<u64, String>,
    style_handles: HashMap<u64, String>,
    block_record_names: HashMap<u64, String>,
    report: ReadReport,
}

/// Read a DXF file.
pub fn read(bytes: &[u8]) -> Result<Drawing, DxfError> {
    read_with_report(bytes).map(|(d, _)| d)
}

pub fn read_with_report(bytes: &[u8]) -> Result<(Drawing, ReadReport), DxfError> {
    let mut mended = Vec::new();
    if let Some(what) = not_dxf(bytes) {
        return Err(DxfError { msg: what.into(), at: 1 });
    }
    let mut tags = tokenize_mending(bytes, &mut mended)?;
    for t in tags.iter_mut() {
        if t.value.contains("\\U+") || t.value.contains("\\u+") {
            t.value = unescape_unicode(&t.value);
        }
    }
    // Sections.
    let mut sections: HashMap<String, &[Tag]> = HashMap::new();
    let mut i = 0;
    while i < tags.len() {
        if tags[i].code == 0 && tags[i].value == "SECTION" {
            let name = tags.get(i + 1).filter(|t| t.code == 2).map(|t| t.value.clone()).ok_or(DxfError { msg: "section without a name".into(), at: tags[i].at })?;
            let start = i + 2;
            let mut j = start;
            while j < tags.len() && !(tags[j].code == 0 && tags[j].value == "ENDSEC") {
                j += 1;
            }
            sections.insert(name, &tags[start..j]);
            i = j + 1;
        } else if tags[i].code == 0 && tags[i].value == "EOF" {
            break;
        } else {
            i += 1;
        }
    }
    if sections.is_empty() {
        // A bare list of entities, as some scripts write, is read as the ENTITIES section.
        if !tags.iter().any(|t| t.code == 0 && matches!(t.value.as_str(), "LINE" | "ARC" | "CIRCLE" | "LWPOLYLINE" | "POLYLINE" | "SPLINE" | "ELLIPSE")) {
            return Err(DxfError { msg: "no sections: not a DXF file".into(), at: 1 });
        }
        mended.push((1, "no ENTITIES section".into()));
        sections.insert("ENTITIES".into(), &tags);
    }
    let mut d = Drawing::new();
    // A file that names no units has none.
    d.header.insunits = 0;
    let mut ctx = Ctx { layer_handles: HashMap::new(), style_handles: HashMap::new(), block_record_names: HashMap::new(), report: ReadReport { mended, ..ReadReport::default() } };
    let mut max_handle = 0u64;
    if let Some(h) = sections.get("HEADER") {
        read_header(h, &mut d, &mut ctx.report, &mut max_handle);
    }
    if let Some(t) = sections.get("TABLES") {
        read_tables(t, &mut d, &mut ctx);
    }
    // Layout objects: name, paper-space block record, sheet size.
    struct LayoutInfo {
        name: String,
        block_record: u64,
        paper: Vec2,
        unit: f64,
        order: i64,
    }
    let mut layout_infos: Vec<LayoutInfo> = Vec::new();
    if let Some(o) = sections.get("OBJECTS") {
        for r in records(o) {
            if r.kind == "LAYOUT" {
                let ps = r.subclass("AcDbPlotSettings");
                let lay = r.subclass("AcDbLayout");
                // The sheet size is in millimetres whatever the plot units; the limits are in layout units.
                let unit = if ps.i(72, 1) == 0 { 25.4 } else { 1.0 };
                let mut paper = v2(ps.f(44, 0.0), ps.f(45, 0.0));
                if matches!(ps.i(73, 0), 1 | 3) {
                    paper = v2(paper.y, paper.x);
                }
                let lim = lay.p2(11) - lay.p2(10);
                if (paper.x <= 0.0 || paper.y <= 0.0) && lim.x > 0.0 && lim.y > 0.0 {
                    paper = lim * unit;
                }
                layout_infos.push(LayoutInfo { name: lay.s(1).to_string(), block_record: lay.get(330).map(|t| t.handle()).unwrap_or(0), paper, unit, order: lay.i(71, 0) });
            }
        }
    }
    layout_infos.retain(|l| !l.name.eq_ignore_ascii_case("Model"));
    layout_infos.sort_by_key(|l| l.order);
    // Blocks.
    let mut paper_blocks: HashMap<String, Vec<Entity>> = HashMap::new();
    if let Some(b) = sections.get("BLOCKS") {
        let recs = records(b);
        let mut k = 0;
        while k < recs.len() {
            if recs[k].kind != "BLOCK" {
                k += 1;
                continue;
            }
            let head = &recs[k];
            let name = head.s(2).to_string();
            let base = head.p3(10);
            let flags = head.i(70, 0);
            let handle = head.get(5).map(|t| t.handle()).unwrap_or(0);
            let mut end = k + 1;
            while end < recs.len() && recs[end].kind != "ENDBLK" {
                end += 1;
            }
            let ents = parse_entities(&recs[k + 1..end.min(recs.len())], &mut ctx, &mut max_handle);
            let lname = name.to_ascii_lowercase();
            if lname == "*model_space" || lname == "$model_space" {
                // Model space lives in the ENTITIES section.
            } else if lname.starts_with("*paper_space") || lname.starts_with("$paper_space") {
                paper_blocks.insert(lname, ents);
            } else {
                d.blocks.push(Block { name: name.clone(), base, entities: ents, description: String::new(), handle, anonymous: flags & 1 != 0 || name.starts_with('*') });
            }
            k = end + 1;
        }
    }
    // Entities.
    let mut paper_entities: Vec<(Entity, u64)> = Vec::new();
    if let Some(e) = sections.get("ENTITIES") {
        let recs = records(e);
        // Paper-space flags and owners are read per record before grouping.
        let ents = parse_entities_tagged(&recs, &mut ctx, &mut max_handle);
        for (ent, paper, owner) in ents {
            if paper {
                paper_entities.push((ent, owner));
            } else {
                d.entities.push(ent);
            }
        }
    }
    // Assemble layouts.
    let mut layouts: Vec<Layout> = Vec::new();
    if layout_infos.is_empty() && (!paper_entities.is_empty() || paper_blocks.contains_key("$paper_space")) {
        layout_infos.push(LayoutInfo { name: "Layout1".into(), block_record: 0, paper: d.header.limmax - d.header.limmin, unit: 1.0, order: 1 });
    }
    for li in &layout_infos {
        let bname = ctx.block_record_names.get(&li.block_record).map(|s| s.to_ascii_lowercase()).unwrap_or_else(|| "*paper_space".into());
        let mut lay = Layout::new(&li.name, li.paper.x.max(1.0), li.paper.y.max(1.0));
        lay.unit = li.unit;
        lay.handle = 0;
        let mut ents: Vec<Entity> = paper_blocks.remove(&bname).unwrap_or_default();
        if bname == "*paper_space" || layout_infos.len() == 1 {
            ents.extend(paper_entities.drain(..).map(|(e, _)| e));
        }
        for e in ents {
            match e.kind {
                EntityKind::Viewport(v) => {
                    // Viewport 1 is the sheet itself.
                    if v.id != 1 && v.view_height > 0.0 && v.width > 0.0 {
                        lay.viewports.push(Viewport {
                            center: v.center,
                            width: v.width,
                            height: v.height,
                            view_center: v.view_center,
                            view_height: v.view_height,
                            frozen_layers: Vec::new(),
                            locked: false,
                        });
                    }
                }
                _ => lay.entities.push(e),
            }
        }
        layouts.push(lay);
    }
    if !layouts.is_empty() {
        d.layouts = layouts;
    }
    // Every referenced layer exists.
    let mut names: Vec<String> = Vec::new();
    for e in d.entities.iter().chain(d.blocks.iter().flat_map(|b| b.entities.iter())).chain(d.layouts.iter().flat_map(|l| l.entities.iter())) {
        names.push(e.props.layer.clone());
    }
    for n in names {
        if d.layer(&n).is_none() {
            d.layers.push(Layer::new(&n));
        }
    }
    if d.layer("0").is_none() {
        d.layers.insert(0, Layer::new("0"));
    }
    d.next_handle = d.next_handle.max(max_handle + 1);
    ctx.report.entities = d.entities.len();
    Ok((d, ctx.report))
}

fn read_header(tags: &[Tag], d: &mut Drawing, report: &mut ReadReport, max_handle: &mut u64) {
    let mut i = 0;
    while i < tags.len() {
        if tags[i].code != 9 {
            i += 1;
            continue;
        }
        let name = tags[i].value.as_str();
        let start = i + 1;
        let mut j = start;
        while j < tags.len() && tags[j].code != 9 {
            j += 1;
        }
        let r = Rec { kind: name, tags: &tags[start..j] };
        let h = &mut d.header;
        match name {
            "$ACADVER" => report.version = r.s(1).to_string(),
            "$CLAYER" => h.clayer = r.s(8).to_string(),
            "$CECOLOR" => h.cecolor = Color::from_aci_code(r.i(62, 256) as i16),
            "$CELTYPE" => h.celtype = r.s(6).to_string(),
            "$CELWEIGHT" => h.celweight = r.i(370, -1) as i16,
            "$LTSCALE" => h.ltscale = r.f(40, 1.0),
            "$INSUNITS" => h.insunits = r.i(70, 0) as i16,
            "$MEASUREMENT" => h.measurement = r.i(70, 1) as i16,
            "$LUNITS" => h.lunits = r.i(70, 2) as u8,
            "$LUPREC" => h.luprec = r.i(70, 4) as u8,
            "$AUNITS" => h.aunits = r.i(70, 0) as u8,
            "$AUPREC" => h.auprec = r.i(70, 0) as u8,
            "$TEXTSIZE" => h.textsize = r.f(40, 2.5),
            "$TEXTSTYLE" => h.textstyle = r.s(7).to_string(),
            "$DIMSTYLE" => h.dimstyle = r.s(2).to_string(),
            "$FILLETRAD" => h.filletrad = r.f(40, 0.0),
            "$CHAMFERA" => h.chamfera = r.f(40, 0.0),
            "$CHAMFERB" => h.chamferb = r.f(40, 0.0),
            "$PDMODE" => h.pdmode = r.i(70, 0) as i16,
            "$PDSIZE" => h.pdsize = r.f(40, 0.0),
            "$INSBASE" => h.insbase = r.p3(10),
            "$LIMMIN" => h.limmin = r.p2(10),
            "$LIMMAX" => h.limmax = r.p2(10),
            "$MIRRTEXT" => h.mirrtext = r.i(70, 0) != 0,
            "$HANDSEED" => *max_handle = (*max_handle).max(r.get(5).map(|t| t.handle()).unwrap_or(0).saturating_sub(1)),
            _ => {}
        }
        i = j;
    }
}

fn read_tables(tags: &[Tag], d: &mut Drawing, ctx: &mut Ctx) {
    let recs = records(tags);
    let mut layers = Vec::new();
    let mut ltypes = Vec::new();
    let mut styles = Vec::new();
    let mut dimstyles = Vec::new();
    // Block record names first: dimension styles refer to arrow blocks by handle.
    for r in &recs {
        if r.kind == "BLOCK_RECORD" {
            ctx.block_record_names.insert(r.get(5).map(|t| t.handle()).unwrap_or(0), r.s(2).to_string());
        }
    }
    for r in &recs {
        match r.kind {
            "LAYER" => {
                let code = r.i(62, 7);
                let mut color = Color::from_aci_code(code.unsigned_abs() as i16);
                if let Some(tc) = r.get(420) {
                    color = Color::from_true_color(tc.i() as i32);
                }
                let flags = r.i(70, 0);
                let name = r.s(2).to_string();
                ctx.layer_handles.insert(r.get(5).map(|t| t.handle()).unwrap_or(0), name.clone());
                layers.push(Layer {
                    name,
                    color,
                    linetype: if r.has(6) { r.s(6).to_string() } else { "Continuous".into() },
                    lineweight: r.i(370, -3) as i16,
                    on: code >= 0,
                    frozen: flags & 1 != 0,
                    locked: flags & 4 != 0,
                    plot: r.i(290, 1) != 0,
                });
            }
            "LTYPE" => {
                let pattern: Vec<f64> = r.tags.iter().filter(|t| t.code == 49).map(|t| t.f()).collect();
                ltypes.push(Linetype { name: r.s(2).to_string(), description: r.s(3).to_string(), pattern });
            }
            "STYLE" => {
                ctx.style_handles.insert(r.get(5).map(|t| t.handle()).unwrap_or(0), r.s(2).to_string());
                if r.i(70, 0) & 1 == 0 && !r.s(2).is_empty() {
                    styles.push(TextStyle { name: r.s(2).to_string(), height: r.f(40, 0.0), width_factor: r.f(41, 1.0), oblique: r.f(50, 0.0).to_radians(), font: r.s(3).to_string() });
                }
            }
            "DIMSTYLE" => {
                let mut s = DimStyle::standard();
                s.name = r.s(2).to_string();
                s.dimscale = r.f(40, s.dimscale);
                s.dimasz = r.f(41, s.dimasz);
                s.dimexo = r.f(42, s.dimexo);
                s.dimexe = r.f(44, s.dimexe);
                s.dimtxt = r.f(140, s.dimtxt);
                s.dimgap = r.f(147, s.dimgap);
                s.dimcen = r.f(141, s.dimcen);
                s.dimtsz = r.f(142, s.dimtsz);
                s.dimtad = r.i(77, s.dimtad as i64) != 0;
                s.dimtih = r.i(73, s.dimtih as i64) != 0;
                s.dimtoh = r.i(74, s.dimtoh as i64) != 0;
                s.dimdec = r.i(271, s.dimdec as i64) as u8;
                s.dimlunit = r.i(277, s.dimlunit as i64) as u8;
                if let Some(t) = r.get(278) {
                    s.dimdsep = char::from_u32(t.i() as u32).filter(|c| *c != '\0').unwrap_or('.');
                }
                s.dimzin = r.i(78, s.dimzin as i64) as u8;
                s.dimpost = r.s(3).to_string();
                s.dimlfac = r.f(144, s.dimlfac);
                s.dimrnd = r.f(45, s.dimrnd);
                s.dimaunit = r.i(275, s.dimaunit as i64) as u8;
                s.dimadec = r.i(179, s.dimadec as i64) as u8;
                s.dimclrd = Color::from_aci_code(r.i(176, 0) as i16);
                s.dimclre = Color::from_aci_code(r.i(177, 0) as i16);
                s.dimclrt = Color::from_aci_code(r.i(178, 0) as i16);
                if let Some(h) = r.get(342) {
                    if let Some(n) = ctx.block_record_names.get(&h.handle()) {
                        s.dimblk = Arrow::from_dxf_name(n);
                    }
                } else if r.has(5) && !r.s(5).is_empty() {
                    s.dimblk = Arrow::from_dxf_name(r.s(5));
                }
                if let Some(h) = r.get(340)
                    && let Some(n) = ctx.style_handles.get(&h.handle())
                {
                    s.dimtxsty = n.clone();
                }
                dimstyles.push(s);
            }
            _ => {}
        }
    }
    if !layers.is_empty() {
        d.layers = layers;
    }
    if !ltypes.is_empty() {
        // Keep the standard definitions for any the file does not define.
        for lt in tables::standard_linetypes() {
            if !ltypes.iter().any(|l: &Linetype| l.name.eq_ignore_ascii_case(&lt.name)) {
                ltypes.push(lt);
            }
        }
        d.linetypes = ltypes;
    }
    if !styles.is_empty() {
        d.text_styles = styles;
    }
    if !dimstyles.is_empty() {
        d.dim_styles = dimstyles;
    }
}

fn props(r: &Rec) -> Props {
    let mut color = Color::from_aci_code(r.i(62, 256) as i16);
    if let Some(tc) = r.get(420) {
        color = Color::from_true_color(tc.i() as i32);
    }
    Props {
        layer: if r.has(8) { r.s(8).to_string() } else { "0".into() },
        color,
        linetype: if r.has(6) { r.s(6).to_string() } else { "ByLayer".into() },
        lineweight: r.i(370, -1) as i16,
        ltscale: r.f(48, 1.0),
        invisible: r.i(60, 0) != 0,
    }
}

fn parse_entities(recs: &[Rec], ctx: &mut Ctx, max_handle: &mut u64) -> Vec<Entity> {
    parse_entities_tagged(recs, ctx, max_handle).into_iter().map(|(e, _, _)| e).collect()
}

/// Parse a run of entity records; returns each entity with its paper-space flag and owner handle.
fn parse_entities_tagged(recs: &[Rec], ctx: &mut Ctx, max_handle: &mut u64) -> Vec<(Entity, bool, u64)> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < recs.len() {
        let r = &recs[k];
        k += 1;
        let handle = r.get(5).map(|t| t.handle()).unwrap_or(0);
        *max_handle = (*max_handle).max(handle);
        let paper = r.i(67, 0) == 1;
        let owner = r.get(330).map(|t| t.handle()).unwrap_or(0);
        let p = props(r);
        // Records that own following sub-records.
        let kind = match r.kind {
            "POLYLINE" => {
                let mut verts = Vec::new();
                while k < recs.len() && recs[k].kind == "VERTEX" {
                    verts.push(&recs[k]);
                    k += 1;
                }
                if k < recs.len() && recs[k].kind == "SEQEND" {
                    k += 1;
                }
                parse_polyline(r, &verts)
            }
            "INSERT" => {
                let mut attribs = Vec::new();
                if r.i(66, 0) == 1 {
                    while k < recs.len() && recs[k].kind == "ATTRIB" {
                        attribs.push(&recs[k]);
                        k += 1;
                    }
                    if k < recs.len() && recs[k].kind == "SEQEND" {
                        k += 1;
                    }
                }
                parse_insert(r, &attribs)
            }
            "VERTEX" | "SEQEND" | "ATTRIB" => None,
            _ => parse_simple(r, ctx),
        };
        match kind {
            Some(kind) => out.push((Entity { handle, props: p, kind }, paper, owner)),
            None => {
                if !matches!(r.kind, "VERTEX" | "SEQEND" | "ATTRIB") {
                    *ctx.report.skipped.entry(r.kind.to_string()).or_insert(0) += 1;
                }
            }
        }
    }
    out
}

fn in_ocs(r: &Rec, k: EntityKind) -> EntityKind {
    match r.ocs() {
        Some(x) => k.transform3(&x),
        None => k,
    }
}

fn text_from(r: &Rec) -> Text {
    let mut t = Text::new(r.p2(10), r.f(40, 1.0), r.s(1));
    t.rotation = r.f(50, 0.0).to_radians();
    t.width_factor = r.f(41, 1.0);
    t.oblique = r.f(51, 0.0).to_radians();
    t.style = if r.has(7) { r.s(7).to_string() } else { "Standard".into() };
    let g = r.i(71, 0);
    t.backward = g & 2 != 0;
    t.upside_down = g & 4 != 0;
    t.halign = HAlign::from_code(r.i(72, 0) as i32);
    // Vertical alignment is 73 for TEXT and 74 for ATTRIB/ATTDEF.
    let vcode = if matches!(r.kind, "ATTRIB" | "ATTDEF") { 74 } else { 73 };
    t.valign = VAlign::from_code(r.i(vcode, 0) as i32);
    t.align_pt = if r.has(11) && !t.is_left_baseline() { r.p2(11) } else { t.at };
    t
}

fn parse_simple(r: &Rec, ctx: &mut Ctx) -> Option<EntityKind> {
    Some(match r.kind {
        "LINE" => EntityKind::Line { a: r.p3(10), b: r.p3(11) },
        "POINT" => EntityKind::Point { p: r.p3(10), angle: r.f(50, 0.0).to_radians() },
        "CIRCLE" => in_ocs(r, EntityKind::Circle { c: r.p3(10), r: r.f(40, 0.0).abs() }),
        "ARC" => in_ocs(r, EntityKind::Arc { c: r.p3(10), r: r.f(40, 0.0).abs(), start: r.f(50, 0.0).to_radians(), end: r.f(51, 360.0).to_radians() }),
        "ELLIPSE" => {
            let n = v3(r.f(210, 0.0), r.f(220, 0.0), r.f(230, 1.0));
            let (mut s, mut e) = (r.f(41, 0.0), r.f(42, TAU));
            let major = r.p2(11);
            if n.z < 0.0 {
                // Parameters run clockwise seen from +Z: mirror them.
                (s, e) = (-e, -s);
            }
            let mut sweep = e - s;
            while sweep <= 1e-12 {
                sweep += TAU;
            }
            if sweep > TAU {
                sweep = TAU;
            }
            EntityKind::Ellipse(Ellipse2 { c: r.p2(10), major, ratio: r.f(40, 1.0), e0: s, sweep })
        }
        "LWPOLYLINE" => {
            let mut pl = Polyline2::new(r.i(70, 0) & 1 != 0);
            let mut width = r.f(43, 0.0);
            for (idx, t) in r.tags.iter().enumerate() {
                match t.code {
                    10 => {
                        let y = r.tags[idx + 1..].iter().find(|u| u.code == 20).map(|u| u.f()).unwrap_or(0.0);
                        pl.push(v2(t.f(), y), 0.0);
                    }
                    42 => {
                        if let Some(v) = pl.verts.last_mut() {
                            v.bulge = t.f();
                        }
                    }
                    40 | 41 if width == 0.0 && t.f() > 0.0 => width = t.f(),
                    _ => {}
                }
            }
            in_ocs(r, EntityKind::Polyline { pl, width, elevation: r.f(38, 0.0) })
        }
        "SPLINE" => {
            let flags = r.i(70, 0);
            let degree = r.i(71, 3).max(1) as usize;
            let knots: Vec<f64> = r.tags.iter().filter(|t| t.code == 40).map(|t| t.f()).collect();
            let weights: Vec<f64> = r.tags.iter().filter(|t| t.code == 41).map(|t| t.f()).collect();
            let pts = |code: i32| -> Vec<Vec2> {
                let mut v = Vec::new();
                for (idx, t) in r.tags.iter().enumerate() {
                    if t.code == code {
                        let y = r.tags[idx + 1..].iter().find(|u| u.code == code + 10).map(|u| u.f()).unwrap_or(0.0);
                        v.push(v2(t.f(), y));
                    }
                }
                v
            };
            let ctrl = pts(10);
            let fit = pts(11);
            if ctrl.len() > degree && knots.len() == ctrl.len() + degree + 1 {
                let rational = weights.len() == ctrl.len() && weights.iter().any(|w| (w - 1.0).abs() > 1e-15);
                EntityKind::Spline(Nurbs2 { degree, knots, ctrl, weights: if rational { weights } else { Vec::new() }, fit_points: fit })
            } else if fit.len() >= 2 {
                let st = r.has(12).then(|| r.p2(12));
                let et = r.has(13).then(|| r.p2(13));
                // CAD applications build fit-point splines as cubics regardless of the stored degree.
                let _ = flags;
                EntityKind::Spline(Nurbs2::interpolate_cad(&fit, st, et)?)
            } else {
                return None;
            }
        }
        "TEXT" => in_ocs(r, EntityKind::Text(text_from(r))),
        "ATTDEF" => {
            let flags = r.i(70, 0);
            let a = AttDef { tag: r.s(2).to_string(), prompt: r.s(3).to_string(), text: text_from(r), invisible: flags & 1 != 0, constant: flags & 2 != 0 };
            in_ocs(r, EntityKind::AttDef(Box::new(a)))
        }
        "MTEXT" => {
            let mut value = String::new();
            for t in r.tags.iter().filter(|t| t.code == 3) {
                value.push_str(&t.value);
            }
            value.push_str(r.s(1));
            let rotation = if r.has(11) { r.p2(11).angle() } else { r.f(50, 0.0).to_radians() };
            EntityKind::MText(MText {
                at: r.p2(10),
                height: r.f(40, 1.0),
                width: r.f(41, 0.0),
                attach: r.i(71, 1).clamp(1, 9) as u8,
                rotation,
                value,
                style: if r.has(7) { r.s(7).to_string() } else { "Standard".into() },
                line_spacing: r.f(44, 1.0),
            })
        }
        "DIMENSION" => {
            let t = r.i(70, 0);
            let kind = match t & 7 {
                0 => DimKind::Linear { rotation: r.f(50, 0.0).to_radians() },
                1 => DimKind::Aligned,
                2 => DimKind::Angular,
                3 => DimKind::Diameter,
                4 => DimKind::Radius,
                5 => DimKind::Angular3p,
                _ => DimKind::Ordinate { x: t & 64 != 0 },
            };
            let mut dm = Dimension::new(kind);
            dm.style = if r.has(3) { r.s(3).to_string() } else { "Standard".into() };
            dm.def = r.p2(10);
            dm.text_mid = r.p2(11);
            dm.text_user = t & 128 != 0;
            dm.p13 = r.p2(13);
            dm.p14 = r.p2(14);
            dm.p15 = r.p2(15);
            dm.p16 = r.p2(16);
            dm.text = r.s(1).to_string();
            dm.text_rotation = r.f(53, 0.0).to_radians();
            dm.block = r.s(2).to_string();
            EntityKind::Dimension(Box::new(dm))
        }
        "LEADER" => {
            let mut pts = Vec::new();
            for (idx, t) in r.tags.iter().enumerate() {
                if t.code == 10 {
                    let y = r.tags[idx + 1..].iter().find(|u| u.code == 20).map(|u| u.f()).unwrap_or(0.0);
                    pts.push(v2(t.f(), y));
                }
            }
            EntityKind::Leader(Leader { pts, arrow: r.i(71, 1) != 0, style: if r.has(3) { r.s(3).to_string() } else { "Standard".into() } })
        }
        "HATCH" => in_ocs(r, EntityKind::Hatch(Box::new(parse_hatch(r)?))),
        "SOLID" | "TRACE" => in_ocs(r, EntityKind::Solid2d { pts: [r.p2(10), r.p2(11), r.p2(12), if r.has(13) { r.p2(13) } else { r.p2(12) }] }),
        "3DSOLID" | "BODY" => {
            // ACIS SAT, enciphered, in group 1 lines continued by group 3 (R2000–R2010).
            // R2013 and later keep binary SAB in another section; those solids are skipped.
            let mut lines: Vec<String> = Vec::new();
            for t in r.tags.iter() {
                match t.code {
                    1 => lines.push(t.value.clone()),
                    3 if !lines.is_empty() => lines.last_mut().unwrap().push_str(&t.value),
                    _ => {}
                }
            }
            if lines.is_empty() {
                return None;
            }
            let text: Vec<String> = lines.iter().map(|l| super::tags::acis_decode(l)).collect();
            match crate::io::acis::read(&text.join("\n")) {
                Ok(solid) => EntityKind::Solid3d(Box::new(solid)),
                Err(_) => return None,
            }
        }
        "3DFACE" => EntityKind::Face3d { pts: [r.p3(10), r.p3(11), r.p3(12), if r.has(13) { r.p3(13) } else { r.p3(12) }] },
        "RAY" => EntityKind::Ray { base: r.p3(10), dir: r.p3(11) },
        "XLINE" => EntityKind::XLine { base: r.p3(10), dir: r.p3(11) },
        "VIEWPORT" => {
            let frozen: Vec<String> = r.tags.iter().filter(|t| t.code == 331).filter_map(|t| ctx.layer_handles.get(&t.handle()).cloned()).collect();
            let _ = frozen;
            EntityKind::Viewport(Box::new(ViewportEnt { center: r.p2(10), width: r.f(40, 0.0), height: r.f(41, 0.0), view_center: r.p2(12), view_height: r.f(45, 0.0), id: r.i(69, 0) as i32 }))
        }
        _ => return None,
    })
}

fn parse_polyline(r: &Rec, verts: &[&Rec]) -> Option<EntityKind> {
    let flags = r.i(70, 0);
    if flags & 64 != 0 {
        // Polyface mesh: position vertices then face records (1-based indices, negative = hidden edge).
        let mut m = Mesh3::default();
        for v in verts {
            let vf = v.i(70, 0);
            if vf & 64 != 0 || (vf & 128 != 0 && v.has(10) && !v.has(71)) {
                m.verts.push(v.p3(10));
            }
        }
        for v in verts {
            let vf = v.i(70, 0);
            if vf & 128 != 0 && vf & 64 == 0 && v.has(71) {
                let idx: Vec<u32> = [71, 72, 73, 74].iter().map(|&c| v.i(c, 0).unsigned_abs() as u32).filter(|&i| i > 0 && (i as usize) <= m.verts.len()).map(|i| i - 1).collect();
                let mut f = idx;
                f.dedup();
                if f.len() > 1 && f[0] == *f.last().unwrap() {
                    f.pop();
                }
                if f.len() >= 3 {
                    m.faces.push(f);
                }
            }
        }
        return Some(EntityKind::Mesh(Box::new(m)));
    }
    if flags & 16 != 0 {
        // Polygon mesh: M × N grid of vertices.
        let (mc, nc) = (r.i(71, 0).max(0) as usize, r.i(72, 0).max(0) as usize);
        let pts: Vec<Vec3> = verts.iter().map(|v| v.p3(10)).collect();
        if mc * nc != pts.len() || mc < 2 || nc < 2 {
            return None;
        }
        let (cm, cn) = (flags & 1 != 0, flags & 32 != 0);
        let mut m = Mesh3 { verts: pts, faces: Vec::new() };
        let im = if cm { mc } else { mc - 1 };
        let jn = if cn { nc } else { nc - 1 };
        for i in 0..im {
            for j in 0..jn {
                let a = (i * nc + j) as u32;
                let b = (i * nc + (j + 1) % nc) as u32;
                let c = (((i + 1) % mc) * nc + (j + 1) % nc) as u32;
                let d = (((i + 1) % mc) * nc + j) as u32;
                m.faces.push(vec![a, b, c, d]);
            }
        }
        return Some(EntityKind::Mesh(Box::new(m)));
    }
    if flags & 8 != 0 {
        let pts: Vec<Vec3> = verts.iter().filter(|v| v.i(70, 0) & 16 == 0).map(|v| v.p3(10)).collect();
        return Some(EntityKind::Polyline3d { pts, closed: flags & 1 != 0 });
    }
    // 2D polyline (skip spline-frame control vertices, flag 16).
    let mut pl = Polyline2::new(flags & 1 != 0);
    let mut width = r.f(40, 0.0);
    for v in verts {
        if v.i(70, 0) & 16 != 0 {
            continue;
        }
        pl.push(v.p2(10), v.f(42, 0.0));
        if width == 0.0 {
            width = v.f(40, 0.0);
        }
    }
    let elevation = r.f(30, 0.0);
    Some(in_ocs(r, EntityKind::Polyline { pl, width, elevation }))
}

fn parse_insert(r: &Rec, attribs: &[&Rec]) -> Option<EntityKind> {
    let mut ins = Insert::new(r.s(2), r.p2(10));
    ins.at = r.p3(10);
    ins.scale = v3(r.f(41, 1.0), r.f(42, 1.0), r.f(43, 1.0));
    ins.rotation = r.f(50, 0.0).to_radians();
    ins.cols = r.i(70, 1).max(1) as u16;
    ins.rows = r.i(71, 1).max(1) as u16;
    ins.col_spacing = r.f(44, 0.0);
    ins.row_spacing = r.f(45, 0.0);
    for a in attribs {
        let mut t = text_from(a);
        if let Some(x) = a.ocs()
            && let EntityKind::Text(tt) = EntityKind::Text(t.clone()).transform3(&x)
        {
            t = tt;
        }
        ins.attribs.push(Attrib { tag: a.s(2).to_string(), text: t, invisible: a.i(70, 0) & 1 != 0 });
    }
    Some(in_ocs(r, EntityKind::Insert(Box::new(ins))))
}

/// Parse a HATCH record sequentially (boundary paths, pattern definition).
fn parse_hatch(r: &Rec) -> Option<Hatch> {
    let t = r.tags;
    let mut i = 0;
    let find = |i: &mut usize, code: i32| -> Option<f64> {
        if *i < t.len() && t[*i].code == code {
            *i += 1;
            Some(t[*i - 1].f())
        } else {
            None
        }
    };
    // Skip to the loop count (91).
    while i < t.len() && t[i].code != 91 {
        i += 1;
    }
    if i >= t.len() {
        return None;
    }
    let nloops = t[i].i().max(0) as usize;
    i += 1;
    let mut loops = Vec::new();
    for _ in 0..nloops {
        while i < t.len() && t[i].code != 92 {
            i += 1;
        }
        if i >= t.len() {
            break;
        }
        let flags = t[i].i();
        i += 1;
        let mut pl = Polyline2::new(true);
        if flags & 2 != 0 {
            let has_bulge = find(&mut i, 72).unwrap_or(0.0) != 0.0;
            let _closed = find(&mut i, 73);
            let n = find(&mut i, 93).unwrap_or(0.0) as usize;
            for _ in 0..n {
                let x = find(&mut i, 10).unwrap_or(0.0);
                let y = find(&mut i, 20).unwrap_or(0.0);
                let b = if has_bulge { find(&mut i, 42).unwrap_or(0.0) } else { 0.0 };
                pl.push(v2(x, y), b);
            }
        } else {
            let ne = find(&mut i, 93).unwrap_or(0.0) as usize;
            let mut segs: Vec<Curve2> = Vec::new();
            for _ in 0..ne {
                while i < t.len() && t[i].code != 72 {
                    i += 1;
                }
                if i >= t.len() {
                    break;
                }
                let et = t[i].i();
                i += 1;
                match et {
                    1 => {
                        let a = v2(find(&mut i, 10).unwrap_or(0.0), find(&mut i, 20).unwrap_or(0.0));
                        let b = v2(find(&mut i, 11).unwrap_or(0.0), find(&mut i, 21).unwrap_or(0.0));
                        segs.push(Curve2::Line(Line2::new(a, b)));
                    }
                    2 => {
                        let c = v2(find(&mut i, 10).unwrap_or(0.0), find(&mut i, 20).unwrap_or(0.0));
                        let rad = find(&mut i, 40).unwrap_or(0.0);
                        let s = find(&mut i, 50).unwrap_or(0.0).to_radians();
                        let e = find(&mut i, 51).unwrap_or(360.0).to_radians();
                        let ccw = find(&mut i, 73).unwrap_or(1.0) != 0.0;
                        let mut sweep = ccw_sweep(s, e);
                        if sweep < 1e-12 {
                            sweep = TAU;
                        }
                        // Clockwise arcs store angles mirrored about the x axis.
                        let arc = if ccw { Arc2 { c, r: rad, a0: s, sweep } } else { Arc2 { c, r: rad, a0: -s, sweep: -sweep } };
                        segs.push(Curve2::Arc(arc));
                    }
                    3 => {
                        let c = v2(find(&mut i, 10).unwrap_or(0.0), find(&mut i, 20).unwrap_or(0.0));
                        let major = v2(find(&mut i, 11).unwrap_or(1.0), find(&mut i, 21).unwrap_or(0.0));
                        let ratio = find(&mut i, 40).unwrap_or(1.0);
                        let s = find(&mut i, 50).unwrap_or(0.0).to_radians();
                        let e = find(&mut i, 51).unwrap_or(360.0).to_radians();
                        let ccw = find(&mut i, 73).unwrap_or(1.0) != 0.0;
                        // Edge angles are geometric angles; clockwise edges store them mirrored.
                        let a2p = |a: f64| (a.sin() / ratio).atan2(a.cos());
                        let (ps, pe) = if ccw { (a2p(s), a2p(e)) } else { (a2p(-e), a2p(-s)) };
                        let mut sweep = ccw_sweep(ps, pe);
                        if sweep < 1e-12 {
                            sweep = TAU;
                        }
                        let el = Curve2::Ellipse(Ellipse2 { c, major, ratio, e0: ps, sweep });
                        segs.push(if ccw { el } else { el.reversed() });
                    }
                    4 => {
                        let degree = find(&mut i, 94).unwrap_or(3.0) as usize;
                        let rational = find(&mut i, 73).unwrap_or(0.0) != 0.0;
                        let _periodic = find(&mut i, 74);
                        let nk = find(&mut i, 95).unwrap_or(0.0) as usize;
                        let nc = find(&mut i, 96).unwrap_or(0.0) as usize;
                        let mut knots = Vec::with_capacity(nk);
                        for _ in 0..nk {
                            knots.push(find(&mut i, 40).unwrap_or(0.0));
                        }
                        let mut ctrl = Vec::with_capacity(nc);
                        let mut weights = Vec::new();
                        for _ in 0..nc {
                            ctrl.push(v2(find(&mut i, 10).unwrap_or(0.0), find(&mut i, 20).unwrap_or(0.0)));
                            if rational && let Some(w) = find(&mut i, 42) {
                                weights.push(w);
                            }
                        }
                        // Optional fit data.
                        if let Some(nf) = find(&mut i, 97) {
                            for _ in 0..nf as usize {
                                find(&mut i, 11);
                                find(&mut i, 21);
                            }
                            for c in [12, 22, 13, 23] {
                                find(&mut i, c);
                            }
                        }
                        if nc > degree && knots.len() == nc + degree + 1 {
                            if weights.len() != nc {
                                weights.clear();
                            }
                            segs.push(Curve2::Spline(Nurbs2 { degree, knots, ctrl, weights, fit_points: Vec::new() }));
                        }
                    }
                    _ => {}
                }
            }
            // Edges should run head to tail; turn round any that are stored reversed.
            let close = |a: Vec2, b: Vec2| a.dist(b) <= 1e-9 * (1.0 + a.len().max(b.len()));
            for k in 0..segs.len() {
                let start = segs[k].at(0.0);
                let end = segs[k].at(segs[k].t_max());
                if k == 0 {
                    if let Some(nx) = segs.get(1) {
                        let (ns, ne) = (nx.at(0.0), nx.at(nx.t_max()));
                        if !close(end, ns) && !close(end, ne) && (close(start, ns) || close(start, ne)) {
                            segs[0] = segs[0].reversed();
                        }
                    }
                    continue;
                }
                let prev_end = segs[k - 1].at(segs[k - 1].t_max());
                if !close(start, prev_end) && close(end, prev_end) {
                    segs[k] = segs[k].reversed();
                }
            }
            // Chain edges into a closed polyline (ellipses and splines flattened finely).
            for s in &segs {
                match s {
                    Curve2::Line(l) => {
                        push_unique(&mut pl, l.a, 0.0);
                    }
                    Curve2::Arc(a) => {
                        push_unique(&mut pl, a.start(), a.bulge());
                        if a.sweep.abs() >= TAU - 1e-9 {
                            // Full circle: two half arcs.
                            let last = pl.verts.len() - 1;
                            pl.verts[last].bulge = (a.sweep / 8.0).tan();
                            pl.push(a.at(0.5), (a.sweep / 8.0).tan());
                        }
                    }
                    other => {
                        let pts = other.flatten(1e-6 * other.bbox().diag().max(1e-9));
                        for p in &pts[..pts.len().saturating_sub(1)] {
                            push_unique(&mut pl, *p, 0.0);
                        }
                    }
                }
            }
        }
        // Source-object references.
        if let Some(ns) = find(&mut i, 97) {
            for _ in 0..ns as usize {
                find(&mut i, 330);
            }
        }
        if pl.verts.len() >= 2 {
            if pl.verts.len() > 2 && pl.verts[0].p.approx_eq(pl.verts.last().unwrap().p, 1e-9) {
                pl.verts.pop();
            }
            loops.push(pl);
        }
    }
    let name = r.s(2).to_string();
    let solid = r.i(70, 0) & 1 != 0;
    let mut h = Hatch::new(loops, if solid { "SOLID" } else { &name }, r.f(41, 1.0), r.f(52, 0.0).to_radians());
    h.pattern = name.to_uppercase();
    h.solid = solid;
    h.elevation = r.f(30, 0.0);
    if !solid {
        // Pattern lines as stored (already scaled and rotated) → definition units.
        let s = if h.scale.abs() > 1e-12 { h.scale } else { 1.0 };
        let rot = Xform2::rotate(-h.angle);
        let mut lines = Vec::new();
        let mut j = t.iter().position(|x| x.code == 78).map(|p| p + 1).unwrap_or(t.len());
        let nl = t.iter().find(|x| x.code == 78).map(|x| x.i()).unwrap_or(0).max(0) as usize;
        for _ in 0..nl {
            let mut g = |code: i32| -> f64 {
                if j < t.len() && t[j].code == code {
                    j += 1;
                    t[j - 1].f()
                } else {
                    0.0
                }
            };
            let ang = g(53);
            let base = v2(g(43), g(44));
            let off = v2(g(45), g(46));
            let nd = g(79) as usize;
            let mut dashes = Vec::with_capacity(nd);
            for _ in 0..nd {
                dashes.push(g(49) / s);
            }
            let line_ang = ang.to_radians() - h.angle;
            // Offset is stored in world axes; the definition gives it in the line's frame.
            let off_def = Xform2::rotate(-(ang.to_radians())).apply_vec(off) / s;
            lines.push(PatternLine { angle: line_ang.to_degrees(), origin: rot.apply_vec(base) / s, delta: off_def, dashes });
        }
        if !lines.is_empty() {
            h.lines = lines;
        }
    }
    Some(h)
}

fn push_unique(pl: &mut Polyline2, p: Vec2, bulge: f64) {
    if let Some(last) = pl.verts.last()
        && last.p.approx_eq(p, 1e-12)
    {
        pl.verts.last_mut().unwrap().bulge = bulge;
        return;
    }
    pl.push(p, bulge);
}
