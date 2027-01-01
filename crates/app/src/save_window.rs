//! The window that asks how to save a copy.

use eframe::egui::{self, RichText};
use stowbench_engine::{Format, Loss, Slicer, has_parts_off_plates, losses, misplaced_groups};

use crate::look;
use crate::session::OpenModel;
use crate::text;

/// The choices so far, while the window is open.
pub struct SaveWindow {
    kind: Kind,
    slicer: Option<Slicer>,
    /// True if hidden parts are left out.
    only_shown: bool,
    /// True for one file for each print plate.
    by_plate: bool,
    /// How many groups overlap another or hang off their plate.
    misplaced: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    ThreeMf,
    Stl,
    Obj,
}

pub enum Answer {
    /// The window stays open.
    Undecided,
    Cancel,
    /// Saves in this format.
    Save(Format, Choices),
}

/// The other choices in the window.
#[derive(Clone, Copy)]
pub struct Choices {
    /// Leaves out the parts that are hidden.
    pub only_shown: bool,
    /// One file for each print plate.
    pub by_plate: bool,
}

impl SaveWindow {
    pub fn new(model: &OpenModel) -> Self {
        Self {
            kind: Kind::ThreeMf,
            // People most likely go back to the slicer the file came from.
            slicer: Some(model.model().slicer.unwrap_or(Slicer::Bambu)),
            only_shown: false,
            by_plate: false,
            misplaced: misplaced_groups(model.model()).len(),
        }
    }

    fn format(&self) -> Format {
        match self.kind {
            Kind::ThreeMf => Format::ThreeMf(self.slicer),
            Kind::Stl => Format::Stl,
            Kind::Obj => Format::Obj,
        }
    }

    pub fn show(&mut self, context: &egui::Context, model: &OpenModel) -> Answer {
        let mut answer = Answer::Undecided;
        let window = egui::Modal::new(egui::Id::unique("save")).show(context, |ui| {
            ui.set_width(400.0);
            look::heading(ui, text::SAVE_TITLE);
            ui.add_space(8.0);
            ui.label(RichText::new(text::SAVE_TYPE).strong());
            for (kind, name) in [
                (Kind::ThreeMf, text::SAVE_3MF),
                (Kind::Stl, text::SAVE_STL),
                (Kind::Obj, text::SAVE_OBJ),
            ] {
                ui.radio_value(&mut self.kind, kind, name);
            }
            if self.kind == Kind::ThreeMf {
                ui.add_space(8.0);
                ui.label(RichText::new(text::SAVE_SLICER).strong());
                for (slicer, name) in [
                    (Some(Slicer::Bambu), text::SLICER_BAMBU),
                    (Some(Slicer::Prusa), text::SLICER_PRUSA),
                    (None, text::SLICER_OTHER),
                ] {
                    ui.radio_value(&mut self.slicer, slicer, name);
                }
            }

            let has_plates = model
                .model()
                .plates
                .as_ref()
                .is_some_and(|plates| plates.count > 1);
            if has_plates {
                ui.add_space(8.0);
                ui.checkbox(&mut self.by_plate, text::SAVE_BY_PLATE)
                    .on_hover_text(text::SAVE_BY_PLATE_HINT);
                if self.by_plate && has_parts_off_plates(model.model()) {
                    ui.label(RichText::new(text::SAVE_OFF_PLATES).small());
                }
            }
            if self.misplaced > 0 {
                ui.add_space(8.0);
                let bad = ui.visuals().error_fg_color;
                ui.label(RichText::new(text::save_misplaced(self.misplaced)).color(bad));
            }
            let by_plate = has_plates && self.by_plate;
            let losses: Vec<_> = losses(model.model(), self.format())
                .into_iter()
                .filter(|loss| !by_plate || !matches!(loss, Loss::Plates | Loss::PlatesPastNine))
                .collect();
            if !losses.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(text::SAVE_LOSSES).strong());
                for loss in losses {
                    ui.horizontal_top(|ui| {
                        ui.label("•");
                        ui.add(egui::Label::new(loss.to_string()).wrap());
                    });
                }
            }
            // Slicers only show the colors of a file that comes with a printer.
            let has_printer = match self.format() {
                Format::ThreeMf(Some(Slicer::Bambu)) => model.model().printer.is_some(),
                Format::ThreeMf(Some(Slicer::Prusa)) => false,
                _ => true,
            };
            if !model.model().palette.is_empty() && !has_printer {
                ui.add_space(8.0);
                ui.label(text::SAVE_PRINTER);
            }
            if model.visible.contains(&false) {
                ui.add_space(8.0);
                ui.checkbox(&mut self.only_shown, text::SAVE_ONLY_SHOWN);
                if !self.only_shown {
                    ui.label(RichText::new(text::SAVE_HIDDEN).small());
                }
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(look::main_button(ui, text::SAVE_CHOOSE)).clicked() {
                    let only_shown = self.only_shown && model.visible.contains(&false);
                    answer = Answer::Save(
                        self.format(),
                        Choices {
                            only_shown,
                            by_plate,
                        },
                    );
                }
                if ui.button(text::CANCEL).clicked() {
                    answer = Answer::Cancel;
                }
            });
        });
        if window.should_close() {
            answer = Answer::Cancel;
        }
        answer
    }
}
