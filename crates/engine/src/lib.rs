//! The StowBench engine: models, and the files they come from.
//!
//! The engine has no window and knows nothing about one. See
//! `docs/architecture.md` for how it fits with the app, and `GLOSSARY.md` for
//! the words used here.

mod check;
mod edit;
mod model;
mod obj;
mod open;
mod paint;
mod progress;
mod ring;
mod save;
mod stl;
mod threemf;

pub use check::{CheckError, MeshCheck, MeshProblem, Place, ProblemKind};
pub use edit::{Command, EditError, History};
pub use model::{Bounds, Mesh, Model, Part, Placement, Printer, Slicer};
pub use open::{FileType, Note, OPENS, OpenError, Opened, open_file, open_file_with};
pub use paint::{Filament, FilamentNumber, Paint};
pub use progress::{Progress, expect_memory};
pub use save::{Format, Loss, SaveError, losses, save_copy, save_copy_with};
