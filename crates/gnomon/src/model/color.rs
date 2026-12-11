//! Colours: the AutoCAD Color Index (ACI) palette and true colours.

/// An entity or layer colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Color {
    #[default]
    ByLayer,
    ByBlock,
    /// Index 1–255 into the standard palette (7 is white on dark backgrounds, black on paper).
    Aci(u8),
    Rgb(u8, u8, u8),
}

impl Color {
    pub const RED: Color = Color::Aci(1);
    pub const YELLOW: Color = Color::Aci(2);
    pub const GREEN: Color = Color::Aci(3);
    pub const CYAN: Color = Color::Aci(4);
    pub const BLUE: Color = Color::Aci(5);
    pub const MAGENTA: Color = Color::Aci(6);
    pub const WHITE: Color = Color::Aci(7);

    /// RGB for display; `paper` selects the black rendering of ACI 7 on white backgrounds.
    pub fn rgb(self, paper: bool) -> (u8, u8, u8) {
        match self {
            Color::Aci(7) if paper => (0, 0, 0),
            Color::Aci(i) => ACI[i as usize],
            Color::Rgb(r, g, b) => (r, g, b),
            Color::ByLayer | Color::ByBlock => {
                if paper {
                    (0, 0, 0)
                } else {
                    (255, 255, 255)
                }
            }
        }
    }

    /// DXF group 62 value (256 ByLayer, 0 ByBlock) — true colours report their nearest ACI.
    pub fn aci_code(self) -> i16 {
        match self {
            Color::ByLayer => 256,
            Color::ByBlock => 0,
            Color::Aci(i) => i as i16,
            Color::Rgb(r, g, b) => nearest_aci(r, g, b) as i16,
        }
    }

    pub fn from_aci_code(c: i16) -> Color {
        match c {
            256 => Color::ByLayer,
            0 => Color::ByBlock,
            c => Color::Aci(c.unsigned_abs().clamp(1, 255) as u8),
        }
    }

    /// DXF group 420 value for true colours.
    pub fn true_color(self) -> Option<i32> {
        match self {
            Color::Rgb(r, g, b) => Some(((r as i32) << 16) | ((g as i32) << 8) | b as i32),
            _ => None,
        }
    }

    pub fn from_true_color(v: i32) -> Color {
        Color::Rgb(((v >> 16) & 255) as u8, ((v >> 8) & 255) as u8, (v & 255) as u8)
    }

    /// Parse a user colour: a name, an ACI number, `r,g,b`, `bylayer` or `byblock`.
    pub fn parse(s: &str) -> Option<Color> {
        let t = s.trim().to_ascii_lowercase();
        Some(match t.as_str() {
            "bylayer" => Color::ByLayer,
            "byblock" => Color::ByBlock,
            "red" => Color::RED,
            "yellow" => Color::YELLOW,
            "green" => Color::GREEN,
            "cyan" => Color::CYAN,
            "blue" => Color::BLUE,
            "magenta" => Color::MAGENTA,
            "white" | "black" => Color::WHITE,
            _ => {
                if let Some(rest) = t.strip_prefix('#') {
                    let v = i32::from_str_radix(rest, 16).ok()?;
                    return Some(Color::from_true_color(v));
                }
                let parts: Vec<&str> = t.split(',').collect();
                if parts.len() == 3 {
                    let c: Vec<u8> = parts.iter().filter_map(|p| p.trim().parse().ok()).collect();
                    if c.len() == 3 {
                        return Some(Color::Rgb(c[0], c[1], c[2]));
                    }
                    return None;
                }
                let n: u16 = t.parse().ok()?;
                if (1..=255).contains(&n) { Color::Aci(n as u8) } else { return None }
            }
        })
    }
}

/// The ACI index whose palette colour is closest to the given RGB.
pub fn nearest_aci(r: u8, g: u8, b: u8) -> u8 {
    let mut best = (1u8, i32::MAX);
    for (i, &(cr, cg, cb)) in ACI.iter().enumerate().skip(1) {
        let d = (cr as i32 - r as i32).pow(2) + (cg as i32 - g as i32).pow(2) + (cb as i32 - b as i32).pow(2);
        if d < best.1 {
            best = (i as u8, d);
        }
    }
    best.0
}

/// The standard ACI palette (index 0 is unused: it means ByBlock).
pub const ACI: [(u8, u8, u8); 256] = [
    (0, 0, 0),
    (255, 0, 0),
    (255, 255, 0),
    (0, 255, 0),
    (0, 255, 255),
    (0, 0, 255),
    (255, 0, 255),
    (255, 255, 255),
    (128, 128, 128),
    (192, 192, 192),
    (255, 0, 0),
    (255, 127, 127),
    (165, 0, 0),
    (165, 82, 82),
    (127, 0, 0),
    (127, 63, 63),
    (76, 0, 0),
    (76, 38, 38),
    (38, 0, 0),
    (38, 19, 19),
    (255, 63, 0),
    (255, 159, 127),
    (165, 41, 0),
    (165, 103, 82),
    (127, 31, 0),
    (127, 79, 63),
    (76, 19, 0),
    (76, 47, 38),
    (38, 9, 0),
    (38, 23, 19),
    (255, 127, 0),
    (255, 191, 127),
    (165, 82, 0),
    (165, 124, 82),
    (127, 63, 0),
    (127, 95, 63),
    (76, 38, 0),
    (76, 57, 38),
    (38, 19, 0),
    (38, 28, 19),
    (255, 191, 0),
    (255, 223, 127),
    (165, 124, 0),
    (165, 145, 82),
    (127, 95, 0),
    (127, 111, 63),
    (76, 57, 0),
    (76, 66, 38),
    (38, 28, 0),
    (38, 33, 19),
    (255, 255, 0),
    (255, 255, 127),
    (165, 165, 0),
    (165, 165, 82),
    (127, 127, 0),
    (127, 127, 63),
    (76, 76, 0),
    (76, 76, 38),
    (38, 38, 0),
    (38, 38, 19),
    (191, 255, 0),
    (223, 255, 127),
    (124, 165, 0),
    (145, 165, 82),
    (95, 127, 0),
    (111, 127, 63),
    (57, 76, 0),
    (66, 76, 38),
    (28, 38, 0),
    (33, 38, 19),
    (127, 255, 0),
    (191, 255, 127),
    (82, 165, 0),
    (124, 165, 82),
    (63, 127, 0),
    (95, 127, 63),
    (38, 76, 0),
    (57, 76, 38),
    (19, 38, 0),
    (28, 38, 19),
    (63, 255, 0),
    (159, 255, 127),
    (41, 165, 0),
    (103, 165, 82),
    (31, 127, 0),
    (79, 127, 63),
    (19, 76, 0),
    (47, 76, 38),
    (9, 38, 0),
    (23, 38, 19),
    (0, 255, 0),
    (127, 255, 127),
    (0, 165, 0),
    (82, 165, 82),
    (0, 127, 0),
    (63, 127, 63),
    (0, 76, 0),
    (38, 76, 38),
    (0, 38, 0),
    (19, 38, 19),
    (0, 255, 63),
    (127, 255, 159),
    (0, 165, 41),
    (82, 165, 103),
    (0, 127, 31),
    (63, 127, 79),
    (0, 76, 19),
    (38, 76, 47),
    (0, 38, 9),
    (19, 88, 23),
    (0, 255, 127),
    (127, 255, 191),
    (0, 165, 82),
    (82, 165, 124),
    (0, 127, 63),
    (63, 127, 95),
    (0, 76, 38),
    (38, 76, 57),
    (0, 38, 19),
    (19, 88, 28),
    (0, 255, 191),
    (127, 255, 223),
    (0, 165, 124),
    (82, 165, 145),
    (0, 127, 95),
    (63, 127, 111),
    (0, 76, 57),
    (38, 76, 66),
    (0, 38, 28),
    (19, 88, 88),
    (0, 255, 255),
    (127, 255, 255),
    (0, 165, 165),
    (82, 165, 165),
    (0, 127, 127),
    (63, 127, 127),
    (0, 76, 76),
    (38, 76, 76),
    (0, 38, 38),
    (19, 88, 88),
    (0, 191, 255),
    (127, 223, 255),
    (0, 124, 165),
    (82, 145, 165),
    (0, 95, 127),
    (63, 111, 127),
    (0, 57, 76),
    (38, 66, 126),
    (0, 28, 38),
    (19, 88, 88),
    (0, 127, 255),
    (127, 191, 255),
    (0, 82, 165),
    (82, 124, 165),
    (0, 63, 127),
    (63, 95, 127),
    (0, 38, 76),
    (38, 57, 126),
    (0, 19, 38),
    (19, 28, 88),
    (0, 63, 255),
    (127, 159, 255),
    (0, 41, 165),
    (82, 103, 165),
    (0, 31, 127),
    (63, 79, 127),
    (0, 19, 76),
    (38, 47, 126),
    (0, 9, 38),
    (19, 23, 88),
    (0, 0, 255),
    (127, 127, 255),
    (0, 0, 165),
    (82, 82, 165),
    (0, 0, 127),
    (63, 63, 127),
    (0, 0, 76),
    (38, 38, 126),
    (0, 0, 38),
    (19, 19, 88),
    (63, 0, 255),
    (159, 127, 255),
    (41, 0, 165),
    (103, 82, 165),
    (31, 0, 127),
    (79, 63, 127),
    (19, 0, 76),
    (47, 38, 126),
    (9, 0, 38),
    (23, 19, 88),
    (127, 0, 255),
    (191, 127, 255),
    (82, 0, 165),
    (124, 82, 165),
    (63, 0, 127),
    (95, 63, 127),
    (38, 0, 76),
    (57, 38, 126),
    (19, 0, 38),
    (28, 19, 88),
    (191, 0, 255),
    (223, 127, 255),
    (124, 0, 165),
    (145, 82, 165),
    (95, 0, 127),
    (111, 63, 127),
    (57, 0, 76),
    (66, 38, 76),
    (28, 0, 38),
    (88, 19, 88),
    (255, 0, 255),
    (255, 127, 255),
    (165, 0, 165),
    (165, 82, 165),
    (127, 0, 127),
    (127, 63, 127),
    (76, 0, 76),
    (76, 38, 76),
    (38, 0, 38),
    (88, 19, 88),
    (255, 0, 191),
    (255, 127, 223),
    (165, 0, 124),
    (165, 82, 145),
    (127, 0, 95),
    (127, 63, 111),
    (76, 0, 57),
    (76, 38, 66),
    (38, 0, 28),
    (88, 19, 88),
    (255, 0, 127),
    (255, 127, 191),
    (165, 0, 82),
    (165, 82, 124),
    (127, 0, 63),
    (127, 63, 95),
    (76, 0, 38),
    (76, 38, 57),
    (38, 0, 19),
    (88, 19, 28),
    (255, 0, 63),
    (255, 127, 159),
    (165, 0, 41),
    (165, 82, 103),
    (127, 0, 31),
    (127, 63, 79),
    (76, 0, 19),
    (76, 38, 47),
    (38, 0, 9),
    (88, 19, 23),
    (0, 0, 0),
    (101, 101, 101),
    (102, 102, 102),
    (153, 153, 153),
    (204, 204, 204),
    (255, 255, 255),
];
