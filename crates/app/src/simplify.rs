//! The simplify tool: its panel, and the settings that the person chose.

use eframe::egui::{self, Key, RichText};
use stowbench_engine::{Amount, Command};

use crate::app::progress_bar;
use crate::look;
use crate::rebuild::before_after;
use crate::resize::{read_length, read_number};
use crate::session::OpenModel;
use crate::settings::Unit;
use crate::text;

pub struct SimplifyTool {
    is_share: bool,
    /// The largest change, in millimetres.
    change: f64,
    /// The share of the triangles to keep, from 0 to 1.
    share: f64,
    /// What is in the text box while the person types there.
    typing: Option<String>,
    /// Why the text in the box can't be used.
    problem: Option<&'static str>,
}

impl Default for SimplifyTool {
    fn default() -> Self {
        Self {
            is_share: false,
            // Too little to see on a print.
            change: 0.05,
            share: 0.5,
            typing: None,
            problem: None,
        }
    }
}

impl SimplifyTool {
    /// Shows the panel. Returns the preview that the person asked for, and
    /// whether to apply the one that is there.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut OpenModel,
        unit: Unit,
    ) -> (Option<Command>, bool) {
        look::heading(ui, text::TOOL_SIMPLIFY);
        ui.label(text::SIMPLIFY_ABOUT);
        ui.add_space(4.0);
        if let Some((command, progress)) = model.changing() {
            ui.label(text::running(command));
            if progress_bar(ui, progress, text::CANCEL) {
                model.cancel_change();
            }
            return (None, false);
        }

        let before = self.is_share;
        ui.radio_value(&mut self.is_share, false, text::SIMPLIFY_CHANGE);
        ui.radio_value(&mut self.is_share, true, text::SIMPLIFY_SHARE);
        if self.is_share != before {
            self.typing = None;
            self.problem = None;
        }
        let about = if self.is_share {
            text::SIMPLIFY_SHARE_ABOUT
        } else {
            text::SIMPLIFY_CHANGE_ABOUT
        };
        ui.label(RichText::new(about).small());
        let enter = self.number_box(ui, unit);
        if let Some(problem) = self.problem {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        ui.add_space(4.0);
        let button = look::main_button(ui, text::SIMPLIFY_PREVIEW);
        let is_usable = self.problem.is_none();
        let is_clicked = ui.add_enabled(is_usable, button).clicked();
        let command = (is_clicked || enter && is_usable && ui.is_enabled()).then_some(
            Command::Simplify(if self.is_share {
                Amount::Share(self.share)
            } else {
                Amount::Change(self.change)
            }),
        );
        (command, preview(ui, model, unit))
    }

    /// Returns true if the person pressed Enter in the box.
    fn number_box(&mut self, ui: &mut egui::Ui, unit: Unit) -> bool {
        let (name, symbol, value) = if self.is_share {
            let value = text::short_number(self.share * 100.0);
            (text::SIMPLIFY_SHARE, "%", value)
        } else {
            let value = self.change / unit.in_millimetres();
            // Enough digits for the smallest length that makes sense.
            let value = format!("{value:.4}");
            let value = value.trim_end_matches('0').trim_end_matches('.');
            (text::SIMPLIFY_CHANGE, unit.symbol(), value.to_owned())
        };
        let row = ui.horizontal(|ui| {
            let mut value = self.typing.clone().unwrap_or(value);
            let mut edit = egui::TextEdit::singleline(&mut value).id_salt("simplify");
            if self.problem.is_some() {
                edit = edit.text_color(ui.visuals().error_fg_color);
            }
            let response = ui.add_sized([64.0, ui.spacing().interact_size.y], edit);
            let label = format!("{name}, {symbol}");
            response.widget_info(|| {
                egui::WidgetInfo::text_edit(ui.is_enabled(), "", &value, label.as_str())
            });
            ui.label(symbol);
            if response.changed() {
                self.type_in(value, unit);
            } else if response.lost_focus() && self.problem.is_none() {
                self.typing = None;
            }
            response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
        });
        row.inner
    }

    fn type_in(&mut self, value: String, unit: Unit) {
        self.problem = if self.is_share {
            match read_number(&value, &["%"]) {
                Ok(share) if share < 100.0 => {
                    self.share = share / 100.0;
                    None
                }
                Ok(_) => Some(text::ERROR_SHARE),
                Err(problem) => Some(problem),
            }
        } else {
            match read_length(&value, unit) {
                Ok(change) => {
                    self.change = change;
                    None
                }
                Err(problem) => Some(problem),
            }
        };
        self.typing = Some(value);
    }
}

/// Shows what would change. Returns true if the person wants to apply it.
fn preview(ui: &mut egui::Ui, model: &mut OpenModel, unit: Unit) -> bool {
    let old = model.model().triangle_count();
    let Some(preview) = model.preview_mut() else {
        return false;
    };
    ui.add_space(8.0);
    let new = preview.triangles();
    if new == old {
        ui.label(text::SIMPLIFY_NOTHING);
        return false;
    }
    ui.label(RichText::new(text::COMPARE).strong());
    before_after(ui, &mut preview.shows_old);
    ui.label(text::triangles_changed(old, new));
    ui.label(text::moved(&unit.small_length(preview.moved)));
    ui.add_space(4.0);
    let mut apply = false;
    let mut discard = false;
    ui.horizontal(|ui| {
        apply = ui
            .add(look::main_button(ui, text::SIMPLIFY_APPLY))
            .clicked();
        discard = ui.button(text::SIMPLIFY_DISCARD).clicked();
    });
    if discard {
        model.discard_preview();
    }
    apply
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_usable_amounts_are_accepted() {
        let mut tool = SimplifyTool::default();
        tool.type_in("0,02".to_owned(), Unit::Millimetres);
        assert!(tool.problem.is_none() && tool.change == 0.02);
        tool.type_in("0".to_owned(), Unit::Millimetres);
        assert!(tool.problem.is_some() && tool.change == 0.02);
        tool.is_share = true;
        tool.type_in("25 %".to_owned(), Unit::Millimetres);
        assert!(tool.problem.is_none() && tool.share == 0.25);
        for text in ["100", "250%", "-1", ""] {
            tool.type_in(text.to_owned(), Unit::Millimetres);
            assert!(tool.problem.is_some() && tool.share == 0.25, "{text}");
        }
    }
}
