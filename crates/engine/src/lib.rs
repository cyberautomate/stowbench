//! The StowBench engine: models, and the files they come from.
//!
//! The engine has no window and knows nothing about one. See
//! `docs/architecture.md` for how it fits with the app, and `GLOSSARY.md` for
//! the words used here.

mod arrange;
mod band;
mod brush;
mod check;
mod color;
mod connect;
mod cut;
mod edit;
mod fill;
mod fit;
mod hand;
mod hole;
mod model;
mod obj;
mod open;
mod paint;
mod parallel;
mod plates;
mod progress;
mod rebuild;
mod repair;
mod ring;
mod save;
mod shape;
mod simplify;
mod split;
mod stl;
mod text;
mod threemf;
mod tree;

pub use arrange::{Arrange, ArrangeReport, GAP, TURN_STEP, arrange_model, too_big_to_arrange};
pub use band::Band;
pub use brush::{Dab, Hit, Surfaces, fill_area};
pub use check::{CheckError, MeshCheck, MeshProblem, Place, ProblemKind};
pub use color::{FillArea, PaletteChange, Target};
pub use connect::{
    CLEARANCE, Joint, Peg, PegShape, THINNEST_WALL, best_spots, clearance_test, joints,
};
pub use cut::Plane;
pub use edit::{Amount, Command, EditError, History, Piece, estimate_rebuild, simplify_model};
pub use fit::{
    FitCut, FitPiece, FitReport, MARGIN, NUMBER_DEPTH, PRINTERS, PrinterSpace, fit_model, fits_in,
    pieces, suggest_cuts, too_big, usable,
};
pub use hand::{footprint, group_parts, misplaced_groups, move_group};
pub use hole::{HoleEdit, HoleShape, add_hole};
pub use model::{Bounds, Mesh, Model, Part, Placement, Plates, Printer, Slicer};
pub use open::{FileType, Note, OPENS, OpenError, Opened, open_file, open_file_with};
pub use paint::{Filament, FilamentNumber, Paint, PaintBlock};
pub use plates::{group_plates, has_parts_off_plates, plate_models};
pub use progress::{Progress, expect_memory};
pub use rebuild::Estimate;
pub use save::{
    Format, Loss, SaveError, losses, plate_path, save_copy, save_copy_with, save_plates,
};
pub use shape::{OnFace, Shape, ShapeEdit, add_shape};
pub use split::{DEPTH, Look, SMALLEST_AREA, SmallArea, SplitWay, SplitWhat, is_painted, look};
pub use text::{FontData, SINK, TextEdit, TextError, add_text, letter_outlines};
