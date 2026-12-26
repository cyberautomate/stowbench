//! The paint tool: its panel, and what the person chose there.

use eframe::egui::{self, RichText, Sense};
use stowbench_engine::{Command, Filament, FilamentNumber, FillArea, Model, PaletteChange, Target};

use crate::app::{long_list, progress_bar};
use crate::brush::{BrushTool, Seen};
use crate::session::OpenModel;
use crate::settings::Unit;
use crate::text;

/// The colors that new filaments get, if the model doesn't have them yet.
const COLORS: [[u8; 3]; 10] = [
    [0xFF, 0xFF, 0xFF],
    [0xD9, 0x2B, 0x2B],
    [0xF4, 0xC4, 0x30],
    [0x1F, 0x6F, 0xD1],
    [0x2E, 0x9E, 0x4F],
    [0x1E, 0x1E, 0x1E],
    [0xF2, 0x7C, 0x1E],
    [0x7B, 0x3F, 0xB5],
    [0xF0, 0x8F, 0xB4],
    [0x8A, 0x5A, 0x34],
];

#[derive(Default)]
pub struct PaintTool {
    /// The position of the filament to paint with.
    chosen: usize,
    way: Way,
    brush: BrushTool,
    /// What is in the name box while the person types there.
    name: Option<String>,
    /// True while the person chooses what to use instead of a filament.
    is_removing: bool,
    /// Goes up whenever the next change to a filament is another step to undo.
    step: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Fill(FillArea),
    Brush,
}

impl Default for Way {
    fn default() -> Self {
        Self::Fill(FillArea::Connected)
    }
}

/// A change to the palette, and the step it belongs to.
pub type PaletteStep = (PaletteChange, u64);

impl PaintTool {
    /// Forgets what depends on the model that was open before.
    pub fn start_over(&mut self) {
        *self = Self {
            way: self.way,
            brush: std::mem::take(&mut self.brush),
            step: self.step + 1,
            ..Self::default()
        };
    }

    /// Does the same when another file was opened.
    pub fn forget_model(&mut self) {
        self.start_over();
        self.brush.forget_model();
    }

    pub fn has_brush(&self) -> bool {
        self.way == Way::Brush
    }

    /// The filament to paint with. There is none if the model has no filaments
    /// yet.
    fn filament_for(&self, model: &Model) -> Option<FilamentNumber> {
        number(self.chosen.min(model.palette.len().checked_sub(1)?))
    }

    /// The change for a click on the model.
    pub fn click(&self, model: &Model, target: Target) -> Option<Command> {
        let Way::Fill(area) = self.way else {
            return None;
        };
        Some(Command::Fill {
            target,
            filament: self.filament_for(model)?,
            area,
        })
    }

    /// Paints with the brush. Returns true if the mouse is painting.
    pub fn use_brush(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        seen: &Seen<'_>,
        model: &mut OpenModel,
    ) -> bool {
        let Some(filament) = self.filament_for(model.model()) else {
            return false;
        };
        // Every stroke is a step of its own.
        self.step += 1;
        let step = self.step;
        let brush = &mut self.brush;
        brush.update(ui, response, seen, model, filament, step)
    }

    pub fn brush(&mut self) -> &mut BrushTool {
        &mut self.brush
    }

    /// Shows the panel. Returns the change that the person made there.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut OpenModel,
        unit: Unit,
    ) -> Option<PaletteStep> {
        ui.heading(text::TOOL_PAINT);
        if model.is_busy()
            && let Some((command, progress)) = model.changing()
        {
            ui.label(text::running(command));
            if progress_bar(ui, progress, text::CANCEL) {
                model.cancel_change();
            }
            return None;
        }
        let model = model.model();
        if model.palette.is_empty() {
            ui.label(text::PAINT_START_ABOUT);
            ui.add_space(4.0);
            if !ui.button(text::PAINT_START).clicked() {
                return None;
            }
            // The first is for the model itself, so paint with the second.
            self.start_over();
            self.chosen = 1;
            let filaments = COLORS[..2].iter().map(|&color| plain(color));
            return Some((PaletteChange::Add(filaments.collect()), self.step));
        }
        ui.label(text::PAINT_ABOUT);
        ui.add_space(8.0);

        ui.label(RichText::new(text::PAINT_WAY).strong());
        let connected = Way::Fill(FillArea::Connected);
        ui.radio_value(&mut self.way, connected, text::PAINT_CONNECTED)
            .on_hover_text(text::PAINT_CONNECTED_HINT);
        let part = Way::Fill(FillArea::Part);
        ui.radio_value(&mut self.way, part, text::PAINT_PART);
        ui.radio_value(&mut self.way, Way::Brush, text::PAINT_BRUSH);
        if self.has_brush() {
            self.brush.show(ui, unit);
        }
        ui.add_space(8.0);

        ui.label(RichText::new(text::FILAMENTS).strong());
        // Undo can make the list shorter.
        self.chosen = self.chosen.min(model.palette.len() - 1);
        let before = self.chosen;
        long_list(ui, "palette", model.palette.len(), |ui, index| {
            if filament_row(ui, model, index, index == before) {
                self.chosen = index;
            }
        });
        if self.chosen != before {
            self.name = None;
            self.is_removing = false;
            self.step += 1;
        }
        let mut change = None;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(text::PAINT_ADD).clicked() {
                let is_new = |color: &&[u8; 3]| model.palette.iter().all(|f| f.color != **color);
                let next = COLORS[model.palette.len() % COLORS.len()];
                let color = COLORS.iter().find(is_new).copied().unwrap_or(next);
                change = Some(PaletteChange::Add(vec![plain(color)]));
                self.start_over();
                self.chosen = model.palette.len();
            }
            let remove = ui.button(text::PAINT_REMOVE);
            if remove.clicked()
                && change.is_none()
                && let Some(number) = number(self.chosen)
            {
                if model.palette.len() > 1 && model.uses(number) {
                    self.is_removing = true;
                } else {
                    change = Some(PaletteChange::Remove {
                        number,
                        replacement: None,
                    });
                }
            }
        });
        if change.is_none() {
            change = if self.is_removing {
                self.replacement(ui, model)
            } else {
                self.filament(ui, model)
            };
        }
        if let Some(PaletteChange::Remove { replacement, .. }) = &change {
            // Go on with the filament that takes its place.
            let removed = self.chosen;
            self.start_over();
            if let Some(new) = replacement {
                let new = usize::from(new.get()) - 1;
                self.chosen = if new > removed { new - 1 } else { new };
            }
        }
        change.map(|change| (change, self.step))
    }

    /// Asks which filament takes the place of the chosen one.
    fn replacement(&mut self, ui: &mut egui::Ui, model: &Model) -> Option<PaletteChange> {
        ui.add_space(8.0);
        ui.label(text::replace_filament(self.chosen + 1));
        let mut replacement = None;
        let others: Vec<_> = (0..model.palette.len())
            .filter(|&index| index != self.chosen)
            .collect();
        long_list(ui, "replacement", others.len(), |ui, row| {
            if filament_row(ui, model, others[row], false) {
                replacement = number(others[row]);
            }
        });
        if ui.button(text::CANCEL).clicked() {
            self.is_removing = false;
        }
        Some(PaletteChange::Remove {
            number: number(self.chosen)?,
            replacement: Some(replacement?),
        })
    }

    /// Lets the person change the name and color of the chosen filament.
    fn filament(&mut self, ui: &mut egui::Ui, model: &Model) -> Option<PaletteChange> {
        let mut filament = model.palette[self.chosen].clone();
        let mut is_changed = false;
        let mut is_busy = false;
        ui.add_space(8.0);
        egui::Grid::new("filament").num_columns(2).show(ui, |ui| {
            let label = ui.label(text::PAINT_COLOR);
            let color = ui
                .color_edit_button_srgb(&mut filament.color)
                .labelled_by(label.id);
            is_changed |= color.changed();
            // Dragging through many colors is one step.
            is_busy |= ui.input(|input| input.pointer.any_down());
            ui.end_row();

            let label = ui.label(text::PAINT_NAME);
            let own = filament.name.clone().unwrap_or_default();
            let mut name = self.name.take().unwrap_or(own);
            let input = ui
                .add(
                    egui::TextEdit::singleline(&mut name)
                        .hint_text(text::PAINT_NAME_HINT)
                        .desired_width(140.0),
                )
                .labelled_by(label.id);
            if input.changed() {
                let name = name.trim();
                filament.name = (!name.is_empty()).then(|| name.to_owned());
                is_changed = true;
            }
            if input.has_focus() {
                self.name = Some(name);
                is_busy = true;
            }
            ui.end_row();
        });
        let step = PaletteChange::Change {
            number: number(self.chosen)?,
            filament,
        };
        if !is_changed && !is_busy {
            self.step += 1;
        }
        is_changed.then_some(step)
    }
}

/// The number that slicers show for a place in the palette.
fn number(index: usize) -> Option<FilamentNumber> {
    FilamentNumber::new(u16::try_from(index + 1).ok()?)
}

fn plain(color: [u8; 3]) -> Filament {
    Filament {
        name: None,
        profile: None,
        color,
    }
}

/// One filament in a list. Returns true if it was clicked.
fn filament_row(ui: &mut egui::Ui, model: &Model, index: usize, is_chosen: bool) -> bool {
    let filament = &model.palette[index];
    let name = text::filament(index + 1, filament.name.as_deref());
    ui.horizontal(|ui| {
        let swatch = swatch(ui, filament.color);
        let label = ui.selectable_label(is_chosen, &name).on_hover_text(&name);
        swatch.clicked() || label.clicked()
    })
    .inner
}

/// A small square in the color of a filament.
pub fn swatch(ui: &mut egui::Ui, [red, green, blue]: [u8; 3]) -> egui::Response {
    let size = egui::Vec2::splat(ui.spacing().icon_width);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    ui.painter().rect(
        rect,
        2.0,
        egui::Color32::from_rgb(red, green, blue),
        ui.visuals().widgets.noninteractive.fg_stroke,
        egui::StrokeKind::Inside,
    );
    response
}
