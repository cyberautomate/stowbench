//! The split tool: turns each color of a painted model into a part of its own.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};
use stowbench_engine::{
    Command, DEPTH, Look, Model, ProblemKind, Progress, SMALLEST_AREA, SplitWay, SplitWhat, Target,
    is_painted, look,
};

use crate::app::progress_bar;
use crate::look;
use crate::session::{CheckState, OpenModel};
use crate::settings::Unit;
use crate::text;

pub struct SplitTool {
    is_inlay: bool,
    /// In millimetres.
    depth: f64,
    merge: bool,
    small: Option<Search>,
    /// The painted parts that are shown, for the model and parts shown then.
    painted: Option<(Arc<Model>, Vec<bool>, Vec<usize>)>,
}

/// A look for patches that are too small to print, and colors that a through
/// cut would hide, on another thread.
struct Search {
    model: Arc<Model>,
    parts: Vec<usize>,
    found: Arc<Mutex<Option<Look>>>,
    progress: Progress,
}

/// What the person asked for in the panel.
pub enum SplitAsk {
    Split(Command),
    Repair,
}

impl Default for SplitTool {
    fn default() -> Self {
        Self {
            is_inlay: false,
            depth: DEPTH,
            merge: true,
            small: None,
            painted: None,
        }
    }
}

/// The parts that are shown and painted.
fn painted_parts(model: &OpenModel) -> Vec<usize> {
    let now = model.model();
    (0..now.parts.len())
        .filter(|&index| model.visible.get(index) != Some(&false))
        .filter(|&index| is_painted(&now.parts[index]))
        .collect()
}

impl SplitTool {
    fn way(&self) -> SplitWay {
        if self.is_inlay {
            SplitWay::Inlay { depth: self.depth }
        } else {
            SplitWay::Through
        }
    }

    fn merge_below(&self) -> f64 {
        if self.merge { SMALLEST_AREA } else { 0.0 }
    }

    /// The change for a click on a color.
    pub fn click(&self, target: Target) -> Command {
        Command::Split {
            what: SplitWhat::Area(target),
            way: self.way(),
            parts: Vec::new(),
            merge_below: self.merge_below(),
        }
    }

    /// Shows the panel. Returns what the person asked for.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut OpenModel,
        unit: Unit,
    ) -> Option<SplitAsk> {
        look::heading(ui, text::TOOL_SPLIT);
        ui.label(text::SPLIT_ABOUT);
        ui.add_space(4.0);
        if let Some((command, progress)) = model.changing() {
            ui.label(text::running(command));
            if progress_bar(ui, progress, text::CANCEL) {
                model.cancel_change();
            }
            return None;
        }
        if let CheckState::Done(findings) = model.check_state() {
            let is_open = findings.iter().any(|found| {
                matches!(
                    found.kind,
                    ProblemKind::Hole | ProblemKind::FlippedFace | ProblemKind::SharedEdge
                )
            });
            if is_open {
                ui.label(text::SPLIT_REPAIR_FIRST);
                ui.add_space(4.0);
                return ui
                    .button(text::CUT_TO_REPAIR)
                    .clicked()
                    .then_some(SplitAsk::Repair);
            }
        }
        let is_known = self.painted.as_ref().is_some_and(|(known, visible, _)| {
            Arc::ptr_eq(known, model.model()) && *visible == model.visible
        });
        if !is_known {
            let parts = painted_parts(model);
            self.painted = Some((Arc::clone(model.model()), model.visible.clone(), parts));
        }
        let parts = self
            .painted
            .as_ref()
            .map(|(.., parts)| parts.clone())
            .unwrap_or_default();
        let was_split = matches!(
            model.history.can_undo(),
            Some(Command::Split {
                what: SplitWhat::All,
                ..
            })
        );
        if was_split && !parts.is_empty() {
            let color = ui.visuals().warn_fg_color;
            ui.label(RichText::new(text::SPLIT_LEFT).color(color));
            ui.add_space(4.0);
        }
        if parts.is_empty() {
            ui.label(text::SPLIT_ONE_COLOR);
            return None;
        }

        ui.label(RichText::new(text::SPLIT_INSIDE).strong());
        ui.radio_value(&mut self.is_inlay, false, text::SPLIT_THROUGH)
            .on_hover_text(text::SPLIT_THROUGH_HINT);
        ui.radio_value(&mut self.is_inlay, true, text::SPLIT_INLAY)
            .on_hover_text(text::SPLIT_INLAY_HINT);
        ui.horizontal(|ui| {
            let label = ui.label(text::SPLIT_DEPTH);
            let per_unit = unit.in_millimetres();
            let mut shown = self.depth / per_unit;
            let slider = egui::Slider::new(&mut shown, 0.4 / per_unit..=5.0 / per_unit)
                .max_decimals(if unit == Unit::Inches { 3 } else { 1 })
                .suffix(format!(" {}", unit.symbol()));
            if ui.add(slider).labelled_by(label.id).changed() {
                self.depth = shown * per_unit;
            }
        });
        ui.label(RichText::new(text::SPLIT_OTHER_WAY).small());
        ui.add_space(8.0);

        self.small_patches(ui, model, &parts);
        ui.add_space(8.0);
        let mut ask = None;
        if ui.add(look::main_button(ui, text::SPLIT_ALL)).clicked() {
            ask = Some(SplitAsk::Split(Command::Split {
                what: SplitWhat::All,
                way: self.way(),
                parts: parts.clone(),
                merge_below: self.merge_below(),
            }));
        }
        if model.visible.contains(&false) {
            ui.label(RichText::new(text::SPLIT_HIDDEN).small());
        }
        ask
    }

    /// Lists the patches that are too small to print, which are found in the
    /// background.
    fn small_patches(&mut self, ui: &mut egui::Ui, model: &OpenModel, parts: &[usize]) {
        let now = model.model();
        let is_current = self
            .small
            .as_ref()
            .is_some_and(|search| Arc::ptr_eq(&search.model, now) && search.parts == parts);
        if !is_current {
            if let Some(old) = self.small.take() {
                old.progress.cancel();
            }
            let found = Arc::new(Mutex::new(None));
            let progress = Progress::default();
            let (model_now, parts_now) = (Arc::clone(now), parts.to_vec());
            let (into, steps, context) = (Arc::clone(&found), progress.clone(), ui.ctx().clone());
            std::thread::spawn(move || {
                if let Some(result) = look(&model_now, &parts_now, SMALLEST_AREA, &steps) {
                    *into.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(result);
                    context.request_repaint();
                }
            });
            self.small = Some(Search {
                model: Arc::clone(now),
                parts: parts.to_vec(),
                found,
                progress,
            });
        }
        let Some(search) = &self.small else {
            return;
        };
        let found = search
            .found
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(found) = found.as_ref() else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(text::SPLIT_LOOKING);
            });
            return;
        };
        if !found.hidden.is_empty() && !self.is_inlay {
            let palette = &now.palette;
            let names: Vec<String> = found
                .hidden
                .iter()
                .map(|number| {
                    let index = usize::from(number.get());
                    let name = palette
                        .get(index - 1)
                        .and_then(|filament| filament.name.as_deref());
                    match name {
                        Some(name) => format!("Filament {index} ({name})"),
                        None => format!("Filament {index}"),
                    }
                })
                .collect();
            let color = ui.visuals().warn_fg_color;
            ui.label(RichText::new(text::split_hidden(&names)).color(color));
            if ui.button(text::SPLIT_USE_INLAY).clicked() {
                self.is_inlay = true;
            }
            ui.add_space(4.0);
        }
        if found.small.is_empty() {
            ui.label(text::SPLIT_NO_SMALL);
        } else {
            let small = &found.small;
            ui.label(text::small_patches(
                small.len(),
                small[0].area,
                SMALLEST_AREA,
            ));
            ui.checkbox(&mut self.merge, text::SPLIT_MERGE);
        }
    }
}
