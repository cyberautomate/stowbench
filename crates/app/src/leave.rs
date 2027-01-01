//! Asks what to do with unsaved changes before the open model goes away.

use std::path::PathBuf;

use eframe::egui;

use crate::look;
use crate::text;

/// What happens to the model once the person is sure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Close,
    Open(PathBuf),
}

/// The person wants to close the app or open another file, but has changes
/// that are not saved.
pub struct Leaving {
    pub next: Next,
    /// True once the person has chosen to save a copy first.
    is_saving: bool,
}

/// How the rest of the app is doing.
#[derive(Clone, Copy)]
pub struct Now {
    pub is_changed: bool,
    /// A copy is being saved.
    pub is_saving: bool,
    /// The person is choosing how to save a copy.
    pub is_choosing: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Ask,
    Wait,
    /// Nothing can be lost any more.
    Go,
    /// Stay with the model. The copy was not saved after all.
    Stay,
}

#[derive(PartialEq, Eq)]
pub enum Answer {
    Undecided,
    Save,
    /// Go on, and lose the changes.
    Discard,
    Cancel,
}

impl Leaving {
    pub fn new(next: Next) -> Self {
        Self {
            next,
            is_saving: false,
        }
    }

    pub fn step(&self, now: Now) -> Step {
        if !now.is_changed {
            Step::Go
        } else if now.is_saving || now.is_choosing {
            // The changes may be in the copy that is on its way.
            Step::Wait
        } else if self.is_saving {
            Step::Stay
        } else {
            Step::Ask
        }
    }

    pub fn ask(&mut self, context: &egui::Context, file: &str) -> Answer {
        let mut answer = Answer::Undecided;
        let window = egui::Modal::new(egui::Id::unique("leave")).show(context, |ui| {
            ui.set_width(400.0);
            look::heading(ui, text::UNSAVED_TITLE);
            ui.add_space(8.0);
            ui.label(text::unsaved(file));
            ui.label(match self.next {
                Next::Close => text::UNSAVED_CLOSE,
                Next::Open(_) => text::UNSAVED_OPEN,
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                for (name, choice) in [
                    (text::SAVE_BUTTON, Answer::Save),
                    (text::UNSAVED_DISCARD, Answer::Discard),
                    (text::CANCEL, Answer::Cancel),
                ] {
                    if ui.button(name).clicked() {
                        answer = choice;
                    }
                }
            });
        });
        if answer == Answer::Undecided && window.should_close() {
            answer = Answer::Cancel;
        }
        self.is_saving = answer == Answer::Save;
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_goes_on_when_nothing_is_lost() {
        let mut leaving = Leaving::new(Next::Close);
        let now = |is_changed, is_saving, is_choosing| Now {
            is_changed,
            is_saving,
            is_choosing,
        };
        assert_eq!(leaving.step(now(false, false, false)), Step::Go);
        assert_eq!(leaving.step(now(true, false, false)), Step::Ask);
        // A copy was already on its way.
        assert_eq!(leaving.step(now(true, true, false)), Step::Wait);

        leaving.is_saving = true;
        assert_eq!(leaving.step(now(true, false, true)), Step::Wait);
        assert_eq!(leaving.step(now(true, true, false)), Step::Wait);
        assert_eq!(leaving.step(now(false, false, false)), Step::Go);
        // The person changed their mind, or the disk was full.
        assert_eq!(leaving.step(now(true, false, false)), Step::Stay);
    }
}
