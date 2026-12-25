//! Changes to a model, and the history that can undo them.

use std::fmt;
use std::sync::Arc;

use crate::model::{Model, Placement};

/// The largest and smallest size that a resize may give, in millimetres.
/// Anything outside is almost certainly a slip of the finger.
const LARGEST: f64 = 1_000_000.0;
const SMALLEST: f64 = 0.001;

/// A change to a model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    /// Multiplies the width, depth and height. The middle of the bottom stays
    /// where it is.
    Resize([f64; 3]),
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
        })
    }
}

impl std::error::Error for EditError {}

impl Command {
    /// Makes the changed model. Everything that stays the same is shared with
    /// the old one.
    pub fn run(self, model: &Model) -> Result<Model, EditError> {
        match self {
            Self::Resize(factors) => resize(model, factors),
        }
    }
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
        let changed = Arc::new(command.run(&self.now)?);
        let before = std::mem::replace(&mut self.now, changed);
        self.done.push((command, before));
        self.undone.clear();
        Ok(())
    }

    /// The change that [`History::undo`] would undo.
    pub fn can_undo(&self) -> Option<Command> {
        self.done.last().map(|(command, _)| *command)
    }

    /// The change that [`History::redo`] would make again.
    pub fn can_redo(&self) -> Option<Command> {
        self.undone.last().map(|(command, _)| *command)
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
