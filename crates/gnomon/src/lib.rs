//! gnomon: a computer-aided design system in pure Rust.
//!
//! The crate has no dependencies. Its layers, from the bottom up:
//!
//! - [`math`]: vectors, transforms, exact predicates, polynomial roots.
//! - [`geom`]: the plane geometry kernel (curves, intersections, offsets, trimming,
//!   fillets, regions with boolean operations, hatching).
//! - [`solid`]: polyhedral solids (primitives, extrude/revolve/sweep/loft, booleans,
//!   mass properties, sections, hidden-line views).
//! - [`model`]: the drawing database (entities, layers, linetypes, styles, blocks,
//!   layouts, dimensions, the drafting font, units).
//! - [`render`]: display lists with colours, linetypes and lineweights resolved;
//!   plotting model space and paper-space layouts.
//! - [`io`]: DXF interchange, SVG and PDF plot output, STL, OBJ and ACIS SAT exchange.
//! - [`cmd`]: the command line and script runner.

pub mod check;
pub mod cmd;
pub mod geom;
pub mod io;
pub mod math;
pub mod model;
pub mod render;
pub mod samples;
pub mod sheet;
pub mod solid;
