//! The plane geometry kernel: curves, intersections, offsets, editing operations, regions and hatching.

pub mod curve;
pub mod edit;
pub mod hatch;
pub mod intersect;
pub mod nurbs;
pub mod offset;
pub mod polyline;
pub mod prim;
pub mod quad;
pub mod region;

pub use curve::Curve2;
pub use edit::{Corner, break_between, chamfer, chamfer_polyline, divide, extend, fillet, fillet_polyline, join, lengthen, measure, trim};
pub use hatch::{Pattern, PatternLine, Stroke, hatch_strokes};
pub use intersect::{Hit, intersect, intersect_ext, self_intersect};
pub use nurbs::Nurbs2;
pub use offset::{GapType, offset, offset_with, side_of};
pub use polyline::{PVert, Polyline2, Seg};
pub use prim::{Arc2, Ellipse2, Line2, circumcenter};
pub use region::{BoolOp, MassProps, Region, boundary_at};
