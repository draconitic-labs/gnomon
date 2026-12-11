//! gnomon: a computer-aided design system in pure Rust.
//!
//! The crate has no dependencies. Its layers, from the bottom up:
//!
//! - [`math`]: vectors, transforms, exact predicates, polynomial roots.
//! - [`geom`]: the plane geometry kernel (curves, intersections, offsets, trimming,
//!   fillets, regions with boolean operations, hatching).
//! - [`solid`]: polyhedral solids (primitives, extrude/revolve/sweep/loft, booleans,
//!   mass properties, sections, hidden-line views).
//! - [`io`]: mesh and solid exchange formats (STL, OBJ, ACIS SAT).

pub mod geom;
pub mod io;
pub mod math;
pub mod solid;
