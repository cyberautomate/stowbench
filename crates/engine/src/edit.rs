//! Changes to a model, and the history that can undo them.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use crate::arrange::{Arrange, arrange_model};
use crate::band::Band;
use crate::brush::{Dab, stroke};
use crate::color::{FillArea, PaletteChange, Target, fill};
use crate::connect::{ConnectError, Peg, connect};
use crate::cut::{CutError, Plane, cut};
use crate::fit::{FitCut, fit};
use crate::hand::move_group;
use crate::model::{Mesh, Model, Part, Placement};
use crate::paint::{FilamentNumber, Paint};
use crate::progress::{Cancelled, Progress, expect_memory};
use crate::rebuild::{Estimate, Grid, rebuild};
use crate::repair::repair;
use crate::simplify::{Goal, simplify};
use crate::split::{SplitError, SplitWay, SplitWhat, split};

/// The largest and smallest size that a resize may give, in millimetres.
/// Anything outside is almost certainly a slip of the finger.
const LARGEST: f64 = 1_000_000.0;
const SMALLEST: f64 = 0.001;

/// A change to a model.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Multiplies the width, depth and height. The middle of the bottom stays
    /// where it is.
    Resize([f64; 3]),
    /// Fixes the problems that the mesh check finds, where that is possible.
    /// Loose pieces can be meant to be there, so only these are removed.
    Repair { remove: Vec<Piece> },
    /// Replaces the surface of some parts with a new closed one.
    Rebuild {
        /// The size of the smallest detail that is kept, in millimetres.
        detail: f64,
        /// Positions in [`Model::parts`].
        parts: Vec<usize>,
    },
    /// Leaves out triangles where that changes the shape least.
    Simplify(Amount),
    /// Gives an area one filament.
    Fill {
        target: Target,
        filament: FilamentNumber,
        area: FillArea,
    },
    /// Paints everything between two heights.
    Band(Band),
    /// Paints with a round brush. These are the stretches of one stroke.
    Brush(Vec<Dab>),
    /// Changes the list of filaments.
    Palette(PaletteChange),
    /// Cuts parts in two. These are positions in [`Model::parts`].
    Cut { plane: Plane, parts: Vec<usize> },
    /// Gives a part another name.
    Rename { part: usize, name: String },
    /// Cuts matching holes into the two flat faces of a joint, at each spot,
    /// and adds a peg for each as a new part beside the model.
    Connect {
        /// Positions in [`Model::parts`]. The plane faces out of the first.
        parts: [usize; 2],
        plane: Plane,
        /// Where the holes go, in the model's millimetres, on the plane.
        spots: Vec<[f64; 3]>,
        peg: Peg,
    },
    /// Cuts the whole model so that each piece fits a printer, and adds
    /// numbers and connectors to the faces that go together.
    Fit {
        cuts: Vec<FitCut>,
        /// Positions in [`Model::parts`] of the parts to cut.
        parts: Vec<usize>,
        /// Engrave the same number on both faces of each cut.
        numbers: bool,
        /// Add connectors of this kind to each pair of faces.
        peg: Option<Peg>,
    },
    /// Lays `parts` out on the print plates of a printer. Parts too big for
    /// it stay where they are.
    Arrange { parts: Vec<usize>, options: Arrange },
    /// Moves a group on the plates by hand: turns it round the vertical
    /// through its middle by `turn` degrees, then moves it by `shift`
    /// millimetres across and back.
    Move {
        group: usize,
        shift: [f64; 2],
        turn: f64,
    },
    /// Adds raised or engraved text to a flat face.
    Text(crate::text::TextEdit),
    /// Adds a box, cylinder, cone or sphere as a new part.
    Shape(crate::shape::ShapeEdit),
    /// Cuts a round or square hole into a flat face.
    Hole(crate::hole::HoleEdit),
    /// Makes a closed part of one color area, or of every color of some
    /// parts. Patches smaller than `merge_below` square millimetres take the
    /// color around them first.
    Split {
        what: SplitWhat,
        way: SplitWay,
        /// Positions in [`Model::parts`], for [`SplitWhat::All`].
        parts: Vec<usize>,
        merge_below: f64,
    },
}

/// How far to simplify a model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Amount {
    /// Keep this share of the triangles of each part, from 0 to 1.
    Share(f64),
    /// Move the surface no further than this, in millimetres.
    Change(f64),
}

/// Some triangles of a part.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// The position in [`Model::parts`].
    pub part: usize,
    /// Positions in the triangles of the part's mesh.
    pub triangles: Vec<u32>,
}

/// Why a change could not be made.
///
/// The text form is written for the person using the app: it says what is
/// wrong and what to try next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditError {
    /// A size or percentage that is zero, negative or not a number.
    NotAboveZero,
    TooLarge,
    TooSmall,
    /// A rebuild that would give more triangles than anything can handle.
    TooDetailed,
    /// A rebuild of a part that encloses no space, such as a flat sheet.
    NothingInside,
    OutOfMemory,
    /// The person asked to stop.
    Cancelled,
    /// A cut that goes past every part.
    Missed,
    /// A part that is not closed where it would be cut.
    NotClosed,
    /// A split of a part that has only one color.
    OneColor,
    /// A split whose hidden face would come out of the model.
    Crossing,
    /// A split of a part that is not closed.
    NotClosedToSplit,
    /// Connectors where the parts have no flat faces that lie on each other.
    NoFace,
    /// A connector hole too near the edge of its face.
    NearEdge,
    /// A connector hole that would come out of the part.
    BreaksThrough,
    /// Connector holes that overlap.
    Overlap,
    /// Text that can't be made from this font and these letters.
    Text(crate::text::TextError),
    /// Text or a shape that doesn't fit on the flat face that was clicked.
    OffFace,
    /// Engraved text too near the edge of its face.
    TextNearEdge,
    /// Engraved text that would come out of the part somewhere else.
    TextBreaksThrough,
    /// A hole too near the edge of its face.
    HoleNearEdge,
    /// A hole that would come out of the part somewhere else.
    HoleBreaksThrough,
    /// A hole all the way through with no flat face straight opposite.
    NoFarFace,
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotAboveZero => "The size must be more than zero.",
            Self::TooLarge => {
                "The model would be more than a kilometre long. Choose a smaller size."
            }
            Self::TooSmall => {
                "The model would be thinner than a thousandth of a millimetre. Choose a larger size."
            }
            Self::TooDetailed => {
                "This would give far too many triangles. Choose a larger detail size."
            }
            Self::NothingInside => {
                "Nothing would be left of one of the parts, because it encloses no space or is thinner than the detail size. Choose a smaller detail size, or leave that part out."
            }
            Self::OutOfMemory => {
                "There is not enough free memory for this. Close some other programs and try again."
            }
            Self::Cancelled => "This was cancelled.",
            Self::Missed => "The plane doesn't go through the model. Move it, and try again.",
            Self::NotClosed => {
                "The model has holes or other problems where it would be cut. Repair it first, and try again."
            }
            Self::OneColor => "There is only one color here, so there is nothing to split.",
            Self::Crossing => {
                "The colors can't be divided this way here: the face between them would come out of the model or be paper thin. A color on a flat or hollow surface needs an inlay, and a color that wraps right round needs the through cut. Try the other way, or a smaller inlay depth."
            }
            Self::NotClosedToSplit => {
                "The model has holes or other problems, so its colors can't be closed. Repair it first, and try again."
            }
            Self::NoFace => {
                "These parts have no flat faces that lie on each other here, so there is nowhere for a connector. Connectors go on the two faces of a cut."
            }
            Self::NearEdge => {
                "A hole would be too near the edge of the face, or off it. Move it further in, or choose a smaller peg."
            }
            Self::BreaksThrough => {
                "A hole would come out of the part somewhere else, because the part is too thin there. Choose a shorter peg, or move the hole."
            }
            Self::Overlap => "Two holes would overlap. Move them further apart.",
            Self::Text(error) => return error.fmt(f),
            Self::OffFace => {
                "It doesn't fit on the flat face that you clicked. Make it smaller, turn it, or move it further in."
            }
            Self::TextNearEdge => {
                "The engraving would be too near the edge of the face. Make the text smaller, or move it further in."
            }
            Self::TextBreaksThrough => {
                "The engraving would come out of the part somewhere else, because the part is too thin there. Choose a smaller depth."
            }
            Self::HoleNearEdge => {
                "The hole would be too near the edge of the face, or off it. Make it smaller, or move it further in."
            }
            Self::HoleBreaksThrough => {
                "The hole would come out of the part somewhere else, because the part is too thin there. Choose a smaller depth, or make it go all the way through."
            }
            Self::NoFarFace => {
                "A hole all the way through must come out on a flat face straight opposite the one you clicked, and there isn't one. Choose a depth instead."
            }
        })
    }
}

impl std::error::Error for EditError {}

impl Command {
    /// Makes the changed model. Everything that stays the same is shared with
    /// the old one.
    pub fn run(&self, model: &Model) -> Result<Model, EditError> {
        self.run_with(model, &Progress::default())
    }

    /// Does the same as [`Command::run`], but says how far it is and can be
    /// cancelled.
    pub fn run_with(&self, model: &Model, progress: &Progress) -> Result<Model, EditError> {
        let mut changed = self.run_only(model, progress)?;
        // Groups are counted again after a change that adds or takes away
        // parts, so the list of groups moved by hand no longer fits.
        let is_other =
            changed.parts.len() != model.parts.len() || changed.groups.len() != model.groups.len();
        if is_other
            && !matches!(self, Self::Arrange { .. } | Self::Move { .. })
            && let Some(plates) = &mut changed.plates
        {
            plates.by_hand.clear();
        }
        Ok(changed)
    }

    fn run_only(&self, model: &Model, progress: &Progress) -> Result<Model, EditError> {
        match self {
            Self::Move { group, shift, turn } => Ok(move_group(model, *group, *shift, *turn)),
            Self::Text(edit) => crate::text::add_text(model, edit),
            Self::Shape(edit) => crate::shape::add_shape(model, edit),
            Self::Hole(edit) => crate::hole::add_hole(model, edit),
            Self::Resize(factors) => resize(model, *factors),
            Self::Connect {
                parts,
                plane,
                spots,
                peg,
            } => connect(model, *parts, *plane, spots, peg).map_err(|error| match error {
                ConnectError::NoFace => EditError::NoFace,
                ConnectError::NearEdge => EditError::NearEdge,
                ConnectError::BreaksThrough => EditError::BreaksThrough,
                ConnectError::Overlap => EditError::Overlap,
                ConnectError::NoFarFace => EditError::BreaksThrough,
            }),
            Self::Fit {
                cuts,
                parts,
                numbers,
                peg,
            } => fit(model, cuts, parts, *numbers, peg.as_ref(), progress)
                .map(|(model, _)| model)
                .map_err(crate::fit::FitError::into_edit),
            Self::Arrange { parts, options } => {
                arrange_model(model, parts, options, progress).map(|(model, _)| model)
            }
            Self::Rename { part, name } => {
                let mut model = model.clone();
                if let Some(part) = model.parts.get_mut(*part) {
                    part.name.clone_from(name);
                }
                Ok(model)
            }
            Self::Repair { remove } => repair_parts(model, remove, progress),
            Self::Rebuild { detail, parts } => rebuild_parts(model, *detail, parts, progress),
            Self::Simplify(amount) => {
                simplify_model(model, *amount, progress).map(|(model, _)| model)
            }
            Self::Fill {
                target,
                filament,
                area,
            } => fill(model, *target, *filament, *area, progress)
                .map_err(|Cancelled| EditError::Cancelled),
            Self::Brush(dabs) => stroke(model, dabs, progress)
                .map_err(|Cancelled| EditError::Cancelled)?
                .ok_or(EditError::OutOfMemory),
            Self::Band(band) => band
                .paint(model, progress)
                .map_err(|Cancelled| EditError::Cancelled),
            Self::Palette(change) => Ok(change.run(model)),
            Self::Cut { plane, parts } => {
                cut(model, *plane, parts, progress).map_err(|error| match error {
                    CutError::Missed => EditError::Missed,
                    CutError::NotClosed => EditError::NotClosed,
                    CutError::Cancelled => EditError::Cancelled,
                })
            }
            Self::Split {
                what,
                way,
                parts,
                merge_below,
            } => {
                split(model, *what, *way, parts, *merge_below, progress).map_err(
                    |error| match error {
                        SplitError::NotClosed => EditError::NotClosedToSplit,
                        SplitError::OneColor => EditError::OneColor,
                        SplitError::Crossing => EditError::Crossing,
                        SplitError::Cancelled => EditError::Cancelled,
                    },
                )
            }
        }
    }
}

type NewMesh = (Arc<Mesh>, Option<Arc<Paint>>);

/// More than a repair needs for each triangle of the largest mesh.
const BYTES_FOR_EACH_TRIANGLE: usize = 250;

fn repair_parts(model: &Model, remove: &[Piece], progress: &Progress) -> Result<Model, EditError> {
    let sizes = model.parts.iter().map(|part| part.mesh.triangles().len());
    let largest = sizes.clone().max().unwrap_or(0);
    expect_memory(largest.saturating_mul(BYTES_FOR_EACH_TRIANGLE))
        .map_err(|_| EditError::OutOfMemory)?;
    let total: usize = sizes.sum();
    let mut leave_out = vec![Vec::new(); model.parts.len()];
    for piece in remove {
        leave_out[piece.part].extend_from_slice(&piece.triangles);
    }

    let mut model = model.clone();
    // Parts can share a mesh. Repair it once, and let them share the result.
    let mut done: HashMap<_, Option<NewMesh>> = HashMap::new();
    let mut before = 0;
    for (part, leave_out) in model.parts.iter_mut().zip(leave_out) {
        let share = |triangles: usize| triangles as f32 / total.max(1) as f32;
        let after = before + part.mesh.triangles().len();
        let progress = progress.part(share(before), share(after));
        before = after;
        let paint = part.paint.as_ref().map(Arc::as_ptr);
        let repaired = match done.entry((Arc::as_ptr(&part.mesh), paint, leave_out)) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => {
                let result = repair(&part.mesh, part.paint.as_deref(), &new.key().2, &progress);
                let result = result.map_err(|Cancelled| EditError::Cancelled)?;
                new.insert(result.map(|(mesh, paint)| (Arc::new(mesh), paint.map(Arc::new))))
            }
        };
        if let Some((mesh, paint)) = repaired {
            part.mesh = Arc::clone(mesh);
            part.paint.clone_from(paint);
        }
    }
    Ok(model)
}

/// Cubes are half as large as the smallest detail, so that every detail has at
/// least one corner of a cube inside it.
const CUBES_FOR_DETAIL: f64 = 2.0;
/// Slicers have trouble with more than this.
const MOST_TRIANGLES: usize = 20_000_000;

/// Finds out what a rebuild with these settings takes, without doing it. Fails
/// if it can't be done.
pub fn estimate_rebuild(
    model: &Model,
    detail: f64,
    parts: &[usize],
) -> Result<Estimate, EditError> {
    if !detail.is_finite() || detail <= 0.0 {
        return Err(EditError::NotAboveZero);
    }
    let mut total = Estimate::default();
    // Copies of a part are rebuilt only once.
    let mut known = HashSet::new();
    for &part in parts {
        let part = &model.parts[part];
        let grid = Grid::new(&part.mesh, &part.placement, detail / CUBES_FOR_DETAIL);
        let grid = grid.ok_or(EditError::TooDetailed)?;
        let one = grid.estimate(&part.mesh);
        total.triangles = total.triangles.saturating_add(one.triangles);
        if known.insert(copy_key(part, &grid)) {
            total.bytes = total.bytes.saturating_add(one.bytes);
        }
    }
    if total.triangles > MOST_TRIANGLES {
        return Err(EditError::TooDetailed);
    }
    expect_memory(total.bytes).map_err(|_| EditError::OutOfMemory)?;
    Ok(total)
}

/// The same for parts that become the same when they are rebuilt.
fn copy_key(part: &Part, grid: &Grid) -> (*const Mesh, Option<*const Paint>, [u64; 3]) {
    let paint = part.paint.as_ref().map(Arc::as_ptr);
    (Arc::as_ptr(&part.mesh), paint, grid.key())
}

fn rebuild_parts(
    model: &Model,
    detail: f64,
    parts: &[usize],
    progress: &Progress,
) -> Result<Model, EditError> {
    estimate_rebuild(model, detail, parts)?;
    let old = model;
    let mut model = old.clone();
    let mut done: HashMap<_, NewMesh> = HashMap::new();
    for (index, &at) in parts.iter().enumerate() {
        let share = |done: usize| done as f32 / parts.len() as f32;
        let progress = progress.part(share(index), share(index + 1));
        let part = &old.parts[at];
        let grid = |mesh| {
            let cube = detail / CUBES_FOR_DETAIL;
            Grid::new(mesh, &part.placement, cube).ok_or(EditError::TooDetailed)
        };
        let (mesh, paint) = match done.entry(copy_key(part, &grid(&part.mesh)?)) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => {
                // Which way the faces point says what is inside, so turn them
                // first.
                let paint = part.paint.as_deref();
                let repaired = repair(&part.mesh, paint, &[], &progress.part(0.0, 0.2))
                    .map_err(|Cancelled| EditError::Cancelled)?;
                let (mesh, paint) = match &repaired {
                    Some((mesh, paint)) => (mesh, paint.as_ref()),
                    None => (&*part.mesh, paint),
                };
                let progress = progress.part(0.2, 1.0);
                let (mesh, paint) = rebuild(mesh, paint, &grid(mesh)?, &progress)
                    .map_err(|Cancelled| EditError::Cancelled)?
                    .ok_or(EditError::NothingInside)?;
                new.insert((Arc::new(mesh), paint.map(Arc::new)))
            }
        };
        model.parts[at].mesh = Arc::clone(mesh);
        model.parts[at].paint.clone_from(paint);
    }
    Ok(model)
}

/// More than it takes to simplify each triangle of the largest mesh.
const BYTES_TO_SIMPLIFY: usize = 600;

/// Simplifies every part. Also returns how far the surface has moved at most,
/// in millimetres.
pub fn simplify_model(
    model: &Model,
    amount: Amount,
    progress: &Progress,
) -> Result<(Model, f64), EditError> {
    let (Amount::Share(value) | Amount::Change(value)) = amount;
    if !value.is_finite() || value <= 0.0 {
        return Err(EditError::NotAboveZero);
    }
    let sizes = model.parts.iter().map(|part| part.mesh.triangles().len());
    let largest = sizes.clone().max().unwrap_or(0);
    expect_memory(largest.saturating_mul(BYTES_TO_SIMPLIFY)).map_err(|_| EditError::OutOfMemory)?;
    let total: usize = sizes.sum();

    let mut model = model.clone();
    let mut furthest = 0.0_f64;
    // Copies of a part can share the result if they are stretched the same.
    let mut done: HashMap<_, Option<NewMesh>> = HashMap::new();
    let mut before = 0;
    for part in &mut model.parts {
        let share = |triangles: usize| triangles as f32 / total.max(1) as f32;
        let count = part.mesh.triangles().len();
        let progress = progress.part(share(before), share(before + count));
        before += count;
        let paint = part.paint.as_ref().map(Arc::as_ptr);
        let stretch = part
            .placement
            .0
            .map(|[x, y, z, _]| [x, y, z].map(f64::to_bits));
        let simpler = match done.entry((Arc::as_ptr(&part.mesh), paint, stretch)) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => {
                let goal = match amount {
                    Amount::Share(share) => Goal::Triangles((count as f64 * share).ceil() as usize),
                    Amount::Change(limit) => Goal::Change(limit),
                };
                let paint = part.paint.as_deref();
                let result = simplify(&part.mesh, paint, &part.placement, goal, &progress)
                    .map_err(|Cancelled| EditError::Cancelled)?;
                new.insert(result.map(|simpler| {
                    furthest = furthest.max(simpler.moved);
                    (Arc::new(simpler.mesh), simpler.paint.map(Arc::new))
                }))
            }
        };
        if let Some((mesh, paint)) = simpler {
            part.mesh = Arc::clone(mesh);
            part.paint.clone_from(paint);
        }
    }
    Ok((model, furthest))
}

fn resize(model: &Model, factors: [f64; 3]) -> Result<Model, EditError> {
    if !factors.iter().all(|&f| f.is_finite() && f > 0.0) {
        return Err(EditError::NotAboveZero);
    }
    let mut model = model.clone();
    let Some(bounds) = model.bounds() else {
        return Ok(model);
    };
    for (size, factor) in bounds.size().map(f64::from).into_iter().zip(factors) {
        let new = size * factor;
        // A size may be outside the limits already, if this brings it closer.
        if new > LARGEST && factor > 1.0 {
            return Err(EditError::TooLarge);
        }
        if size > 0.0 && new < SMALLEST && factor < 1.0 {
            return Err(EditError::TooSmall);
        }
    }
    let [x, y, _] = bounds.center();
    let fixed = [x, y, bounds.min[2]].map(f64::from);
    let change = Placement(std::array::from_fn(|row| {
        let mut values = [0.0; 4];
        values[row] = factors[row];
        values[3] = fixed[row] * (1.0 - factors[row]);
        values
    }));
    // The meshes stay as they are, so this is quick and nothing is lost.
    for part in &mut model.parts {
        part.placement = part.placement.then(&change);
    }
    Ok(model)
}

/// The open model, with what is needed to undo and redo changes to it.
///
/// Parts that a change left alone are shared between the models in here, so
/// a long history needs little memory.
pub struct History {
    now: Arc<Model>,
    /// Each change, with the model from before it. The last one is undone
    /// first.
    done: Vec<(Command, Arc<Model>)>,
    /// Each change that was undone, with the model from after it.
    undone: Vec<(Command, Arc<Model>)>,
}

impl History {
    pub fn new(model: Model) -> Self {
        Self {
            now: Arc::new(model),
            done: Vec::new(),
            undone: Vec::new(),
        }
    }

    pub fn model(&self) -> &Arc<Model> {
        &self.now
    }

    /// Changes the model. If that fails, everything stays as it was.
    pub fn apply(&mut self, command: Command) -> Result<(), EditError> {
        let changed = command.run(&self.now)?;
        self.put(command, changed);
        Ok(())
    }

    /// Adds a change that was made already, to the model that is open now.
    pub fn put(&mut self, command: Command, changed: impl Into<Arc<Model>>) {
        let before = std::mem::replace(&mut self.now, changed.into());
        self.done.push((command, before));
        self.undone.clear();
    }

    /// Makes the last change again in another way, as if the first way had
    /// never happened. This is for changes that someone is still making, such
    /// as typing a name.
    pub fn put_instead(&mut self, command: Command, changed: impl Into<Arc<Model>>) {
        self.now = changed.into();
        if let Some((last, _)) = self.done.last_mut() {
            *last = command;
        }
        self.undone.clear();
    }

    /// The change that [`History::undo`] would undo.
    pub fn can_undo(&self) -> Option<&Command> {
        self.done.last().map(|(command, _)| command)
    }

    /// The change that [`History::redo`] would make again.
    pub fn can_redo(&self) -> Option<&Command> {
        self.undone.last().map(|(command, _)| command)
    }

    /// Returns false if there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        Self::step(&mut self.now, &mut self.done, &mut self.undone)
    }

    /// Returns false if there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        Self::step(&mut self.now, &mut self.undone, &mut self.done)
    }

    fn step(
        now: &mut Arc<Model>,
        from: &mut Vec<(Command, Arc<Model>)>,
        to: &mut Vec<(Command, Arc<Model>)>,
    ) -> bool {
        let Some((command, model)) = from.pop() else {
            return false;
        };
        to.push((command, std::mem::replace(now, model)));
        true
    }
}
