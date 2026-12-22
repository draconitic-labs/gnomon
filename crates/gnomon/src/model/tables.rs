//! Symbol tables: layers, linetypes, text styles, dimension styles, blocks and layouts.

use super::color::Color;
use super::entity::Entity;
use crate::math::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub name: String,
    pub color: Color,
    pub linetype: String,
    /// Hundredths of a millimetre; -3 is the default weight.
    pub lineweight: i16,
    pub on: bool,
    pub frozen: bool,
    pub locked: bool,
    pub plot: bool,
}

impl Layer {
    pub fn new(name: &str) -> Layer {
        Layer { name: name.to_string(), color: Color::WHITE, linetype: "Continuous".into(), lineweight: -3, on: true, frozen: false, locked: false, plot: true }
    }
    pub fn visible(&self) -> bool {
        self.on && !self.frozen
    }
}

/// A linetype: a repeating sequence of dashes (positive), gaps (negative) and dots (zero), in drawing units.
#[derive(Clone, Debug, PartialEq)]
pub struct Linetype {
    pub name: String,
    pub description: String,
    pub pattern: Vec<f64>,
}

impl Linetype {
    pub fn continuous() -> Linetype {
        Linetype { name: "Continuous".into(), description: "Solid line".into(), pattern: vec![] }
    }
    pub fn length(&self) -> f64 {
        self.pattern.iter().map(|x| x.abs()).sum()
    }
    pub fn is_continuous(&self) -> bool {
        self.pattern.is_empty() || self.pattern.iter().all(|&x| x > 0.0)
    }
}

/// The linetypes every new drawing has (metric lengths, in millimetres at LTSCALE 1).
pub fn standard_linetypes() -> Vec<Linetype> {
    let lt = |n: &str, d: &str, p: &[f64]| Linetype { name: n.into(), description: d.into(), pattern: p.to_vec() };
    vec![
        lt("ByBlock", "", &[]),
        lt("ByLayer", "", &[]),
        Linetype::continuous(),
        lt("DASHED", "Dashed __ __ __ __", &[12.0, -6.0]),
        lt("HIDDEN", "Hidden _ _ _ _ _ _", &[6.0, -3.0]),
        lt("CENTER", "Center ____ _ ____ _", &[32.0, -6.0, 6.0, -6.0]),
        lt("PHANTOM", "Phantom _____ _ _ _____", &[30.0, -6.0, 6.0, -6.0, 6.0, -6.0]),
        lt("DOT", "Dot . . . . . . .", &[0.0, -6.0]),
        lt("DASHDOT", "Dash dot __ . __ . __", &[12.0, -6.0, 0.0, -6.0]),
        lt("DIVIDE", "Divide ____ . . ____", &[12.0, -6.0, 0.0, -6.0, 0.0, -6.0]),
        lt("BORDER", "Border __ __ . __ __", &[12.0, -6.0, 12.0, -6.0, 0.0, -6.0]),
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub name: String,
    /// Fixed height; 0 lets each text choose.
    pub height: f64,
    pub width_factor: f64,
    pub oblique: f64,
    pub font: String,
}

impl TextStyle {
    pub fn standard() -> TextStyle {
        TextStyle { name: "Standard".into(), height: 0.0, width_factor: 1.0, oblique: 0.0, font: "txt".into() }
    }
}

/// Arrowhead shapes for dimensions and leaders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Arrow {
    #[default]
    ClosedFilled,
    Closed,
    Open,
    Oblique,
    Dot,
    None,
}

impl Arrow {
    pub fn dxf_name(self) -> &'static str {
        match self {
            Arrow::ClosedFilled => "",
            Arrow::Closed => "_CLOSEDBLANK",
            Arrow::Open => "_OPEN",
            Arrow::Oblique => "_OBLIQUE",
            Arrow::Dot => "_DOT",
            Arrow::None => "_NONE",
        }
    }
    pub fn from_dxf_name(s: &str) -> Arrow {
        match s.trim().to_ascii_uppercase().trim_start_matches('_') {
            "" | "CLOSEDFILLED" => Arrow::ClosedFilled,
            "CLOSEDBLANK" | "CLOSED" => Arrow::Closed,
            "OPEN" | "OPEN30" | "OPEN90" => Arrow::Open,
            "OBLIQUE" | "ARCHTICK" => Arrow::Oblique,
            "DOT" | "DOTSMALL" | "DOTBLANK" => Arrow::Dot,
            "NONE" => Arrow::None,
            _ => Arrow::ClosedFilled,
        }
    }
}

/// Dimension style variables (names follow AutoCAD's DIM* system variables).
#[derive(Clone, Debug, PartialEq)]
pub struct DimStyle {
    pub name: String,
    pub dimscale: f64,
    pub dimasz: f64,
    pub dimexo: f64,
    pub dimexe: f64,
    pub dimtxt: f64,
    pub dimgap: f64,
    pub dimcen: f64,
    pub dimtsz: f64,
    /// Text above the dimension line (true) or centred in a break (false).
    pub dimtad: bool,
    /// Text inside extension lines drawn horizontal (true) or aligned (false).
    pub dimtih: bool,
    pub dimtoh: bool,
    pub dimdec: u8,
    /// 1 scientific, 2 decimal, 3 engineering, 4 architectural, 5 fractional.
    pub dimlunit: u8,
    pub dimdsep: char,
    /// Zero suppression bit flags (8 trailing zeros, 4 leading zeros).
    pub dimzin: u8,
    pub dimpost: String,
    pub dimlfac: f64,
    pub dimrnd: f64,
    /// 0 decimal degrees, 1 degrees/minutes/seconds, 2 grads, 3 radians.
    pub dimaunit: u8,
    pub dimadec: u8,
    pub dimblk: Arrow,
    pub dimclrd: Color,
    pub dimclre: Color,
    pub dimclrt: Color,
    pub dimtxsty: String,
}

impl DimStyle {
    /// Metric defaults in the manner of ISO-25.
    pub fn standard() -> DimStyle {
        DimStyle {
            name: "Standard".into(),
            dimscale: 1.0,
            dimasz: 2.5,
            dimexo: 0.625,
            dimexe: 1.25,
            dimtxt: 2.5,
            dimgap: 0.625,
            dimcen: 2.5,
            dimtsz: 0.0,
            dimtad: true,
            dimtih: false,
            dimtoh: false,
            dimdec: 2,
            dimlunit: 2,
            dimdsep: '.',
            dimzin: 8,
            dimpost: String::new(),
            dimlfac: 1.0,
            dimrnd: 0.0,
            dimaunit: 0,
            dimadec: 0,
            dimblk: Arrow::ClosedFilled,
            dimclrd: Color::ByBlock,
            dimclre: Color::ByBlock,
            dimclrt: Color::ByBlock,
            dimtxsty: "Standard".into(),
        }
    }
    pub fn s(&self, v: f64) -> f64 {
        v * if self.dimscale > 0.0 { self.dimscale } else { 1.0 }
    }
}

/// A block definition.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Block {
    pub name: String,
    pub base: Vec3,
    pub entities: Vec<Entity>,
    pub description: String,
    pub handle: u64,
    /// True for generated blocks (dimension geometry); written but not listed to users.
    pub anonymous: bool,
}

/// A paper-space viewport onto model space.
#[derive(Clone, Debug, PartialEq)]
pub struct Viewport {
    /// Centre and size on the sheet, in the layout's units.
    pub center: Vec2,
    pub width: f64,
    pub height: f64,
    /// The model point shown at the viewport centre.
    pub view_center: Vec2,
    /// Model units shown across the viewport height (scale = height / view_height).
    pub view_height: f64,
    pub frozen_layers: Vec<String>,
    pub locked: bool,
}

impl Viewport {
    pub fn scale(&self) -> f64 {
        self.height / self.view_height
    }
    /// Map model coordinates into sheet coordinates.
    pub fn model_to_paper(&self) -> Xform2 {
        let s = self.scale();
        Xform2::translate(self.center) * Xform2::scale(s, s) * Xform2::translate(-self.view_center)
    }
    pub fn paper_rect(&self) -> Bbox2 {
        Bbox2::new(self.center - v2(self.width / 2.0, self.height / 2.0), self.center + v2(self.width / 2.0, self.height / 2.0))
    }
}

/// A paper-space layout: a sheet with viewports and its own entities (title block, notes).
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub name: String,
    /// Sheet size in millimetres.
    pub paper: Vec2,
    /// Millimetres per unit of the layout's viewports and entities: 1, or 25.4 for an inch layout.
    pub unit: f64,
    pub margins: f64,
    pub viewports: Vec<Viewport>,
    pub entities: Vec<Entity>,
    pub handle: u64,
    pub block_handle: u64,
}

impl Layout {
    pub fn new(name: &str, w: f64, h: f64) -> Layout {
        Layout { name: name.into(), paper: v2(w, h), unit: 1.0, margins: 10.0, viewports: Vec::new(), entities: Vec::new(), handle: 0, block_handle: 0 }
    }
}

/// ISO 216 and ANSI sheet sizes, landscape, in millimetres.
pub fn paper_size(name: &str) -> Option<Vec2> {
    Some(match name.to_ascii_uppercase().as_str() {
        "A0" => v2(1189.0, 841.0),
        "A1" => v2(841.0, 594.0),
        "A2" => v2(594.0, 420.0),
        "A3" => v2(420.0, 297.0),
        "A4" => v2(297.0, 210.0),
        "LETTER" | "ANSI-A" => v2(279.4, 215.9),
        "TABLOID" | "ANSI-B" => v2(431.8, 279.4),
        "ANSI-C" => v2(558.8, 431.8),
        "ANSI-D" => v2(863.6, 558.8),
        _ => return None,
    })
}
