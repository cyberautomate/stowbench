//! The paint tool: its panel, and what the person chose there.

use eframe::egui::{self, RichText, Sense};
use std::sync::Arc;

use stowbench_engine::{
    Band, Command, Filament, FilamentNumber, FillArea, Model, PaletteChange, Target, fill_area,
};

use crate::app::{long_list, progress_bar};
use crate::brush::{BrushTool, Seen};
use crate::look;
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

pub struct PaintTool {
    /// The position of the filament to paint with.
    chosen: usize,
    way: Way,
    /// How far the surface may bend inside an edge fill, in degrees.
    degrees: u8,
    /// The bottom and top of the band, as heights above the bottom of the
    /// model, in millimetres. There are none until the person chooses it.
    band: Option<[f64; 2]>,
    /// The triangles of the part that the last edge fill would color.
    edge_area: Option<Vec<bool>>,
    brush: BrushTool,
    /// What is in the name box while the person types there.
    name: Option<String>,
    /// True while the person chooses what to use instead of a filament.
    is_removing: bool,
    /// Goes up whenever the next change to a filament is another step to undo.
    step: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Way {
    #[default]
    Connected,
    Part,
    Edges,
    Band,
    Brush,
}

impl Default for PaintTool {
    fn default() -> Self {
        Self {
            chosen: 0,
            way: Way::default(),
            degrees: 30,
            band: None,
            edge_area: None,
            brush: BrushTool::default(),
            name: None,
            is_removing: false,
            step: 0,
        }
    }
}

/// A change to the palette, and the step it belongs to.
pub type PaletteStep = (PaletteChange, u64);

impl PaintTool {
    /// Forgets what depends on the model that was open before.
    pub fn start_over(&mut self) {
        *self = Self {
            way: self.way,
            degrees: self.degrees,
            band: self.band,
            brush: std::mem::take(&mut self.brush),
            step: self.step + 1,
            ..Self::default()
        };
    }

    /// Does the same when another file was opened.
    pub fn forget_model(&mut self) {
        self.start_over();
        self.band = None;
        self.brush.forget_model();
    }

    /// True if the model shows what a click or the panel would paint.
    pub fn has_preview(&self) -> bool {
        matches!(self.way, Way::Edges | Way::Band)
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
        let area = match self.way {
            Way::Connected => FillArea::Connected,
            Way::Part => FillArea::Part,
            _ => return None,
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

    /// Shows what an edge fill would color, where the mouse is, and paints it
    /// with a click.
    pub fn hover_edges(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        seen: &Seen<'_>,
        model: &mut OpenModel,
    ) {
        if self.way != Way::Edges {
            return;
        }
        let Some(filament) = self.filament_for(model.model()) else {
            return;
        };
        let Some(surfaces) = self.brush.surfaces(ui.ctx(), model.model()) else {
            return;
        };
        let hit = response.hover_pos().and_then(|spot| {
            let (start, direction) = seen.line_through(spot);
            let visible = &model.visible;
            surfaces.first_hit(model.model(), start.into(), direction.into(), visible)
        });
        let Some(hit) = hit else {
            model.hide_paint();
            self.edge_area = None;
            return;
        };
        if !response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let degrees = self.degrees;
        let area = FillArea::Edges { degrees };
        let is_shown = |command: &Command| match command {
            Command::Fill {
                target,
                filament: shown,
                area: shown_area,
            } => target.part == hit.target.part && *shown == filament && *shown_area == area,
            _ => false,
        };
        let is_inside = |area: &Vec<bool>| area.get(hit.target.triangle) == Some(&true);
        let is_known = model
            .paint_preview()
            .is_some_and(|preview| is_shown(&preview.command))
            && self.edge_area.as_ref().is_some_and(is_inside);
        if !is_known {
            let Some(found) = surfaces.edge_area(model.model(), hit.target, degrees) else {
                return;
            };
            let new = fill_area(model.model(), hit.target.part, &found, filament);
            let command = Command::Fill {
                target: hit.target,
                filament,
                area,
            };
            model.show_paint(command, new);
            self.edge_area = Some(found);
        }
        if response.clicked_by(egui::PointerButton::Primary) {
            model.apply_paint();
        }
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
        look::heading(ui, text::TOOL_PAINT);
        let open = model;
        if open.is_busy()
            && let Some((command, progress)) = open.changing()
        {
            ui.label(text::running(command));
            if progress_bar(ui, progress, text::CANCEL) {
                open.cancel_change();
            }
            return None;
        }
        let model = Arc::clone(open.model());
        let model = &*model;
        if model.palette.is_empty() {
            ui.label(text::PAINT_START_ABOUT);
            ui.add_space(4.0);
            if !ui.add(look::main_button(ui, text::PAINT_START)).clicked() {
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
        let ways = [
            (
                Way::Connected,
                text::PAINT_CONNECTED,
                text::PAINT_CONNECTED_HINT,
            ),
            (Way::Part, text::PAINT_PART, text::PAINT_PART_HINT),
            (Way::Edges, text::PAINT_EDGES, text::PAINT_EDGES_HINT),
            (Way::Band, text::PAINT_BAND, text::PAINT_BAND_HINT),
            (Way::Brush, text::PAINT_BRUSH, text::PAINT_BRUSH_HINT),
        ];
        for (way, name, hint) in ways {
            ui.radio_value(&mut self.way, way, name).on_hover_text(hint);
        }
        match self.way {
            Way::Brush => self.brush.show(ui, unit),
            Way::Edges => {
                ui.horizontal(|ui| {
                    let label = ui.label(text::EDGES_ANGLE);
                    let slider = egui::Slider::new(&mut self.degrees, 1..=90).suffix("°");
                    ui.add(slider).labelled_by(label.id);
                });
                ui.label(RichText::new(text::EDGES_HINT).small());
            }
            Way::Band => self.band(ui, open, unit),
            Way::Connected | Way::Part => {}
        }
        if matches!(self.way, Way::Brush | Way::Edges) {
            self.brush.show_preparing(ui);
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

    /// Lets the person choose the band, shows it on the model, and paints it.
    fn band(&mut self, ui: &mut egui::Ui, model: &mut OpenModel, unit: Unit) {
        let Some(filament) = self.filament_for(model.model()) else {
            return;
        };
        let height = f64::from(model.bounds.size()[2]);
        let [mut bottom, mut top] = self.band.unwrap_or([height * 0.4, height * 0.6]);
        let per_unit = unit.in_millimetres();
        egui::Grid::new("band").num_columns(2).show(ui, |ui| {
            for (name, value) in [(text::BAND_TOP, &mut top), (text::BAND_BOTTOM, &mut bottom)] {
                let label = ui.label(name);
                let mut shown = *value / per_unit;
                let slider = egui::Slider::new(&mut shown, 0.0..=height / per_unit)
                    .clamping(egui::SliderClamping::Never)
                    .max_decimals(if unit == Unit::Inches { 3 } else { 2 })
                    .suffix(format!(" {}", unit.symbol()));
                if ui.add(slider).labelled_by(label.id).changed() {
                    *value = shown * per_unit;
                }
                ui.end_row();
            }
        });
        self.band = Some([bottom, top]);
        ui.label(RichText::new(text::BAND_HINT).small());
        let lowest = f64::from(model.bounds.min[2]);
        let command = Command::Band(Band {
            from: lowest + bottom.min(top),
            to: lowest + bottom.max(top),
            filament,
        });
        let is_shown = model
            .paint_preview()
            .is_some_and(|preview| preview.command == command);
        if !is_shown && let Ok(new) = command.run(model.model()) {
            model.show_paint(command, new);
        }
        let changes = model
            .paint_preview()
            .is_some_and(|preview| preview.changes());
        let button = ui.add_enabled(changes, look::main_button(ui, text::BAND_PAINT));
        if button.clicked() {
            model.apply_paint();
        }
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
