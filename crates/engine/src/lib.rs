//! The StowBench engine: models, and the files they come from.
//!
//! The engine has no window and knows nothing about one. See
//! `docs/architecture.md` for how it fits with the app, and `GLOSSARY.md` for
//! the words used here.

mod model;
mod open;
mod stl;

pub use model::{Bounds, Mesh, Model, Part};
pub use open::{OpenError, open_file};
