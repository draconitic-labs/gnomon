//! The drawing database: entities in model space, block definitions, paper-space
//! layouts, and the symbol tables (layers, linetypes, text and dimension styles).

pub mod color;
pub mod dim;
pub mod entity;
pub mod explode;
pub mod font;
pub mod tables;
pub mod units;

pub use color::Color;
pub use entity::*;
pub use tables::*;

use crate::math::*;

/// Drawing-wide settings (the subset of AutoCAD header variables gnomon uses).
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    /// Current layer, colour, linetype, lineweight for new entities.
    pub clayer: String,
    pub cecolor: Color,
    pub celtype: String,
    pub celweight: i16,
    pub ltscale: f64,
    /// Drawing units (INSUNITS): 4 millimetres, 1 inches, 6 metres, 0 unitless.
    pub insunits: i16,
    /// 0 imperial, 1 metric (MEASUREMENT).
    pub measurement: i16,
    pub lunits: u8,
    pub luprec: u8,
    pub aunits: u8,
    pub auprec: u8,
    pub textsize: f64,
    pub textstyle: String,
    pub dimstyle: String,
    pub filletrad: f64,
    pub chamfera: f64,
    pub chamferb: f64,
    pub pdmode: i16,
    pub pdsize: f64,
    pub insbase: Vec3,
    pub limmin: Vec2,
    pub limmax: Vec2,
    /// Keep text readable when mirroring (MIRRTEXT 0).
    pub mirrtext: bool,
    pub offsetdist: f64,
    pub offsetgaptype: i16,
}

impl Default for Header {
    fn default() -> Self {
        Header {
            clayer: "0".into(),
            cecolor: Color::ByLayer,
            celtype: "ByLayer".into(),
            celweight: -1,
            ltscale: 1.0,
            insunits: 4,
            measurement: 1,
            lunits: 2,
            luprec: 4,
            aunits: 0,
            auprec: 0,
            textsize: 2.5,
            textstyle: "Standard".into(),
            dimstyle: "Standard".into(),
            filletrad: 0.0,
            chamfera: 0.0,
            chamferb: 0.0,
            pdmode: 0,
            pdsize: 0.0,
            insbase: Vec3::ZERO,
            limmin: v2(0.0, 0.0),
            limmax: v2(420.0, 297.0),
            mirrtext: false,
            offsetdist: 1.0,
            offsetgaptype: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub header: Header,
    pub layers: Vec<Layer>,
    pub linetypes: Vec<Linetype>,
    pub text_styles: Vec<TextStyle>,
    pub dim_styles: Vec<DimStyle>,
    pub blocks: Vec<Block>,
    /// Model space.
    pub entities: Vec<Entity>,
    pub layouts: Vec<Layout>,
    pub next_handle: Handle,
}

impl Default for Drawing {
    fn default() -> Self {
        Drawing::new()
    }
}

/// Where an entity lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Model,
    Layout(usize),
}

impl Drawing {
    pub fn new() -> Drawing {
        let mut d = Drawing {
            header: Header::default(),
            layers: vec![Layer::new("0"), Layer { color: Color::Aci(8), ..Layer::new("Defpoints") }],
            linetypes: tables::standard_linetypes(),
            text_styles: vec![TextStyle::standard()],
            dim_styles: vec![DimStyle::standard()],
            blocks: Vec::new(),
            entities: Vec::new(),
            layouts: vec![Layout::new("Layout1", 420.0, 297.0)],
            next_handle: 0x100,
        };
        d.layers[1].plot = false;
        d
    }

    pub fn new_handle(&mut self) -> Handle {
        let h = self.next_handle;
        self.next_handle += 1;
        h
    }

    /// Add an entity to model space with the current properties where it has defaults; returns its handle.
    pub fn add(&mut self, mut e: Entity) -> Handle {
        if e.props == Props::default() {
            e.props = self.current_props();
        }
        e.handle = self.new_handle();
        let h = e.handle;
        self.ensure_layer(&e.props.layer.clone());
        self.entities.push(e);
        h
    }

    /// Add with explicit properties kept as given.
    pub fn add_raw(&mut self, mut e: Entity) -> Handle {
        e.handle = self.new_handle();
        let h = e.handle;
        self.ensure_layer(&e.props.layer.clone());
        self.entities.push(e);
        h
    }

    pub fn current_props(&self) -> Props {
        Props {
            layer: self.header.clayer.clone(),
            color: self.header.cecolor,
            linetype: self.header.celtype.clone(),
            lineweight: self.header.celweight,
            ltscale: 1.0,
            invisible: false,
        }
    }

    pub fn layer(&self, name: &str) -> Option<&Layer> {
        self.layers.iter().find(|l| l.name.eq_ignore_ascii_case(name))
    }

    pub fn layer_mut(&mut self, name: &str) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.name.eq_ignore_ascii_case(name))
    }

    pub fn ensure_layer(&mut self, name: &str) -> &mut Layer {
        if self.layer(name).is_none() {
            self.layers.push(Layer::new(name));
        }
        self.layer_mut(name).unwrap()
    }

    pub fn linetype(&self, name: &str) -> Option<&Linetype> {
        self.linetypes.iter().find(|l| l.name.eq_ignore_ascii_case(name))
    }

    pub fn text_style(&self, name: &str) -> &TextStyle {
        self.text_styles.iter().find(|s| s.name.eq_ignore_ascii_case(name)).unwrap_or(&self.text_styles[0])
    }

    pub fn dim_style(&self, name: &str) -> &DimStyle {
        self.dim_styles.iter().find(|s| s.name.eq_ignore_ascii_case(name)).unwrap_or(&self.dim_styles[0])
    }

    pub fn block(&self, name: &str) -> Option<&Block> {
        self.blocks.iter().find(|b| b.name.eq_ignore_ascii_case(name))
    }

    pub fn block_mut(&mut self, name: &str) -> Option<&mut Block> {
        self.blocks.iter_mut().find(|b| b.name.eq_ignore_ascii_case(name))
    }

    /// Define (or redefine) a block.
    pub fn define_block(&mut self, name: &str, base: Vec2, mut entities: Vec<Entity>) {
        for e in entities.iter_mut() {
            e.handle = self.new_handle();
        }
        let handle = self.new_handle();
        if let Some(b) = self.block_mut(name) {
            b.base = base.to3(0.0);
            b.entities = entities;
        } else {
            self.blocks.push(Block { name: name.into(), base: base.to3(0.0), entities, description: String::new(), handle, anonymous: false });
        }
    }

    pub fn entities_in(&self, space: Space) -> &Vec<Entity> {
        match space {
            Space::Model => &self.entities,
            Space::Layout(i) => &self.layouts[i].entities,
        }
    }

    pub fn find(&self, h: Handle) -> Option<&Entity> {
        self.entities.iter().find(|e| e.handle == h)
    }

    pub fn find_mut(&mut self, h: Handle) -> Option<&mut Entity> {
        self.entities.iter_mut().find(|e| e.handle == h)
    }

    pub fn remove(&mut self, h: Handle) -> Option<Entity> {
        let i = self.entities.iter().position(|e| e.handle == h)?;
        Some(self.entities.remove(i))
    }

    /// Effective layer of an entity (missing layers behave like layer 0).
    pub fn entity_layer(&self, e: &Entity) -> &Layer {
        self.layer(&e.props.layer).unwrap_or(&self.layers[0])
    }

    pub fn is_visible(&self, e: &Entity) -> bool {
        !e.props.invisible && self.entity_layer(e).visible()
    }

    /// Bounding box of one entity, with blocks expanded.
    pub fn entity_bbox(&self, e: &Entity) -> Bbox2 {
        let mut b = Bbox2::EMPTY;
        for s in explode::expand(self, e, &Xform2::IDENTITY, 0) {
            b = b.union(&explode::simple_bbox(&s));
        }
        b
    }

    /// Extents of visible model-space geometry.
    pub fn extents(&self) -> Bbox2 {
        let mut b = Bbox2::EMPTY;
        for e in &self.entities {
            if self.is_visible(e) && !matches!(e.kind, EntityKind::XLine { .. } | EntityKind::Ray { .. }) {
                b = b.union(&self.entity_bbox(e));
            }
        }
        b
    }

    /// Delete unused layers, linetypes, styles and blocks (PURGE). Returns how many were removed.
    pub fn purge(&mut self) -> usize {
        let mut used_layers: Vec<String> = vec!["0".into(), "defpoints".into(), self.header.clayer.to_ascii_lowercase()];
        let mut used_blocks: Vec<String> = Vec::new();
        let mut used_lt: Vec<String> = vec!["byblock".into(), "bylayer".into(), "continuous".into()];
        let visit = |e: &Entity, ul: &mut Vec<String>, ub: &mut Vec<String>, ult: &mut Vec<String>| {
            ul.push(e.props.layer.to_ascii_lowercase());
            ult.push(e.props.linetype.to_ascii_lowercase());
            if let EntityKind::Insert(i) = &e.kind {
                ub.push(i.block.to_ascii_lowercase());
            }
        };
        for e in self.entities.iter().chain(self.layouts.iter().flat_map(|l| l.entities.iter())) {
            visit(e, &mut used_layers, &mut used_blocks, &mut used_lt);
        }
        // Blocks referenced from used blocks are used too.
        loop {
            let before = used_blocks.len();
            for b in &self.blocks {
                if used_blocks.contains(&b.name.to_ascii_lowercase()) {
                    for e in &b.entities {
                        visit(e, &mut used_layers, &mut used_blocks, &mut used_lt);
                    }
                }
            }
            used_blocks.sort();
            used_blocks.dedup();
            if used_blocks.len() == before {
                break;
            }
        }
        for l in &self.layers {
            used_lt.push(l.linetype.to_ascii_lowercase());
        }
        let n0 = self.layers.len() + self.blocks.len() + self.linetypes.len();
        self.layers.retain(|l| used_layers.contains(&l.name.to_ascii_lowercase()));
        self.blocks.retain(|b| used_blocks.contains(&b.name.to_ascii_lowercase()));
        self.linetypes.retain(|l| used_lt.contains(&l.name.to_ascii_lowercase()));
        n0 - (self.layers.len() + self.blocks.len() + self.linetypes.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_assigns_handles_and_current_layer() {
        let mut d = Drawing::new();
        d.header.clayer = "Walls".into();
        let h1 = d.add(Entity::line(v2(0.0, 0.0), v2(10.0, 0.0)));
        let h2 = d.add(Entity::circle(v2(5.0, 5.0), 2.0));
        assert_ne!(h1, h2);
        assert_eq!(d.find(h1).unwrap().props.layer, "Walls");
        assert!(d.layer("walls").is_some());
        let b = d.extents();
        assert!(b.min.approx_eq(v2(0.0, 0.0), 1e-12) && b.max.approx_eq(v2(10.0, 7.0), 1e-12));
    }

    #[test]
    fn block_extents_and_purge() {
        let mut d = Drawing::new();
        d.define_block("BOLT", v2(0.0, 0.0), vec![Entity::circle(v2(0.0, 0.0), 1.0)]);
        d.define_block("UNUSED", v2(0.0, 0.0), vec![Entity::circle(v2(0.0, 0.0), 1.0)]);
        let mut ins = Insert::new("BOLT", v2(10.0, 10.0));
        ins.scale = v3(2.0, 2.0, 1.0);
        d.add(Entity::new(EntityKind::Insert(Box::new(ins))));
        let b = d.extents();
        assert!(b.min.approx_eq(v2(8.0, 8.0), 1e-9) && b.max.approx_eq(v2(12.0, 12.0), 1e-9), "{b:?}");
        d.ensure_layer("Empty");
        let removed = d.purge();
        assert!(removed >= 2);
        assert!(d.block("BOLT").is_some() && d.block("UNUSED").is_none() && d.layer("Empty").is_none());
    }
}
