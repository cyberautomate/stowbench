//! The resize tool: its panel, and how it reads what the person types.

use eframe::egui::{self, Key, RichText};
use stowbench_engine::{Command, EditError};

use crate::look;
use crate::settings::Unit;
use crate::text;

/// What was chosen so far. It starts over when the model changes.
pub struct ResizeTool {
    in_proportion: bool,
    /// What the width, depth and height will be multiplied by.
    factors: [f64; 3],
    /// The box that is being typed in, with its text and what is wrong with
    /// it. The other boxes follow from `factors`.
    typing: Option<Typing>,
}

struct Typing {
    place: Place,
    text: String,
    problem: Option<&'static str>,
}

/// One of the boxes: a direction, and whether it is a size or a percentage.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Place {
    axis: usize,
    is_percentage: bool,
}

impl Default for ResizeTool {
    fn default() -> Self {
        Self {
            in_proportion: true,
            factors: [1.0; 3],
            typing: None,
        }
    }
}

impl ResizeTool {
    /// Forgets the sizes, but not whether they stay in proportion.
    pub fn start_over(&mut self) {
        self.factors = [1.0; 3];
        self.typing = None;
    }

    fn type_in(&mut self, place: Place, text: String, size: f64, unit: Unit) {
        let factor = if place.is_percentage {
            read_number(&text, &["%"]).map(|value| value / 100.0)
        } else {
            read_length(&text, unit).map(|length| length / size)
        };
        let problem = match factor {
            Ok(factor) if self.in_proportion => {
                self.factors = [factor; 3];
                None
            }
            Ok(factor) => {
                self.factors[place.axis] = factor;
                None
            }
            Err(problem) => Some(problem),
        };
        self.typing = Some(Typing {
            place,
            text,
            problem,
        });
    }

    /// What a box shows when nobody is typing in it.
    fn value(&self, place: Place, size: f64, unit: Unit) -> String {
        let factor = self.factors[place.axis];
        if place.is_percentage {
            text::short_number(factor * 100.0)
        } else {
            unit.number(size * factor)
        }
    }

    /// Shows the panel. `check` tries a change without making it. Returns the
    /// change that the person asked for.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        size: [f32; 3],
        unit: Unit,
        check: impl Fn(&Command) -> Result<(), EditError>,
    ) -> Option<Command> {
        let size = size.map(f64::from);
        look::heading(ui, text::TOOL_RESIZE);
        let was_in_proportion = self.in_proportion;
        ui.checkbox(&mut self.in_proportion, text::IN_PROPORTION)
            .on_hover_text(text::IN_PROPORTION_HINT);
        if self.in_proportion && !was_in_proportion {
            // The directions may differ by now, so follow the first one.
            self.factors = [self.factors[0]; 3];
            self.typing = None;
        }
        ui.add_space(4.0);

        let mut enter = false;
        let grid = egui::Grid::new("resize").num_columns(5).min_col_width(0.0);
        grid.show(ui, |ui| {
            for (axis, name) in [text::WIDTH, text::DEPTH, text::HEIGHT]
                .into_iter()
                .enumerate()
            {
                ui.label(name);
                for (is_percentage, symbol) in [(false, unit.symbol()), (true, "%")] {
                    let place = Place {
                        axis,
                        is_percentage,
                    };
                    // No percentage of nothing gives a size.
                    let is_flat = size[axis] <= 0.0;
                    ui.add_enabled_ui(!is_flat || is_percentage && !self.in_proportion, |ui| {
                        enter |= self.number_box(ui, place, size[axis], unit, name, symbol);
                    });
                    ui.label(symbol);
                }
                ui.end_row();
            }
        });

        let command = Command::Resize(self.factors);
        let problem = self.typing.as_ref().and_then(|typing| typing.problem);
        let problem = problem
            .map(str::to_owned)
            .or_else(|| check(&command).err().map(|error| error.to_string()));
        let is_changed = self.factors != [1.0; 3];
        ui.add_space(4.0);
        if let Some(problem) = &problem {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        } else {
            let sizes = [0, 1, 2].map(|axis| unit.number(size[axis] * self.factors[axis]));
            let sizes = format!("{} {}", sizes.join(" × "), unit.symbol());
            ui.label(text::SIZE_NEW);
            ui.label(RichText::new(sizes).strong());
        }
        ui.add_space(4.0);
        let can_apply = problem.is_none() && is_changed;
        let mut apply = enter && can_apply;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(can_apply, |ui| {
                apply |= ui.add(look::main_button(ui, text::RESIZE_APPLY)).clicked();
            });
            ui.add_enabled_ui(is_changed || problem.is_some(), |ui| {
                if ui.button(text::RESIZE_RESET).clicked() {
                    self.start_over();
                }
            });
        });
        apply.then_some(command)
    }

    /// Returns true if the person pressed Enter in the box.
    fn number_box(
        &mut self,
        ui: &mut egui::Ui,
        place: Place,
        size: f64,
        unit: Unit,
        name: &str,
        symbol: &str,
    ) -> bool {
        let typing = self.typing.as_ref().filter(|typing| typing.place == place);
        let is_wrong = typing.is_some_and(|typing| typing.problem.is_some());
        let mut value = match typing {
            Some(typing) => typing.text.clone(),
            None => self.value(place, size, unit),
        };
        let mut edit = egui::TextEdit::singleline(&mut value).id_salt((
            "resize",
            place.axis,
            place.is_percentage,
        ));
        if is_wrong {
            edit = edit.text_color(ui.visuals().error_fg_color);
        }
        let width = if place.is_percentage { 56.0 } else { 64.0 };
        let response = ui.add_sized([width, ui.spacing().interact_size.y], edit);
        let label = format!("{name}, {symbol}");
        response.widget_info(|| {
            egui::WidgetInfo::text_edit(ui.is_enabled(), "", &value, label.as_str())
        });
        if response.changed() {
            self.type_in(place, value, size, unit);
        } else if response.lost_focus() && !is_wrong {
            // From here on, show the number the usual way again.
            self.typing.take_if(|typing| typing.place == place);
        }
        response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
    }
}

/// Reads a length in millimetres. The unit can be typed after it, and is
/// `unit` if there is none.
pub fn read_length(text: &str, unit: Unit) -> Result<f64, &'static str> {
    let text = text.trim();
    let ends_with = |endings: &[&str]| {
        endings
            .iter()
            .any(|ending| text.to_lowercase().ends_with(ending))
    };
    let (unit, endings): (_, &[&str]) = if ends_with(&["mm"]) {
        (Unit::Millimetres, &["mm"])
    } else if ends_with(&["in", "\""]) {
        (Unit::Inches, &["in", "\""])
    } else {
        (unit, &[])
    };
    Ok(read_number(text, endings)? * unit.in_millimetres())
}

/// Reads a number that is more than zero, and may end in one of `endings`.
pub fn read_number(text: &str, endings: &[&str]) -> Result<f64, &'static str> {
    let text = text.trim().to_lowercase();
    let ending = endings.iter().find_map(|ending| text.strip_suffix(ending));
    let text = ending.unwrap_or(&text).trim();
    if text.is_empty() {
        return Err(text::ERROR_NO_NUMBER);
    }
    // Many people write 12,5 for twelve and a half. But 1,250 could mean two
    // very different things.
    let text = match text.split_once(',') {
        Some((_, after)) if after.len() == 3 || after.contains([',', '.']) => {
            return Err(text::ERROR_COMMA);
        }
        Some((whole, after)) => format!("{whole}.{after}"),
        None => text.to_owned(),
    };
    let is_plain = |c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+');
    let number: f64 = text
        .chars()
        .all(is_plain)
        .then(|| text.parse().ok())
        .flatten()
        .ok_or(text::ERROR_NO_NUMBER)?;
    if number > 0.0 {
        Ok(number)
    } else {
        Err(text::ERROR_NOT_ABOVE_ZERO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Place = Place {
        axis: 2,
        is_percentage: false,
    };
    const PERCENTAGE: Place = Place {
        axis: 1,
        is_percentage: true,
    };

    #[test]
    fn typing_one_size_changes_the_others_in_proportion() {
        let mut tool = ResizeTool::default();
        tool.type_in(SIZE, "80".to_owned(), 40.0, Unit::Millimetres);
        assert_eq!(tool.factors, [2.0; 3]);
        assert_eq!(tool.value(PERCENTAGE, 10.0, Unit::Millimetres), "200");

        tool.type_in(PERCENTAGE, "50 %".to_owned(), 10.0, Unit::Millimetres);
        assert_eq!(tool.factors, [0.5; 3]);

        tool.in_proportion = false;
        tool.type_in(SIZE, "2".to_owned(), 25.4, Unit::Inches);
        assert_eq!(tool.factors, [0.5, 0.5, 2.0]);
    }

    #[test]
    fn a_mistake_is_explained_and_changes_nothing() {
        let mut tool = ResizeTool::default();
        for text in [
            "", "0", "-3", "abc", "1e3", "inf", "nan", "1.2.3", "5 cm", "1,250", "1,250.5",
        ] {
            tool.type_in(SIZE, text.to_owned(), 40.0, Unit::Millimetres);
            assert!(tool.typing.as_ref().unwrap().problem.is_some(), "{text}");
            assert_eq!(tool.factors, [1.0; 3], "{text}");
        }
    }

    #[test]
    fn lengths_can_be_typed_in_several_ways() {
        for (text, unit, millimetres) in [
            ("12.5", Unit::Millimetres, 12.5),
            (" 12,5 ", Unit::Millimetres, 12.5),
            ("2", Unit::Inches, 50.8),
            ("50 MM", Unit::Inches, 50.0),
            ("2in", Unit::Millimetres, 50.8),
            ("2\"", Unit::Millimetres, 50.8),
            (".5", Unit::Millimetres, 0.5),
        ] {
            assert_eq!(read_length(text, unit), Ok(millimetres), "{text}");
        }
    }
}
