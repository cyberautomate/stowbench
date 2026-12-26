//! Changes to a model, and the history that can undo them.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
use std::sync::Arc;

use crate::model::{Mesh, Model, Placement};
use crate::paint::Paint;
use crate::progress::{Cancelled, Progress, expect_memory};
use crate::repair::repair;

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
    OutOfMemory,
    /// The person asked to stop.
    Cancelled,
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
            Self::OutOfMemory => {
                "There is not enough free memory for this. Close some other programs and try again."
            }
            Self::Cancelled => "This was cancelled.",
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
        match self {
            Self::Resize(factors) => resize(model, *factors),
            Self::Repair { remove } => repair_parts(model, remove, progress),
        }
    }
}

type Repaired = (Arc<Mesh>, Option<Arc<Paint>>);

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
    let mut done: HashMap<_, Option<Repaired>> = HashMap::new();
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
    pub fn put(&mut self, command: Command, changed: Model) {
        let before = std::mem::replace(&mut self.now, Arc::new(changed));
        self.done.push((command, before));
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
