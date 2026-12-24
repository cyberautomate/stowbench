//! The StowBench engine: models, and the files they come from.
//!
//! The engine has no window and knows nothing about one. See
//! `docs/architecture.md` for how it fits with the app, and `GLOSSARY.md` for
//! the words used here.

mod model;
mod obj;
mod open;
mod paint;
mod stl;
mod threemf;

pub use model::{Bounds, Mesh, Model, Part, Placement};
pub use open::{Note, OPENS, OpenError, Opened, open_file};
pub use paint::{Filament, FilamentNumber, Paint};
