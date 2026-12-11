//! gnomon: a computer-aided design system in pure Rust.
//!
//! The crate has no dependencies. Its layers, from the bottom up:
//!
//! - [`math`]: vectors, transforms, exact predicates, polynomial roots.
//! - [`geom`]: the plane geometry kernel (curves, intersections, offsets, trimming,
//!   fillets, regions with boolean operations, hatching).
//! - [`model`]: the drawing database (entities, layers, linetypes, styles, blocks,
//!   layouts, dimensions, the drafting font, units).

pub mod geom;
pub mod math;
pub mod model;
