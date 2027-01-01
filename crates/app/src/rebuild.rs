//! The rebuild tool: its panel, and the settings that the person chose.

use std::sync::Arc;

use eframe::egui::{self, Key, RichText};
use stowbench_engine::{Command, Estimate, Model, estimate_rebuild};

use crate::app::{long_list, progress_bar};
use crate::look;
use crate::resize::read_length;
use crate::session::{CheckState, MOST_SMOOTH_TRIANGLES, OpenModel};
use crate::settings::Unit;
use crate::text;

/// At first, this many details fit next to each other in the longest
/// direction.
const DETAILS: f64 = 150.0;

#[derive(Default)]
pub struct RebuildTool {
    /// The model that the settings are for.
    model: Option<Arc<Model>>,
    /// The size of the smallest detail that is kept, in millimetres.
    detail: f64,
    /// The longest side of the model that this size was meant for.
    longest: f32,
    /// What is in the text box while the person types there.
    typing: Option<String>,
    /// Why the text in the box can't be used.
    problem: Option<&'static str>,
    /// Whether each part will be rebuilt.
    parts: Vec<bool>,
    /// False until the parts with problems are known.
    is_chosen: bool,
    estimate: Option<Result<Estimate, String>>,
}

impl RebuildTool {
    /// Shows the panel. Returns the rebuild that the person asked for.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut OpenModel,
        unit: Unit,
    ) -> Option<Command> {
        look::heading(ui, text::TOOL_REBUILD);
        ui.label(text::REBUILD_ABOUT);
        let warning = RichText::new(text::REBUILD_WARNING);
        ui.label(warning.color(ui.visuals().warn_fg_color));
        ui.add_space(4.0);
        if let Some((command, progress)) = model.changing() {
            ui.label(text::running(command));
            if progress_bar(ui, progress, text::CANCEL) {
                model.cancel_change();
            }
            return None;
        }
        compare(ui, model);
        self.follow(model);

        let enter = self.detail_box(ui, unit);
        if self.parts.len() > 1 {
            self.part_list(ui, model.model());
        }

        let parts = self.parts.iter().enumerate();
        let parts = parts.filter_map(|(index, &is_chosen)| is_chosen.then_some(index));
        let parts: Vec<usize> = parts.collect();
        let estimate = self.estimate.get_or_insert_with(|| {
            estimate_rebuild(model.model(), self.detail, &parts).map_err(|error| error.to_string())
        });
        ui.add_space(4.0);
        let mut can_apply = !parts.is_empty();
        let red = ui.visuals().error_fg_color;
        match (self.problem, &estimate) {
            (Some(problem), _) => {
                can_apply = false;
                ui.colored_label(red, problem);
            }
            (None, Err(problem)) => {
                can_apply = false;
                ui.colored_label(red, problem);
            }
            (None, Ok(_)) if parts.is_empty() => {
                ui.label(text::REBUILD_NO_PARTS);
            }
            (None, Ok(estimate)) => {
                ui.label(text::rebuild_estimate(estimate.triangles));
                if estimate.triangles > MOST_SMOOTH_TRIANGLES {
                    let color = ui.visuals().warn_fg_color;
                    ui.label(RichText::new(text::REBUILD_LARGE).color(color));
                }
            }
        }
        ui.add_space(4.0);
        let button = look::main_button(ui, text::REBUILD_APPLY);
        let is_clicked = ui.add_enabled(can_apply, button).clicked();
        (is_clicked || enter && can_apply && ui.is_enabled()).then_some(Command::Rebuild {
            detail: self.detail,
            parts,
        })
    }

    /// Makes settings for a model that is new or was changed.
    fn follow(&mut self, open: &OpenModel) {
        let model = open.model();
        let is_known = |known: &Arc<Model>| Arc::ptr_eq(known, model);
        if !self.model.as_ref().is_some_and(is_known) {
            self.model = Some(Arc::clone(model));
            let longest = open.bounds.size().into_iter().fold(0.0, f32::max);
            // Keep the choice after a rebuild or an undo, to try another one.
            if (longest - self.longest).abs() > longest * 0.01 || self.detail <= 0.0 {
                self.longest = longest;
                self.detail = round(f64::from(longest) / DETAILS);
                self.typing = None;
                self.problem = None;
            }
            self.parts = vec![true; model.parts.len()];
            self.is_chosen = false;
            self.estimate = None;
        }
        // Good parts lose detail for nothing, so leave those out if others
        // have problems.
        if !self.is_chosen
            && let CheckState::Done(findings) = open.check_state()
        {
            self.is_chosen = true;
            let serious = findings.iter().filter(|found| found.kind.is_serious());
            let bad = serious.flat_map(|found| &found.places);
            let mut has_problem = vec![false; self.parts.len()];
            for spot in bad {
                has_problem[spot.part] = true;
            }
            if has_problem.contains(&true) {
                self.parts = has_problem;
                self.estimate = None;
            }
        }
    }

    /// Returns true if the person pressed Enter in the box.
    fn detail_box(&mut self, ui: &mut egui::Ui, unit: Unit) -> bool {
        let label = ui.label(RichText::new(text::REBUILD_DETAIL).strong());
        ui.label(RichText::new(text::REBUILD_DETAIL_ABOUT).small());
        let row = ui.horizontal(|ui| {
            let shown = self.typing.clone();
            let mut value = shown.unwrap_or_else(|| unit.number(self.detail));
            let mut edit = egui::TextEdit::singleline(&mut value).id_salt("rebuild detail");
            if self.problem.is_some() {
                edit = edit.text_color(ui.visuals().error_fg_color);
            }
            let size = [64.0, ui.spacing().interact_size.y];
            let response = ui.add_sized(size, edit).labelled_by(label.id);
            ui.label(unit.symbol());
            if response.changed() {
                match read_length(&value, unit) {
                    Ok(detail) => {
                        self.detail = detail;
                        self.problem = None;
                        self.estimate = None;
                    }
                    Err(problem) => self.problem = Some(problem),
                }
                self.typing = Some(value);
            } else if response.lost_focus() && self.problem.is_none() {
                self.typing = None;
            }
            response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
        });
        row.inner
    }

    fn part_list(&mut self, ui: &mut egui::Ui, model: &Model) {
        ui.add_space(4.0);
        ui.label(RichText::new(text::REBUILD_PARTS).strong());
        ui.label(RichText::new(text::REBUILD_PARTS_ABOUT).small());
        let mut is_changed = false;
        long_list(ui, "parts to rebuild", self.parts.len(), |ui, index| {
            let name = &model.parts[index].name;
            is_changed |= ui.checkbox(&mut self.parts[index], name).changed();
        });
        if is_changed {
            self.estimate = None;
        }
    }
}

/// Lets the person look at the model from before the rebuild.
fn compare(ui: &mut egui::Ui, model: &mut OpenModel) {
    let Some(rebuilt) = model.rebuilt() else {
        return;
    };
    ui.label(RichText::new(text::COMPARE).strong());
    let mut shows_old = rebuilt.shows_old;
    let (old, new) = (rebuilt.old_triangles, model.model().triangle_count());
    before_after(ui, &mut shows_old);
    ui.label(text::triangles_changed(old, new));
    ui.add_space(8.0);
    if let Some(rebuilt) = model.rebuilt_mut() {
        rebuilt.shows_old = shows_old;
    }
}

/// Chooses which model is shown.
pub fn before_after(ui: &mut egui::Ui, shows_old: &mut bool) {
    ui.horizontal(|ui| {
        ui.selectable_value(shows_old, true, text::BEFORE);
        ui.selectable_value(shows_old, false, text::AFTER);
    });
}

/// Leaves two digits that say something.
fn round(value: f64) -> f64 {
    if value <= 0.0 || !value.is_finite() {
        return 1.0;
    }
    let step = 10.0_f64.powf(value.log10().floor() - 1.0);
    (value / step).round() * step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_detail_size_is_a_short_number() {
        for (value, expected) in [(0.3999, 0.4), (0.6782, 0.68), (12.34, 12.0), (0.0, 1.0)] {
            assert!((round(value) - expected).abs() < 1e-9, "{value}");
        }
    }
}
