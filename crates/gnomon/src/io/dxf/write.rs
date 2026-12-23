//! DXF writer: R12 (AC1009) and R2000 / R2007 (AC1015 / AC1021) with handles, owners,
//! block records, layouts and the object dictionary.

use super::tags::Writer;
use crate::geom::*;
use crate::math::*;
use crate::model::color::nearest_aci;
use crate::model::explode;
use crate::model::*;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    R12,
    R2000,
    R2007,
}

impl Version {
    pub fn acadver(self) -> &'static str {
        match self {
            Version::R12 => "AC1009",
            Version::R2000 => "AC1015",
            Version::R2007 => "AC1021",
        }
    }
    pub fn parse(s: &str) -> Option<Version> {
        match s.to_ascii_uppercase().as_str() {
            "R12" | "AC1009" => Some(Version::R12),
            "R2000" | "AC1015" => Some(Version::R2000),
            "R2007" | "AC1021" => Some(Version::R2007),
            _ => None,
        }
    }
    fn modern(self) -> bool {
        self != Version::R12
    }
}

struct Handles {
    next: u64,
    used: HashSet<u64>,
}

impl Handles {
    fn new(&mut self) -> u64 {
        while self.used.contains(&self.next) {
            self.next += 1;
        }
        let h = self.next;
        self.used.insert(h);
        self.next += 1;
        h
    }
    /// Keep an entity's own handle (reserved up front, unique), or allocate one for handle 0.
    fn keep(&mut self, h: u64) -> u64 {
        if h != 0 { h } else { self.new() }
    }
}

/// A block to write: user blocks, generated dimension blocks, arrowheads and layout blocks.
struct BlockOut {
    name: String,
    base: Vec3,
    entities: Vec<Entity>,
    flags: i64,
    record: u64,
    begin: u64,
    end: u64,
    layout: u64,
    paper: bool,
}

/// Write a drawing as DXF text.
pub fn write(dwg: &Drawing, v: Version) -> String {
    let mut d = dwg.clone();
    prepare(&mut d, v);
    // Entity handles are kept where unique; duplicates and zeros get fresh ones.
    let mut seen = HashSet::new();
    let mut dedupe = |e: &mut Entity| {
        if e.handle == 0 || !seen.insert(e.handle) {
            e.handle = 0;
        }
    };
    d.entities.iter_mut().for_each(&mut dedupe);
    d.blocks.iter_mut().flat_map(|b| b.entities.iter_mut()).for_each(&mut dedupe);
    d.layouts.iter_mut().flat_map(|l| l.entities.iter_mut()).for_each(&mut dedupe);
    let mut hs = Handles { next: 0x20, used: seen };
    let modern = v.modern();
    let mut w = Writer::new(v != Version::R2007);
    // Table handles.
    let t_vport = hs.new();
    let t_ltype = hs.new();
    let t_layer = hs.new();
    let t_style = hs.new();
    let t_view = hs.new();
    let t_ucs = hs.new();
    let t_appid = hs.new();
    let t_dimstyle = hs.new();
    let t_brec = hs.new();
    let d_root = hs.new();
    let d_group = hs.new();
    let d_layout = hs.new();
    // Blocks: model space, one paper space per layout, then user blocks.
    let mut blocks: Vec<BlockOut> = Vec::new();
    let new_block = |name: &str, base: Vec3, entities: Vec<Entity>, flags: i64, paper: bool, hs: &mut Handles| BlockOut {
        name: name.to_string(),
        base,
        entities,
        flags,
        record: hs.new(),
        begin: hs.new(),
        end: hs.new(),
        layout: 0,
        paper,
    };
    let names = if modern { ("*Model_Space", "*Paper_Space") } else { ("$MODEL_SPACE", "$PAPER_SPACE") };
    blocks.push(new_block(names.0, Vec3::ZERO, Vec::new(), 0, false, &mut hs));
    let nlay = if modern { d.layouts.len().max(1) } else { 1 };
    for i in 0..nlay {
        let name = if i == 0 { names.1.to_string() } else { format!("{}{}", names.1, i - 1) };
        // The first layout's entities go in the ENTITIES section; the others live in their blocks.
        let ents = if i > 0 { layout_entities(&d, i) } else { Vec::new() };
        blocks.push(new_block(&name, Vec3::ZERO, ents, 0, true, &mut hs));
    }
    for b in &d.blocks {
        let flags = if b.anonymous || b.name.starts_with('*') { 1 } else { 0 };
        blocks.push(new_block(&b.name, b.base, b.entities.clone(), flags, false, &mut hs));
    }
    // Layout objects.
    let model_layout = hs.new();
    blocks[0].layout = model_layout;
    let mut layout_handles = Vec::new();
    for i in 0..nlay {
        let h = hs.new();
        blocks[1 + i].layout = h;
        layout_handles.push(h);
    }
    // Layer, style and linetype handles.
    let layer_h: Vec<u64> = d.layers.iter().map(|_| hs.new()).collect();
    let mut ltypes: Vec<Linetype> = Vec::new();
    for n in ["ByBlock", "ByLayer", "Continuous"] {
        ltypes.push(d.linetype(n).cloned().unwrap_or(Linetype { name: n.into(), description: String::new(), pattern: Vec::new() }));
    }
    for lt in &d.linetypes {
        if !ltypes.iter().any(|l| l.name.eq_ignore_ascii_case(&lt.name)) {
            ltypes.push(lt.clone());
        }
    }
    let ltype_h: Vec<u64> = ltypes.iter().map(|_| hs.new()).collect();
    let style_h: Vec<u64> = d.text_styles.iter().map(|_| hs.new()).collect();
    let dimstyle_h: Vec<u64> = d.dim_styles.iter().map(|_| hs.new()).collect();
    let appid_h = hs.new();
    let vport_h = hs.new();

    // ---- ENTITIES and BLOCKS content (written first so handles are final).
    let mut ents = Writer::new(w.escape);
    let ms_record = blocks[0].record;
    let ps_record = blocks.get(1).map(|b| b.record).unwrap_or(0);
    let mut ctx = Ctx { v, hs: &mut hs, dwg: &d, layer_names: d.layers.iter().map(|l| l.name.clone()).zip(layer_h.iter().copied()).collect() };
    for e in &d.entities {
        write_entity(&mut ents, &mut ctx, e, ms_record, false);
    }
    if modern {
        for e in layout_entities(&d, 0) {
            write_entity(&mut ents, &mut ctx, &e, ps_record, true);
        }
    } else if let Some(l) = d.layouts.first() {
        for e in &l.entities {
            write_entity(&mut ents, &mut ctx, e, ps_record, true);
        }
    }
    let mut blk = Writer::new(w.escape);
    for b in &blocks {
        blk.s(0, "BLOCK");
        blk.h(5, b.begin);
        if modern {
            blk.h(330, b.record);
            blk.s(100, "AcDbEntity");
            if b.paper {
                blk.i(67, 1);
            }
        }
        blk.s(8, "0");
        if modern {
            blk.s(100, "AcDbBlockBegin");
        }
        blk.s(2, &b.name);
        blk.i(70, b.flags);
        blk.p3(10, b.base.x, b.base.y, b.base.z);
        blk.s(3, &b.name);
        blk.s(1, "");
        for e in &b.entities {
            write_entity(&mut blk, &mut ctx, e, b.record, b.paper);
        }
        blk.s(0, "ENDBLK");
        blk.h(5, b.end);
        if modern {
            blk.h(330, b.record);
            blk.s(100, "AcDbEntity");
            if b.paper {
                blk.i(67, 1);
            }
        }
        blk.s(8, "0");
        if modern {
            blk.s(100, "AcDbBlockEnd");
        }
    }
    let handseed = ctx.hs.next.max(ctx.hs.used.iter().max().copied().unwrap_or(0) + 1);

    // ---- HEADER
    let ext = d.extents();
    let (emin, emax) = if ext.is_empty() { (Vec2::ZERO, Vec2::ZERO) } else { (ext.min, ext.max) };
    let h = &d.header;
    w.s(999, "gnomon CAD");
    w.s(0, "SECTION");
    w.s(2, "HEADER");
    let var = |w: &mut Writer, name: &str| w.s(9, name);
    var(&mut w, "$ACADVER");
    w.s(1, v.acadver());
    if modern {
        var(&mut w, "$ACADMAINTVER");
        w.i(70, 6);
        var(&mut w, "$DWGCODEPAGE");
        w.s(3, "ANSI_1252");
    }
    var(&mut w, "$INSBASE");
    w.p3(10, h.insbase.x, h.insbase.y, h.insbase.z);
    var(&mut w, "$EXTMIN");
    w.p3(10, emin.x, emin.y, 0.0);
    var(&mut w, "$EXTMAX");
    w.p3(10, emax.x, emax.y, 0.0);
    var(&mut w, "$LIMMIN");
    w.p2(10, h.limmin.x, h.limmin.y);
    var(&mut w, "$LIMMAX");
    w.p2(10, h.limmax.x, h.limmax.y);
    var(&mut w, "$LTSCALE");
    w.f(40, h.ltscale);
    var(&mut w, "$MIRRTEXT");
    w.i(70, h.mirrtext as i64);
    var(&mut w, "$TEXTSIZE");
    w.f(40, h.textsize);
    var(&mut w, "$TEXTSTYLE");
    w.s(7, &h.textstyle);
    var(&mut w, "$CLAYER");
    w.s(8, &h.clayer);
    var(&mut w, "$CELTYPE");
    w.s(6, &h.celtype);
    var(&mut w, "$CECOLOR");
    w.i(62, h.cecolor.aci_code() as i64);
    if modern {
        var(&mut w, "$CELWEIGHT");
        w.i(370, h.celweight as i64);
    }
    var(&mut w, "$DIMSTYLE");
    w.s(2, &h.dimstyle);
    var(&mut w, "$LUNITS");
    w.i(70, h.lunits as i64);
    var(&mut w, "$LUPREC");
    w.i(70, h.luprec as i64);
    var(&mut w, "$AUNITS");
    w.i(70, h.aunits as i64);
    var(&mut w, "$AUPREC");
    w.i(70, h.auprec as i64);
    var(&mut w, "$PDMODE");
    w.i(70, h.pdmode as i64);
    var(&mut w, "$PDSIZE");
    w.f(40, h.pdsize);
    var(&mut w, "$FILLETRAD");
    w.f(40, h.filletrad);
    var(&mut w, "$CHAMFERA");
    w.f(40, h.chamfera);
    var(&mut w, "$CHAMFERB");
    w.f(40, h.chamferb);
    if modern {
        var(&mut w, "$PSLTSCALE");
        w.i(70, 1);
        var(&mut w, "$INSUNITS");
        w.i(70, h.insunits as i64);
        var(&mut w, "$MEASUREMENT");
        w.i(70, h.measurement as i64);
        var(&mut w, "$HANDSEED");
        w.h(5, handseed);
    } else {
        var(&mut w, "$HANDLING");
        w.i(70, 1);
        var(&mut w, "$HANDSEED");
        w.h(5, handseed);
    }
    w.s(0, "ENDSEC");

    if modern {
        w.s(0, "SECTION");
        w.s(2, "CLASSES");
        w.s(0, "CLASS");
        w.s(1, "LAYOUT");
        w.s(2, "AcDbLayout");
        w.s(3, "ObjectDBX Classes");
        w.i(90, 0);
        w.i(280, 0);
        w.i(281, 0);
        w.s(0, "ENDSEC");
    }

    // ---- TABLES
    w.s(0, "SECTION");
    w.s(2, "TABLES");
    let table = |w: &mut Writer, name: &str, h: u64, n: usize| {
        w.s(0, "TABLE");
        w.s(2, name);
        w.h(5, h);
        if modern {
            w.h(330, 0);
            w.s(100, "AcDbSymbolTable");
        }
        w.i(70, n as i64);
    };
    let record = |w: &mut Writer, kind: &str, h: u64, owner: u64, sub: &str| {
        w.s(0, kind);
        w.h(if kind == "DIMSTYLE" { 105 } else { 5 }, h);
        if modern {
            w.h(330, owner);
            w.s(100, "AcDbSymbolTableRecord");
            w.s(100, sub);
        }
    };
    // VPORT *Active framing the extents.
    table(&mut w, "VPORT", t_vport, 1);
    record(&mut w, "VPORT", vport_h, t_vport, "AcDbViewportTableRecord");
    w.s(2, "*Active");
    w.i(70, 0);
    w.p2(10, 0.0, 0.0);
    w.p2(11, 1.0, 1.0);
    let vc = if ext.is_empty() { Vec2::ZERO } else { ext.center() };
    w.p2(12, vc.x, vc.y);
    w.p2(13, 0.0, 0.0);
    w.p2(14, 10.0, 10.0);
    w.p2(15, 10.0, 10.0);
    w.p3(16, 0.0, 0.0, 1.0);
    w.p3(17, 0.0, 0.0, 0.0);
    w.f(40, if ext.is_empty() { 100.0 } else { (ext.height().max(ext.width() / 1.6) * 1.1).max(1e-6) });
    w.f(41, 1.6);
    w.f(42, 50.0);
    w.f(43, 0.0);
    w.f(44, 0.0);
    w.f(50, 0.0);
    w.f(51, 0.0);
    for (c, val) in [(71, 0), (72, 100), (73, 1), (74, 3), (75, 0), (76, 0), (77, 0), (78, 0)] {
        w.i(c, val);
    }
    w.s(0, "ENDTAB");
    // LTYPE
    table(&mut w, "LTYPE", t_ltype, ltypes.len());
    for (lt, &h) in ltypes.iter().zip(&ltype_h) {
        record(&mut w, "LTYPE", h, t_ltype, "AcDbLinetypeTableRecord");
        w.s(2, &lt.name);
        w.i(70, 0);
        w.s(3, &lt.description);
        w.i(72, 65);
        w.i(73, lt.pattern.len() as i64);
        w.f(40, lt.pattern.iter().map(|x| x.abs()).sum());
        for x in &lt.pattern {
            w.f(49, *x);
            if modern {
                w.i(74, 0);
            }
        }
    }
    w.s(0, "ENDTAB");
    // LAYER
    table(&mut w, "LAYER", t_layer, d.layers.len());
    for (l, &h) in d.layers.iter().zip(&layer_h) {
        record(&mut w, "LAYER", h, t_layer, "AcDbLayerTableRecord");
        w.s(2, &l.name);
        w.i(70, (l.frozen as i64) | ((l.locked as i64) << 2));
        let aci = match l.color {
            Color::Aci(c) => c as i64,
            Color::Rgb(r, g, b) => nearest_aci(r, g, b) as i64,
            _ => 7,
        };
        w.i(62, if l.on { aci } else { -aci });
        if v == Version::R2007
            && let Some(tc) = l.color.true_color()
        {
            w.i(420, tc as i64);
        }
        w.s(6, if d.linetype(&l.linetype).is_some() { &l.linetype } else { "Continuous" });
        if modern {
            if !l.plot {
                w.i(290, 0);
            }
            w.i(370, l.lineweight as i64);
        }
    }
    w.s(0, "ENDTAB");
    // STYLE
    table(&mut w, "STYLE", t_style, d.text_styles.len());
    for (s, &h) in d.text_styles.iter().zip(&style_h) {
        record(&mut w, "STYLE", h, t_style, "AcDbTextStyleTableRecord");
        w.s(2, &s.name);
        w.i(70, 0);
        w.f(40, s.height);
        w.f(41, s.width_factor);
        w.f(50, s.oblique.to_degrees());
        w.i(71, 0);
        w.f(42, if s.height > 0.0 { s.height } else { d.header.textsize });
        w.s(3, if s.font.is_empty() { "txt" } else { &s.font });
        w.s(4, "");
    }
    w.s(0, "ENDTAB");
    table(&mut w, "VIEW", t_view, 0);
    w.s(0, "ENDTAB");
    table(&mut w, "UCS", t_ucs, 0);
    w.s(0, "ENDTAB");
    table(&mut w, "APPID", t_appid, 1);
    record(&mut w, "APPID", appid_h, t_appid, "AcDbRegAppTableRecord");
    w.s(2, "ACAD");
    w.i(70, 0);
    w.s(0, "ENDTAB");
    // DIMSTYLE
    table(&mut w, "DIMSTYLE", t_dimstyle, d.dim_styles.len());
    if modern {
        w.s(100, "AcDbDimStyleTable");
        w.i(71, 0);
    }
    for (s, &h) in d.dim_styles.iter().zip(&dimstyle_h) {
        record(&mut w, "DIMSTYLE", h, t_dimstyle, "AcDbDimStyleTableRecord");
        w.s(2, &s.name);
        w.i(70, 0);
        if !s.dimpost.is_empty() {
            w.s(3, &s.dimpost);
        }
        if !modern && s.dimblk != Arrow::ClosedFilled {
            w.s(5, s.dimblk.dxf_name());
        }
        for (c, x) in [(40, s.dimscale), (41, s.dimasz), (42, s.dimexo), (44, s.dimexe), (45, s.dimrnd), (140, s.dimtxt), (141, s.dimcen), (142, s.dimtsz), (144, s.dimlfac), (147, s.dimgap)] {
            w.f(c, x);
        }
        for (c, x) in [(73, s.dimtih as i64), (74, s.dimtoh as i64), (77, s.dimtad as i64), (78, s.dimzin as i64)] {
            w.i(c, x);
        }
        for (c, col) in [(176, s.dimclrd), (177, s.dimclre), (178, s.dimclrt)] {
            w.i(c, col.aci_code() as i64);
        }
        if modern {
            w.i(179, s.dimadec as i64);
            w.i(271, s.dimdec as i64);
            w.i(275, s.dimaunit as i64);
            w.i(277, s.dimlunit as i64);
            w.i(278, s.dimdsep as i64);
            if let Some(i) = d.text_styles.iter().position(|t| t.name.eq_ignore_ascii_case(&s.dimtxsty)) {
                w.h(340, style_h[i]);
            }
            if s.dimblk != Arrow::ClosedFilled
                && let Some(b) = blocks.iter().find(|b| b.name.eq_ignore_ascii_case(s.dimblk.dxf_name()))
            {
                w.h(342, b.record);
            }
        }
    }
    w.s(0, "ENDTAB");
    if modern {
        table(&mut w, "BLOCK_RECORD", t_brec, blocks.len());
        for b in &blocks {
            record(&mut w, "BLOCK_RECORD", b.record, t_brec, "AcDbBlockTableRecord");
            w.s(2, &b.name);
            if b.layout != 0 {
                w.h(340, b.layout);
            }
            w.i(70, 0);
            w.i(280, 1);
            w.i(281, 0);
        }
        w.s(0, "ENDTAB");
    }
    w.s(0, "ENDSEC");

    w.s(0, "SECTION");
    w.s(2, "BLOCKS");
    w.out.push_str(&blk.out);
    w.s(0, "ENDSEC");
    w.s(0, "SECTION");
    w.s(2, "ENTITIES");
    w.out.push_str(&ents.out);
    w.s(0, "ENDSEC");

    if modern {
        w.s(0, "SECTION");
        w.s(2, "OBJECTS");
        w.s(0, "DICTIONARY");
        w.h(5, d_root);
        w.h(330, 0);
        w.s(100, "AcDbDictionary");
        w.i(281, 1);
        w.s(3, "ACAD_GROUP");
        w.h(350, d_group);
        w.s(3, "ACAD_LAYOUT");
        w.h(350, d_layout);
        w.s(0, "DICTIONARY");
        w.h(5, d_group);
        w.h(330, d_root);
        w.s(100, "AcDbDictionary");
        w.i(281, 1);
        w.s(0, "DICTIONARY");
        w.h(5, d_layout);
        w.h(330, d_root);
        w.s(100, "AcDbDictionary");
        w.i(281, 1);
        w.s(3, "Model");
        w.h(350, model_layout);
        let lnames: Vec<String> = (0..nlay).map(|i| d.layouts.get(i).map(|l| l.name.clone()).unwrap_or_else(|| "Layout1".into())).collect();
        for (n, h) in lnames.iter().zip(&layout_handles) {
            w.s(3, n);
            w.h(350, *h);
        }
        let layout_obj = |w: &mut Writer, name: &str, handle: u64, record: u64, paper: Vec2, unit: f64, order: i64, ext: (Vec2, Vec2)| {
            w.s(0, "LAYOUT");
            w.h(5, handle);
            w.h(330, d_layout);
            w.s(100, "AcDbPlotSettings");
            w.s(1, "");
            w.s(2, "none_device");
            w.s(4, "");
            w.s(6, "");
            for c in [40, 41, 42, 43] {
                w.f(c, 0.0);
            }
            w.f(44, paper.x);
            w.f(45, paper.y);
            for c in [46, 47, 48, 49, 140, 141] {
                w.f(c, 0.0);
            }
            w.f(142, 1.0);
            w.f(143, 1.0);
            w.i(70, if order == 0 { 1712 } else { 688 });
            w.i(72, if unit == 25.4 { 0 } else { 1 });
            w.i(73, 0);
            w.i(74, if order == 0 { 1 } else { 5 });
            w.s(7, "");
            w.i(75, 16);
            w.f(147, 1.0);
            w.f(148, 0.0);
            w.f(149, 0.0);
            w.s(100, "AcDbLayout");
            w.s(1, name);
            w.i(70, 1);
            w.i(71, order);
            w.p2(10, 0.0, 0.0);
            w.p2(11, paper.x / unit, paper.y / unit);
            w.p3(12, 0.0, 0.0, 0.0);
            w.p3(14, ext.0.x, ext.0.y, 0.0);
            w.p3(15, ext.1.x, ext.1.y, 0.0);
            w.f(146, 0.0);
            w.p3(13, 0.0, 0.0, 0.0);
            w.p3(16, 1.0, 0.0, 0.0);
            w.p3(17, 0.0, 1.0, 0.0);
            w.i(76, 0);
            w.h(330, record);
        };
        layout_obj(&mut w, "Model", model_layout, blocks[0].record, v2(420.0, 297.0), 1.0, 0, (emin, emax));
        for (i, n) in lnames.iter().enumerate() {
            let (paper, unit) = d.layouts.get(i).map(|l| (l.paper, l.unit)).unwrap_or((v2(420.0, 297.0), 1.0));
            layout_obj(&mut w, n, layout_handles[i], blocks[1 + i].record, paper, unit, i as i64 + 1, (Vec2::ZERO, paper * (1.0 / unit)));
        }
        w.s(0, "ENDSEC");
    }
    w.s(0, "EOF");
    w.out
}

/// Paper-space entities of layout `i`, with the sheet viewport and the layout's viewports as entities.
fn layout_entities(d: &Drawing, i: usize) -> Vec<Entity> {
    let Some(l) = d.layouts.get(i) else { return Vec::new() };
    let mut out = Vec::new();
    let size = l.paper * (1.0 / l.unit);
    let sheet = ViewportEnt { center: size * 0.5, width: size.x, height: size.y, view_center: size * 0.5, view_height: size.y, id: 1 };
    out.push(Entity::new(EntityKind::Viewport(Box::new(sheet))));
    for (k, vp) in l.viewports.iter().enumerate() {
        let ve = ViewportEnt { center: vp.center, width: vp.width, height: vp.height, view_center: vp.view_center, view_height: vp.view_height, id: k as i32 + 2 };
        let mut e = Entity::new(EntityKind::Viewport(Box::new(ve)));
        e.props.layer = "0".into();
        out.push(e);
    }
    out.extend(l.entities.iter().cloned());
    out
}

/// Version-specific preparation: dimension blocks, arrow blocks, and for R12 the conversion of
/// entity types that release lacks.
fn prepare(d: &mut Drawing, v: Version) {
    // Dimension graphics blocks.
    let mut n = 1;
    let mut gen_dims = |ents: &mut Vec<Entity>, dwg_blocks: &mut Vec<Block>, dref: &Drawing| {
        for e in ents.iter_mut() {
            if let EntityKind::Dimension(dm) = &mut e.kind
                && (dm.block.is_empty() || !dwg_blocks.iter().any(|b| b.name.eq_ignore_ascii_case(&dm.block)))
            {
                let (g, mid) = dim::graphics(dref, dm);
                let mut name;
                loop {
                    name = format!("*D{n}");
                    n += 1;
                    if !dwg_blocks.iter().any(|b| b.name.eq_ignore_ascii_case(&name)) {
                        break;
                    }
                }
                dwg_blocks.push(Block { name: name.clone(), base: Vec3::ZERO, entities: g, description: String::new(), handle: 0, anonymous: true });
                dm.block = name;
                if !dm.text_user {
                    dm.text_mid = mid;
                }
            }
        }
    };
    let snapshot = d.clone();
    let mut blocks = std::mem::take(&mut d.blocks);
    gen_dims(&mut d.entities, &mut blocks, &snapshot);
    for l in d.layouts.iter_mut() {
        gen_dims(&mut l.entities, &mut blocks, &snapshot);
    }
    let nb = blocks.len();
    for i in 0..nb {
        let mut ents = std::mem::take(&mut blocks[i].entities);
        gen_dims(&mut ents, &mut blocks, &snapshot);
        blocks[i].entities = ents;
    }
    d.blocks = blocks;
    // Arrowhead blocks for non-default arrows.
    for s in d.dim_styles.clone() {
        if s.dimblk == Arrow::ClosedFilled || d.block(s.dimblk.dxf_name()).is_some() {
            continue;
        }
        let mut ds = DimStyle::standard();
        ds.dimasz = 1.0;
        ds.dimscale = 1.0;
        ds.dimblk = s.dimblk;
        let mut tmp = Drawing::new();
        tmp.dim_styles = vec![ds];
        // A unit arrow pointing along +x with its tip at the origin.
        let mut dm = Dimension::aligned(v2(-10.0, 0.0), v2(0.0, 0.0), v2(0.0, 0.0));
        dm.text = " ".into();
        let (g, _) = dim::graphics(&tmp, &dm);
        let ents: Vec<Entity> = g
            .into_iter()
            .filter(|e| match &e.kind {
                EntityKind::Line { a, b } => a.xy().dist(v2(0.0, 0.0)) < 1.5 && b.xy().dist(v2(0.0, 0.0)) < 1.5 && (a.y != 0.0 || b.y != 0.0 || a.x.min(b.x) > -1.0),
                EntityKind::Solid2d { pts } => pts[0].dist(v2(0.0, 0.0)) < 1.5,
                EntityKind::Hatch(h) => h.loops.iter().all(|l| l.bbox().center().dist(v2(0.0, 0.0)) < 1.0),
                _ => false,
            })
            .collect();
        d.blocks.push(Block { name: s.dimblk.dxf_name().into(), base: Vec3::ZERO, entities: ents, description: String::new(), handle: 0, anonymous: false });
    }
    if v == Version::R12 {
        let snapshot = d.clone();
        d.entities = downgrade(&snapshot, &d.entities);
        for i in 0..d.blocks.len() {
            let ents = d.blocks[i].entities.clone();
            d.blocks[i].entities = downgrade(&snapshot, &ents);
        }
        for i in 0..d.layouts.len() {
            let ents = d.layouts[i].entities.clone();
            d.layouts[i].entities = downgrade(&snapshot, &ents);
        }
    }
}

/// Replace entities R12 cannot hold with equivalents it can.
fn downgrade(d: &Drawing, ents: &[Entity]) -> Vec<Entity> {
    let mut out = Vec::new();
    for e in ents {
        let p = e.props.clone();
        match &e.kind {
            EntityKind::Ellipse(_) | EntityKind::Spline(_) => {
                let c = e.kind.curve().unwrap();
                let tol = 1e-4 * c.bbox().diag().max(1e-9);
                let pts = c.flatten(tol);
                let closed = c.is_closed();
                let mut pts = pts;
                if closed && pts.len() > 2 {
                    pts.pop();
                }
                out.push(Entity { handle: e.handle, props: p, kind: EntityKind::Polyline { pl: Polyline2::from_points(&pts, closed), width: 0.0, elevation: 0.0 } });
            }
            EntityKind::Hatch(h) if h.solid => {
                let tol = 1e-4 * h.loops.iter().fold(Bbox2::EMPTY, |b, l| b.union(&l.bbox())).diag().max(1e-9);
                let loops: Vec<Vec<Vec2>> = h.loops.iter().map(|l| l.flatten(tol)).collect();
                for t in crate::render::trapezoids(&loops) {
                    out.push(Entity { handle: 0, props: p.clone(), kind: EntityKind::Solid2d { pts: [t[0], t[1], t[3], t[2]] } });
                }
            }
            EntityKind::Hatch(_) | EntityKind::MText(_) | EntityKind::Leader(_) | EntityKind::Region(_) => {
                if let Some(parts) = explode::explode_once(d, e) {
                    out.extend(downgrade(d, &parts));
                }
            }
            EntityKind::Solid3d(b) => out.push(Entity { handle: e.handle, props: p, kind: EntityKind::Mesh(Box::new(solid_mesh(b))) }),
            EntityKind::Ray { .. } | EntityKind::XLine { .. } | EntityKind::Viewport(_) => {}
            _ => out.push(e.clone()),
        }
    }
    out
}

struct Ctx<'a> {
    v: Version,
    hs: &'a mut Handles,
    dwg: &'a Drawing,
    layer_names: Vec<(String, u64)>,
}

fn common(w: &mut Writer, ctx: &mut Ctx, e: &Entity, kind: &str, owner: u64, paper: bool) -> u64 {
    let modern = ctx.v.modern();
    w.s(0, kind);
    let h = ctx.hs.keep(e.handle);
    w.h(5, h);
    if modern {
        w.h(330, owner);
        w.s(100, "AcDbEntity");
    }
    if paper {
        w.i(67, 1);
    }
    w.s(8, &e.props.layer);
    if !e.props.linetype.eq_ignore_ascii_case("ByLayer") {
        let lt = if e.props.linetype.eq_ignore_ascii_case("ByBlock") || ctx.dwg.linetype(&e.props.linetype).is_some() { e.props.linetype.as_str() } else { "Continuous" };
        w.s(6, lt);
    }
    match e.props.color {
        Color::ByLayer => {}
        Color::Rgb(r, g, b) => {
            w.i(62, nearest_aci(r, g, b) as i64);
            if ctx.v == Version::R2007 {
                w.i(420, e.props.color.true_color().unwrap() as i64);
            }
        }
        c => w.i(62, c.aci_code() as i64),
    }
    if modern && e.props.lineweight != -1 {
        w.i(370, e.props.lineweight as i64);
    }
    if e.props.ltscale != 1.0 {
        w.f(48, e.props.ltscale);
    }
    if e.props.invisible {
        w.i(60, 1);
    }
    h
}

fn text_body(w: &mut Writer, t: &Text, modern: bool, second_subclass: Option<&str>, vcode: i32) {
    w.p3(10, t.at.x, t.at.y, 0.0);
    w.f(40, t.height);
    w.s(1, &t.value);
    if t.rotation != 0.0 {
        w.f(50, norm_angle(t.rotation).to_degrees());
    }
    if t.width_factor != 1.0 {
        w.f(41, t.width_factor);
    }
    if t.oblique != 0.0 {
        w.f(51, t.oblique.to_degrees());
    }
    w.s(7, &t.style);
    let g = (t.backward as i64) * 2 + (t.upside_down as i64) * 4;
    if g != 0 {
        w.i(71, g);
    }
    let hc = match t.halign {
        HAlign::Left => 0,
        HAlign::Center => 1,
        HAlign::Right => 2,
        HAlign::Aligned => 3,
        HAlign::Middle => 4,
        HAlign::Fit => 5,
    };
    let vc = match t.valign {
        VAlign::Baseline => 0,
        VAlign::Bottom => 1,
        VAlign::Middle => 2,
        VAlign::Top => 3,
    };
    if hc != 0 {
        w.i(72, hc);
    }
    if !t.is_left_baseline() {
        w.p3(11, t.align_pt.x, t.align_pt.y, 0.0);
    }
    if let Some(sub) = second_subclass
        && modern
    {
        w.s(100, sub);
    }
    if vc != 0 && vcode == 73 {
        w.i(73, vc);
    }
    let _ = vc;
}

fn write_entity(w: &mut Writer, ctx: &mut Ctx, e: &Entity, owner: u64, paper: bool) {
    let modern = ctx.v.modern();
    let sub = |w: &mut Writer, s: &str| {
        if modern {
            w.s(100, s);
        }
    };
    match &e.kind {
        EntityKind::Point { p, angle } => {
            common(w, ctx, e, "POINT", owner, paper);
            sub(w, "AcDbPoint");
            w.p3(10, p.x, p.y, p.z);
            if *angle != 0.0 {
                w.f(50, angle.to_degrees());
            }
        }
        EntityKind::Line { a, b } => {
            common(w, ctx, e, "LINE", owner, paper);
            sub(w, "AcDbLine");
            w.p3(10, a.x, a.y, a.z);
            w.p3(11, b.x, b.y, b.z);
        }
        EntityKind::Ray { base, dir } | EntityKind::XLine { base, dir } => {
            let ray = matches!(e.kind, EntityKind::Ray { .. });
            common(w, ctx, e, if ray { "RAY" } else { "XLINE" }, owner, paper);
            sub(w, if ray { "AcDbRay" } else { "AcDbXline" });
            let u = dir.norm();
            w.p3(10, base.x, base.y, base.z);
            w.p3(11, u.x, u.y, u.z);
        }
        EntityKind::Circle { c, r } => {
            common(w, ctx, e, "CIRCLE", owner, paper);
            sub(w, "AcDbCircle");
            w.p3(10, c.x, c.y, c.z);
            w.f(40, *r);
        }
        EntityKind::Arc { c, r, start, end } => {
            common(w, ctx, e, "ARC", owner, paper);
            sub(w, "AcDbCircle");
            w.p3(10, c.x, c.y, c.z);
            w.f(40, *r);
            sub(w, "AcDbArc");
            w.f(50, norm_angle(*start).to_degrees());
            w.f(51, norm_angle(*end).to_degrees());
        }
        EntityKind::Ellipse(el) => {
            common(w, ctx, e, "ELLIPSE", owner, paper);
            sub(w, "AcDbEllipse");
            w.p3(10, el.c.x, el.c.y, 0.0);
            w.p3(11, el.major.x, el.major.y, 0.0);
            w.p3(210, 0.0, 0.0, 1.0);
            w.f(40, el.ratio.clamp(1e-6, 1.0));
            let s = el.e0.rem_euclid(std::f64::consts::TAU);
            w.f(41, s);
            w.f(42, if el.sweep >= std::f64::consts::TAU - 1e-12 { s + std::f64::consts::TAU } else { s + el.sweep });
        }
        EntityKind::Polyline { pl, width, elevation } => {
            if modern {
                common(w, ctx, e, "LWPOLYLINE", owner, paper);
                sub(w, "AcDbPolyline");
                w.i(90, pl.verts.len() as i64);
                // 128: the linetype runs on round the vertices, as gnomon draws it (PLINEGEN).
                w.i(70, pl.closed as i64 | 128);
                if *width != 0.0 {
                    w.f(43, *width);
                }
                if *elevation != 0.0 {
                    w.f(38, *elevation);
                }
                for vx in &pl.verts {
                    w.p2(10, vx.p.x, vx.p.y);
                    if vx.bulge != 0.0 {
                        w.f(42, vx.bulge);
                    }
                }
            } else {
                let owner = common(w, ctx, e, "POLYLINE", owner, paper);
                w.i(66, 1);
                w.p3(10, 0.0, 0.0, *elevation);
                // 128: the linetype runs on round the vertices, as gnomon draws it (PLINEGEN).
                w.i(70, pl.closed as i64 | 128);
                if *width != 0.0 {
                    w.f(40, *width);
                    w.f(41, *width);
                }
                for vx in &pl.verts {
                    seq_item(w, ctx, "VERTEX", &e.props.layer, owner, paper, &[]);
                    w.p3(10, vx.p.x, vx.p.y, *elevation);
                    if vx.bulge != 0.0 {
                        w.f(42, vx.bulge);
                    }
                }
                seq_item(w, ctx, "SEQEND", &e.props.layer, owner, paper, &[]);
            }
        }
        EntityKind::Polyline3d { pts, closed } => {
            let owner = common(w, ctx, e, "POLYLINE", owner, paper);
            sub(w, "AcDb3dPolyline");
            w.i(66, 1);
            w.p3(10, 0.0, 0.0, 0.0);
            w.i(70, 8 | (*closed as i64));
            for p in pts {
                seq_item(w, ctx, "VERTEX", &e.props.layer, owner, paper, &["AcDbVertex", "AcDb3dPolylineVertex"]);
                w.p3(10, p.x, p.y, p.z);
                w.i(70, 32);
            }
            seq_item(w, ctx, "SEQEND", &e.props.layer, owner, paper, &[]);
        }
        EntityKind::Solid3d(b) => {
            // R2000–R2010 keep ACIS SAT text, enciphered, in group 1 lines continued by group 3.
            common(w, ctx, e, "3DSOLID", owner, paper);
            sub(w, "AcDbModelerGeometry");
            w.i(70, 1);
            // A fixed date in the SAT header keeps DXF output reproducible: the same drawing
            // always writes the same file (a .sat export carries the real time).
            for line in crate::io::acis::write_dated(b, "Thu Jan  1 00:00:00 1970").lines() {
                let enc = super::tags::acis_encode(line);
                let chars: Vec<char> = enc.chars().collect();
                for (k, chunk) in chars.chunks(255).enumerate() {
                    w.s(if k == 0 { 1 } else { 3 }, &chunk.iter().collect::<String>());
                }
            }
            if ctx.v == Version::R2007 {
                sub(w, "AcDb3dSolid");
                w.h(350, 0);
            }
        }
        EntityKind::Mesh(m) => {
            // Polyface mesh: faces of more than four vertices are split into a fan with hidden inner edges.
            let mut faces: Vec<[i64; 4]> = Vec::new();
            for f in &m.faces {
                let idx: Vec<i64> = f.iter().map(|&i| i as i64 + 1).collect();
                match idx.len() {
                    0..=2 => {}
                    3 => faces.push([idx[0], idx[1], idx[2], 0]),
                    4 => faces.push([idx[0], idx[1], idx[2], idx[3]]),
                    n => {
                        // Triangles (v0, vk, vk+1); a negative index hides the edge that starts there.
                        for k in 1..n - 1 {
                            let a = if k == 1 { idx[0] } else { -idx[0] };
                            let c = if k == n - 2 { idx[k + 1] } else { -idx[k + 1] };
                            faces.push([a, idx[k], c, 0]);
                        }
                    }
                }
            }
            let owner = common(w, ctx, e, "POLYLINE", owner, paper);
            sub(w, "AcDbPolyFaceMesh");
            w.i(66, 1);
            w.p3(10, 0.0, 0.0, 0.0);
            w.i(70, 64);
            w.i(71, m.verts.len() as i64);
            w.i(72, faces.len() as i64);
            for p in &m.verts {
                seq_item(w, ctx, "VERTEX", &e.props.layer, owner, paper, &["AcDbVertex", "AcDbPolyFaceMeshVertex"]);
                w.p3(10, p.x, p.y, p.z);
                w.i(70, 192);
            }
            for f in &faces {
                seq_item(w, ctx, "VERTEX", &e.props.layer, owner, paper, &["AcDbFaceRecord"]);
                w.p3(10, 0.0, 0.0, 0.0);
                w.i(70, 128);
                for (k, &ix) in f.iter().enumerate() {
                    if ix != 0 {
                        w.i(71 + k as i32, ix);
                    }
                }
            }
            seq_item(w, ctx, "SEQEND", &e.props.layer, owner, paper, &[]);
        }
        EntityKind::Spline(n) => {
            common(w, ctx, e, "SPLINE", owner, paper);
            sub(w, "AcDbSpline");
            w.p3(210, 0.0, 0.0, 1.0);
            let rational = !n.weights.is_empty();
            let closed = Curve2::Spline(n.clone()).is_closed();
            w.i(70, 8 | (rational as i64) * 4 | (closed as i64));
            w.i(71, n.degree as i64);
            w.i(72, n.knots.len() as i64);
            w.i(73, n.ctrl.len() as i64);
            w.i(74, n.fit_points.len() as i64);
            w.f(42, 1e-10);
            w.f(43, 1e-10);
            if !n.fit_points.is_empty() {
                w.f(44, 1e-10);
            }
            for k in &n.knots {
                w.f(40, *k);
            }
            if rational {
                for wt in &n.weights {
                    w.f(41, *wt);
                }
            }
            for p in &n.ctrl {
                w.p3(10, p.x, p.y, 0.0);
            }
            for p in &n.fit_points {
                w.p3(11, p.x, p.y, 0.0);
            }
        }
        EntityKind::Text(t) => {
            common(w, ctx, e, "TEXT", owner, paper);
            sub(w, "AcDbText");
            text_body(w, t, modern, Some("AcDbText"), 73);
        }
        EntityKind::MText(m) => {
            common(w, ctx, e, "MTEXT", owner, paper);
            sub(w, "AcDbMText");
            w.p3(10, m.at.x, m.at.y, 0.0);
            w.f(40, m.height);
            w.f(41, m.width);
            w.i(71, m.attach as i64);
            w.i(72, 1);
            let text = m.value.replace('\n', "\\P");
            let chars: Vec<char> = text.chars().collect();
            let chunks: Vec<String> = chars.chunks(250).map(|c| c.iter().collect()).collect();
            for (i, c) in chunks.iter().enumerate() {
                w.s(if i + 1 == chunks.len() { 1 } else { 3 }, c);
            }
            if chunks.is_empty() {
                w.s(1, "");
            }
            w.s(7, &m.style);
            if m.rotation != 0.0 {
                w.f(50, norm_angle(m.rotation).to_degrees());
            }
            w.i(73, 1);
            w.f(44, m.line_spacing);
        }
        EntityKind::Dimension(dm) => {
            common(w, ctx, e, "DIMENSION", owner, paper);
            sub(w, "AcDbDimension");
            w.s(2, &dm.block);
            w.p3(10, dm.def.x, dm.def.y, 0.0);
            w.p3(11, dm.text_mid.x, dm.text_mid.y, 0.0);
            let (t, sc) = match dm.kind {
                DimKind::Linear { .. } => (0, "AcDbAlignedDimension"),
                DimKind::Aligned => (1, "AcDbAlignedDimension"),
                DimKind::Angular => (2, "AcDb2LineAngularDimension"),
                DimKind::Diameter => (3, "AcDbDiametricDimension"),
                DimKind::Radius => (4, "AcDbRadialDimension"),
                DimKind::Angular3p => (5, "AcDb3PointAngularDimension"),
                DimKind::Ordinate { x } => (6 | if x { 64 } else { 0 }, "AcDbOrdinateDimension"),
            };
            w.i(70, t | 32 | if dm.text_user { 128 } else { 0 });
            if !dm.text.is_empty() {
                w.s(1, &dm.text);
            }
            if dm.text_rotation != 0.0 {
                w.f(53, dm.text_rotation.to_degrees());
            }
            w.s(3, &dm.style);
            sub(w, sc);
            match dm.kind {
                DimKind::Linear { rotation } => {
                    w.p3(13, dm.p13.x, dm.p13.y, 0.0);
                    w.p3(14, dm.p14.x, dm.p14.y, 0.0);
                    w.f(50, rotation.to_degrees());
                    sub(w, "AcDbRotatedDimension");
                }
                DimKind::Aligned => {
                    w.p3(13, dm.p13.x, dm.p13.y, 0.0);
                    w.p3(14, dm.p14.x, dm.p14.y, 0.0);
                }
                DimKind::Angular => {
                    for (c, p) in [(13, dm.p13), (14, dm.p14), (15, dm.p15), (16, dm.p16)] {
                        w.p3(c, p.x, p.y, 0.0);
                    }
                }
                DimKind::Angular3p => {
                    for (c, p) in [(13, dm.p13), (14, dm.p14), (15, dm.p15)] {
                        w.p3(c, p.x, p.y, 0.0);
                    }
                }
                DimKind::Diameter | DimKind::Radius => {
                    w.p3(15, dm.p15.x, dm.p15.y, 0.0);
                    w.f(40, 0.0);
                }
                DimKind::Ordinate { .. } => {
                    w.p3(13, dm.p13.x, dm.p13.y, 0.0);
                    w.p3(14, dm.p14.x, dm.p14.y, 0.0);
                }
            }
        }
        EntityKind::Leader(l) => {
            common(w, ctx, e, "LEADER", owner, paper);
            sub(w, "AcDbLeader");
            w.s(3, &l.style);
            w.i(71, l.arrow as i64);
            w.i(72, 0);
            w.i(73, 3);
            w.i(74, 1);
            w.i(75, 0);
            w.f(40, 0.0);
            w.f(41, 0.0);
            w.i(76, l.pts.len() as i64);
            for p in &l.pts {
                w.p3(10, p.x, p.y, 0.0);
            }
        }
        EntityKind::Hatch(h) => {
            common(w, ctx, e, "HATCH", owner, paper);
            sub(w, "AcDbHatch");
            w.p3(10, 0.0, 0.0, h.elevation);
            w.p3(210, 0.0, 0.0, 1.0);
            w.s(2, if h.solid { "SOLID" } else { &h.pattern });
            w.i(70, h.solid as i64);
            w.i(71, 0);
            w.i(91, h.loops.len() as i64);
            for l in &h.loops {
                w.i(92, 2);
                let bulges = l.verts.iter().any(|v| v.bulge != 0.0);
                w.i(72, bulges as i64);
                w.i(73, 1);
                w.i(93, l.verts.len() as i64);
                for vx in &l.verts {
                    w.p2(10, vx.p.x, vx.p.y);
                    if bulges {
                        w.f(42, vx.bulge);
                    }
                }
                w.i(97, 0);
            }
            w.i(75, 0);
            w.i(76, 1);
            if !h.solid {
                w.f(52, h.angle.to_degrees());
                w.f(41, h.scale);
                w.i(77, 0);
                w.i(78, h.lines.len() as i64);
                let rot = Xform2::rotate(h.angle);
                for pl in &h.lines {
                    let total = pl.angle.to_radians() + h.angle;
                    let base = h.origin + rot.apply_vec(pl.origin * h.scale);
                    let off = Xform2::rotate(total).apply_vec(pl.delta * h.scale);
                    w.f(53, total.to_degrees());
                    w.f(43, base.x);
                    w.f(44, base.y);
                    w.f(45, off.x);
                    w.f(46, off.y);
                    w.i(79, pl.dashes.len() as i64);
                    for dsh in &pl.dashes {
                        w.f(49, dsh * h.scale);
                    }
                }
            }
            w.i(98, 0);
        }
        EntityKind::Insert(ins) => {
            let owner = common(w, ctx, e, "INSERT", owner, paper);
            let minsert = ins.cols > 1 || ins.rows > 1;
            sub(w, if minsert { "AcDbMInsertBlock" } else { "AcDbBlockReference" });
            if !ins.attribs.is_empty() {
                w.i(66, 1);
            }
            w.s(2, &ins.block);
            w.p3(10, ins.at.x, ins.at.y, ins.at.z);
            if ins.scale.x != 1.0 {
                w.f(41, ins.scale.x);
            }
            if ins.scale.y != 1.0 {
                w.f(42, ins.scale.y);
            }
            if ins.scale.z != 1.0 {
                w.f(43, ins.scale.z);
            }
            if ins.rotation != 0.0 {
                w.f(50, norm_angle(ins.rotation).to_degrees());
            }
            if minsert {
                w.i(70, ins.cols as i64);
                w.i(71, ins.rows as i64);
                w.f(44, ins.col_spacing);
                w.f(45, ins.row_spacing);
            }
            for a in &ins.attribs {
                let ae = Entity { handle: 0, props: e.props.clone(), kind: EntityKind::Point { p: Vec3::ZERO, angle: 0.0 } };
                common(w, ctx, &ae, "ATTRIB", owner, paper);
                sub(w, "AcDbText");
                text_body(w, &a.text, modern, None, 0);
                sub(w, "AcDbAttribute");
                w.s(2, &a.tag);
                w.i(70, a.invisible as i64);
                attrib_valign(w, &a.text);
            }
            if !ins.attribs.is_empty() {
                seq_item(w, ctx, "SEQEND", &e.props.layer, owner, paper, &[]);
            }
        }
        EntityKind::AttDef(a) => {
            common(w, ctx, e, "ATTDEF", owner, paper);
            sub(w, "AcDbText");
            text_body(w, &a.text, modern, None, 0);
            sub(w, "AcDbAttributeDefinition");
            w.s(3, &a.prompt);
            w.s(2, &a.tag);
            w.i(70, (a.invisible as i64) | (a.constant as i64) * 2);
            attrib_valign(w, &a.text);
        }
        EntityKind::Solid2d { pts } => {
            common(w, ctx, e, "SOLID", owner, paper);
            sub(w, "AcDbTrace");
            for (k, p) in pts.iter().enumerate() {
                w.p3(10 + k as i32, p.x, p.y, 0.0);
            }
        }
        EntityKind::Face3d { pts } => {
            common(w, ctx, e, "3DFACE", owner, paper);
            sub(w, "AcDbFace");
            for (k, p) in pts.iter().enumerate() {
                w.p3(10 + k as i32, p.x, p.y, p.z);
            }
        }
        EntityKind::Region(r) => {
            for l in &r.loops {
                let pe = Entity { handle: 0, props: e.props.clone(), kind: EntityKind::Polyline { pl: l.clone(), width: 0.0, elevation: 0.0 } };
                write_entity(w, ctx, &pe, owner, paper);
            }
        }
        EntityKind::Viewport(vp) => {
            if !modern {
                return;
            }
            common(w, ctx, e, "VIEWPORT", owner, paper);
            sub(w, "AcDbViewport");
            w.p3(10, vp.center.x, vp.center.y, 0.0);
            w.f(40, vp.width);
            w.f(41, vp.height);
            w.i(68, if vp.id == 1 { 1 } else { 2 });
            w.i(69, vp.id as i64);
            w.p2(12, vp.view_center.x, vp.view_center.y);
            w.p2(13, 0.0, 0.0);
            w.p2(14, 10.0, 10.0);
            w.p2(15, 10.0, 10.0);
            w.p3(16, 0.0, 0.0, 1.0);
            w.p3(17, 0.0, 0.0, 0.0);
            w.f(42, 50.0);
            w.f(43, 0.0);
            w.f(44, 0.0);
            w.f(45, vp.view_height);
            w.f(50, 0.0);
            w.f(51, 0.0);
            w.i(72, 1000);
            w.i(90, 32864);
            w.s(1, "");
            w.i(281, 0);
            w.i(71, 1);
            w.i(74, 0);
            w.p3(110, 0.0, 0.0, 0.0);
            w.p3(111, 1.0, 0.0, 0.0);
            w.p3(112, 0.0, 1.0, 0.0);
            w.i(79, 0);
            w.f(146, 0.0);
        }
    }
    let _ = &ctx.layer_names;
}

fn attrib_valign(w: &mut Writer, t: &Text) {
    let vc = match t.valign {
        VAlign::Baseline => 0,
        VAlign::Bottom => 1,
        VAlign::Middle => 2,
        VAlign::Top => 3,
    };
    if vc != 0 {
        w.i(74, vc);
    }
}

/// VERTEX and SEQEND records following a POLYLINE or INSERT.
fn seq_item(w: &mut Writer, ctx: &mut Ctx, kind: &str, layer: &str, owner: u64, paper: bool, subs: &[&str]) {
    w.s(0, kind);
    let h = ctx.hs.new();
    w.h(5, h);
    if ctx.v.modern() {
        w.h(330, owner);
        w.s(100, "AcDbEntity");
    }
    if paper {
        w.i(67, 1);
    }
    w.s(8, layer);
    if ctx.v.modern() {
        for s in subs {
            w.s(100, s);
        }
    }
}

/// A polyface mesh of a solid's faces (faces with holes as triangles), for R12.
fn solid_mesh(s: &crate::solid::Solid) -> Mesh3 {
    let mut faces: Vec<Vec<u32>> = Vec::new();
    for (i, f) in s.faces.iter().enumerate() {
        if f.loops.len() == 1 {
            faces.push(f.loops[0].iter().map(|&v| v as u32).collect());
        } else {
            faces.extend(s.face_triangles(i).into_iter().map(|t| t.iter().map(|&v| v as u32).collect()));
        }
    }
    Mesh3 { verts: s.verts.clone(), faces }
}
