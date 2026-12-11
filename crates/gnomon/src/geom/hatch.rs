//! Hatch patterns and fill-line generation.
//!
//! Patterns use the PAT file model: each family is a set of parallel lines
//! through an origin, repeated by an offset (shift along the line, spacing across
//! it), drawn with an optional dash sequence. Fill lines are clipped to a region
//! exactly against its line and arc segments with the even–odd rule.

use super::polyline::Seg;
use super::region::Region;
use crate::math::*;
use std::f64::consts::PI;

#[derive(Clone, Debug, PartialEq)]
pub struct PatternLine {
    /// Angle of the lines in degrees.
    pub angle: f64,
    pub origin: Vec2,
    /// (shift along the line, spacing between lines).
    pub delta: Vec2,
    /// Dash lengths: positive draws, negative skips, zero is a dot. Empty is a solid line.
    pub dashes: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub name: String,
    pub description: String,
    pub lines: Vec<PatternLine>,
}

impl Pattern {
    /// Parse every pattern in a PAT file.
    pub fn parse_pat(text: &str) -> Vec<Pattern> {
        let mut out: Vec<Pattern> = Vec::new();
        for raw in text.lines() {
            let line = raw.split(';').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix('*') {
                let (name, desc) = rest.split_once(',').unwrap_or((rest, ""));
                out.push(Pattern { name: name.trim().to_uppercase(), description: desc.trim().to_string(), lines: Vec::new() });
                continue;
            }
            let nums: Vec<f64> = line.split(',').filter_map(|t| t.trim().parse().ok()).collect();
            if nums.len() < 5 {
                continue;
            }
            if let Some(p) = out.last_mut() {
                p.lines.push(PatternLine { angle: nums[0], origin: v2(nums[1], nums[2]), delta: v2(nums[3], nums[4]), dashes: nums[5..].to_vec() });
            }
        }
        out
    }

    pub fn builtin(name: &str) -> Option<Pattern> {
        builtin_patterns().into_iter().find(|p| p.name.eq_ignore_ascii_case(name))
    }

    pub fn is_solid(&self) -> bool {
        self.name.eq_ignore_ascii_case("SOLID")
    }
}

/// The patterns shipped with gnomon (metric spacing in drawing units).
pub const BUILTIN_PAT: &str = "\
*SOLID, Solid fill
*LINE, Parallel horizontal lines
0, 0,0, 0,3.175
*NET, Horizontal and vertical grid
0, 0,0, 0,3.175
90, 0,0, 0,3.175
*ANSI31, ANSI iron, brick, stone masonry
45, 0,0, 0,3.175
*ANSI32, ANSI steel
45, 0,0, 0,9.525
45, 4.490128053,0, 0,9.525
*ANSI33, ANSI bronze, brass, copper
45, 0,0, 0,6.35
45, 4.490128053,0, 6.35,6.35, 3.175,-1.5875
*ANSI34, ANSI plastic, rubber
45, 0,0, 0,19.05
45, 4.490128053,0, 0,19.05
45, 8.980256106,0, 0,19.05
45, 13.470384159,0, 0,19.05
*ANSI35, ANSI fire brick, refractory material
45, 0,0, 0,6.35
45, 4.490128053,0, 0,6.35, 7.9375,-1.5875,0,-1.5875
*ANSI36, ANSI marble, slate, glass
45, 0,0, 5.55625,3.175, 7.9375,-1.5875,0,-1.5875
*ANSI37, ANSI lead, zinc, magnesium, sound/heat/electric insulation
45, 0,0, 0,3.175
135, 0,0, 0,3.175
*ANSI38, ANSI aluminum
45, 0,0, 0,3.175
135, 0,0, 6.35,3.175, 7.9375,-4.7625
*DASH, Dashed lines
0, 0,0, 3.175,3.175, 3.175,-3.175
*DOTS, A series of dots
0, 0,0, 0.79375,1.5875, 0,-1.5875
*CROSS, A series of crosses
0, 0,0, 6.35,6.35, 3.175,-9.525
90, 1.5875,-1.5875, 6.35,6.35, 3.175,-9.525
*BRICK, Brick or masonry-type surface
0, 0,0, 0,6.35
90, 0,0, 6.35,6.35, 6.35,-6.35
90, 6.35,0, 6.35,6.35, -6.35,6.35
*SQUARE, Small aligned squares
0, 0,0, 0,3.175, 3.175,-3.175
90, 0,0, 0,3.175, 3.175,-3.175
*ZIGZAG, Staircase effect
0, 0,0, 3.175,3.175, 3.175,-3.175
90, 3.175,0, 3.175,3.175, 3.175,-3.175
";

pub fn builtin_patterns() -> Vec<Pattern> {
    Pattern::parse_pat(BUILTIN_PAT)
}

/// A generated hatch stroke (a dot when `a == b`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub a: Vec2,
    pub b: Vec2,
}

/// Generate the strokes of `pattern` filling `region`, with the hatch's scale, rotation (radians)
/// and pattern origin.
pub fn hatch_strokes(region: &Region, pattern: &Pattern, scale: f64, rotation: f64, base: Vec2) -> Vec<Stroke> {
    let mut out = Vec::new();
    if pattern.is_solid() || region.is_empty() {
        return out;
    }
    let segs: Vec<Seg> = region.loops.iter().flat_map(|l| l.segs().collect::<Vec<_>>()).collect();
    for pl in &pattern.lines {
        let ang = rad(pl.angle) + rotation;
        let to_world = Xform2::translate(base) * Xform2::rotate(rotation) * Xform2::scale(scale, scale);
        let origin = to_world.apply(pl.origin);
        let u = Vec2::from_angle(ang);
        let v = u.perp();
        // Offset between successive lines, in world units, along u and v.
        let d = pl.delta.rotate(ang) * scale; // delta given in the line's own frame
        let shift = d.dot(u);
        let spacing = d.dot(v);
        if spacing.abs() < 1e-12 {
            continue;
        }
        let dashes: Vec<f64> = pl.dashes.iter().map(|x| x * scale).collect();
        // Rotate the boundary into the line frame: lines become y = c.
        let frame = Xform2::rotate(-ang) * Xform2::translate(-origin);
        let local: Vec<Seg> = segs.iter().filter_map(|s| s.transform(&frame)).collect();
        let pieces = monotone_pieces(&local);
        let bb = pieces.iter().fold(Bbox2::EMPTY, |b, p| b.union(&p.bbox()));
        if bb.is_empty() {
            continue;
        }
        let k0 = (bb.min.y / spacing).min(bb.max.y / spacing).floor() as i64;
        let k1 = (bb.min.y / spacing).max(bb.max.y / spacing).ceil() as i64;
        if k1 - k0 > 200_000 {
            continue; // pattern far too dense for this area
        }
        let back = frame.inverse().unwrap();
        for k in k0..=k1 {
            let c = k as f64 * spacing;
            let mut xs = crossings(&pieces, c);
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            // Dash phase origin on this line, in the line frame.
            let phase0 = k as f64 * shift;
            for w in xs.chunks(2) {
                if w.len() < 2 || w[1] - w[0] <= 1e-12 {
                    continue;
                }
                emit_dashes(w[0], w[1], c, phase0, &dashes, &back, &mut out);
            }
        }
    }
    out
}

fn emit_dashes(x0: f64, x1: f64, y: f64, phase0: f64, dashes: &[f64], back: &Xform2, out: &mut Vec<Stroke>) {
    let p = |x: f64| back.apply(v2(x, y));
    if dashes.is_empty() {
        out.push(Stroke { a: p(x0), b: p(x1) });
        return;
    }
    let period: f64 = dashes.iter().map(|d| d.abs()).sum();
    if period <= 1e-12 {
        out.push(Stroke { a: p(x0), b: p(x1) });
        return;
    }
    // Start at the pattern repetition at or before x0.
    let n0 = ((x0 - phase0) / period).floor();
    let mut x = phase0 + n0 * period;
    let mut guard = 0;
    while x < x1 && guard < 1_000_000 {
        for &d in dashes {
            let len = d.abs();
            if d > 0.0 {
                let (a, b) = (x.max(x0), (x + len).min(x1));
                if b > a {
                    out.push(Stroke { a: p(a), b: p(b) });
                }
            } else if d == 0.0 && x >= x0 && x <= x1 {
                out.push(Stroke { a: p(x), b: p(x) });
            }
            x += len;
            if x >= x1 {
                break;
            }
        }
        guard += 1;
    }
}

/// Split arcs at their top and bottom so every piece is monotone in y.
fn monotone_pieces(segs: &[Seg]) -> Vec<Seg> {
    let mut out = Vec::new();
    for s in segs {
        match s {
            Seg::Line(_) => out.push(*s),
            Seg::Arc(a) => {
                let mut cuts: Vec<f64> = Vec::new();
                for base in [PI / 2.0, 3.0 * PI / 2.0] {
                    let t = a.param_of_angle(base);
                    if t > 1e-12 && t < 1.0 - 1e-12 {
                        cuts.push(t);
                    }
                    // A full or near-full arc may contain the angle twice after wrapping.
                    let period = 2.0 * PI / a.sweep.abs();
                    let t2 = t + period;
                    if t2 > 1e-12 && t2 < 1.0 - 1e-12 {
                        cuts.push(t2);
                    }
                }
                cuts.sort_by(|x, y| x.partial_cmp(y).unwrap());
                let mut t0 = 0.0;
                for t in cuts {
                    out.push(Seg::Arc(a.sub(t0, t)));
                    t0 = t;
                }
                out.push(Seg::Arc(a.sub(t0, 1.0)));
            }
        }
    }
    out
}

/// x positions where the horizontal line y = c crosses monotone pieces (half-open rule:
/// a vertex exactly on the line counts as above it).
fn crossings(pieces: &[Seg], c: f64) -> Vec<f64> {
    let mut xs = Vec::new();
    for s in pieces {
        let (p0, p1) = (s.start(), s.end());
        let above0 = p0.y >= c;
        let above1 = p1.y >= c;
        if above0 == above1 {
            continue;
        }
        match s {
            Seg::Line(_) => {
                let t = (c - p0.y) / (p1.y - p0.y);
                xs.push(p0.x + (p1.x - p0.x) * t);
            }
            Seg::Arc(a) => {
                let dy = c - a.c.y;
                let h = (a.r * a.r - dy * dy).max(0.0).sqrt();
                // Monotone piece: it lies entirely on one side of the vertical through the centre.
                let mid = s.at(0.5);
                let x = if mid.x >= a.c.x { a.c.x + h } else { a.c.x - h };
                xs.push(x);
            }
        }
    }
    xs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::polyline::Polyline2;

    fn total_len(s: &[Stroke]) -> f64 {
        s.iter().map(|k| k.a.dist(k.b)).sum()
    }

    #[test]
    fn builtins_parse() {
        let pats = builtin_patterns();
        assert!(pats.len() >= 15);
        let a31 = Pattern::builtin("ansi31").unwrap();
        assert_eq!(a31.lines.len(), 1);
        assert_eq!(a31.lines[0].angle, 45.0);
        assert!(Pattern::builtin("solid").unwrap().is_solid());
    }

    #[test]
    fn line_hatch_length_equals_area_over_spacing() {
        // For a solid-line pattern, total stroke length ≈ area / spacing (exact for a rectangle aligned
        // with the lines when the spacing divides the height).
        let r = Region::rect(v2(0.0, 0.0), v2(100.0, 50.0));
        let pat = Pattern { name: "T".into(), description: String::new(), lines: vec![PatternLine { angle: 0.0, origin: v2(0.0, 0.5), delta: v2(0.0, 1.0), dashes: vec![] }] };
        let s = hatch_strokes(&r, &pat, 1.0, 0.0, Vec2::ZERO);
        assert_eq!(s.len(), 50);
        assert!((total_len(&s) - 5000.0).abs() < 1e-9);
    }

    #[test]
    fn rotated_hatch_on_circle_with_hole() {
        // Lines at 45° with spacing h over an annulus: length → area / h as h → 0.
        let ring = Region::circle(v2(3.0, -2.0), 10.0).subtract(&Region::circle(v2(3.0, -2.0), 4.0), 1e-9);
        let area = ring.area();
        let pat = Pattern::builtin("ANSI31").unwrap();
        let s = hatch_strokes(&ring, &pat, 0.05, 0.0, Vec2::ZERO);
        let spacing = 3.175 * 0.05;
        let rel = (total_len(&s) * spacing - area).abs() / area;
        assert!(rel < 2e-3, "rel {rel}");
        // Every stroke's midpoint lies inside the region and endpoints on/inside.
        for k in &s {
            assert!(ring.contains(k.a.mid(k.b)));
        }
    }

    #[test]
    fn dashes_and_dots() {
        let r = Region::rect(v2(0.0, 0.0), v2(10.0, 1.0));
        let pat = Pattern { name: "D".into(), description: String::new(), lines: vec![PatternLine { angle: 0.0, origin: v2(0.0, 0.5), delta: v2(0.0, 10.0), dashes: vec![1.0, -1.0] }] };
        let s = hatch_strokes(&r, &pat, 1.0, 0.0, Vec2::ZERO);
        assert_eq!(s.len(), 5);
        assert!((total_len(&s) - 5.0).abs() < 1e-12);
        let dots = Pattern { name: "P".into(), description: String::new(), lines: vec![PatternLine { angle: 0.0, origin: v2(0.0, 0.5), delta: v2(0.0, 10.0), dashes: vec![0.0, -2.0] }] };
        let d = hatch_strokes(&r, &dots, 1.0, 0.0, Vec2::ZERO);
        assert_eq!(d.len(), 5); // x = 0, 2, 4, 6, 8 (a dot exactly on the far boundary is dropped)
    }

    #[test]
    fn vertex_on_line_counted_once() {
        // A diamond whose left/right vertices lie exactly on a hatch line.
        let d = Region::from_loops(vec![Polyline2::from_points(&[v2(0.0, 0.0), v2(2.0, -1.0), v2(4.0, 0.0), v2(2.0, 1.0)], true)]);
        let pat = Pattern { name: "T".into(), description: String::new(), lines: vec![PatternLine { angle: 0.0, origin: v2(0.0, 0.0), delta: v2(0.0, 0.5), dashes: vec![] }] };
        let s = hatch_strokes(&d, &pat, 1.0, 0.0, Vec2::ZERO);
        let on_axis: Vec<&Stroke> = s.iter().filter(|k| k.a.y.abs() < 1e-12).collect();
        assert_eq!(on_axis.len(), 1);
        assert!((on_axis[0].a.dist(on_axis[0].b) - 4.0).abs() < 1e-12);
    }
}
