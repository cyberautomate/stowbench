//! The fit to printer tool: cuts that leave pieces small enough for a
//! printer, which the person can move before cutting.

use std::sync::{Arc, Mutex};

use eframe::Storage;
use eframe::egui::{self, Color32, Pos2, RichText, Stroke};
use glam::{DVec3, Mat4};
use stowbench_engine::{
    Command, FitCut, FitPiece, MARGIN, Model, PRINTERS, Peg, PrinterSpace, ProblemKind, pieces,
    suggest_cuts, too_big,
};

use crate::app::progress_bar;
use crate::brush::on_screen;
use crate::look;
use crate::session::{CheckState, OpenModel};
use crate::settings::Unit;
use crate::text;

pub struct FitTool {
    /// The printer chosen, by its position in [`FitTool::printers`].
    chosen: usize,
    /// Printers the person added, kept between visits.
    own: Vec<PrinterSpace>,
    /// The printer being typed in.
    new_name: String,
    new_size: [f64; 3],
    margin: f64,
    cuts: Vec<FitCut>,
    /// The parts that are too big, and that the cuts go through.
    parts: Vec<usize>,
    /// What the cuts were suggested for: the model, the printer's space and
    /// the margin. They are suggested again when one of these changes.
    suggested_for: Option<(Arc<Model>, [f64; 3], f64)>,
    /// True if the margin leaves no space on the printer.
    no_space: bool,
    numbers: bool,
    connectors: bool,
    found: Option<Found>,
}

/// The pieces that some cuts leave, worked out in the background.
struct Found {
    model: Arc<Model>,
    cuts: Vec<FitCut>,
    space: [f64; 3],
    margin: f64,
    pieces: Arc<Mutex<Option<Vec<FitPiece>>>>,
}

/// What the person asked for in the panel.
pub enum FitAsk {
    Fit(Command),
    Repair,
}

const PLANE_COLOR: Color32 = Color32::from_rgba_unmultiplied_const(70, 150, 240, 40);
const EDGE_COLOR: Color32 = Color32::from_rgb(90, 170, 255);
const TOO_BIG_COLOR: Color32 = Color32::from_rgb(230, 80, 60);

/// Where the printers the person added are kept, one to a line: the name, then
/// the three sizes in millimetres, with tabs between.
const OWN_PRINTERS: &str = "printers";
const CHOSEN_PRINTER: &str = "printer";

impl Default for FitTool {
    fn default() -> Self {
        Self {
            chosen: 1,
            own: Vec::new(),
            new_name: String::new(),
            new_size: [220.0, 220.0, 250.0],
            margin: MARGIN,
            cuts: Vec::new(),
            parts: Vec::new(),
            suggested_for: None,
            no_space: false,
            numbers: true,
            connectors: true,
            found: None,
        }
    }
}

impl FitTool {
    /// Loads the printers the person added, and the one last chosen.
    pub fn load(storage: Option<&dyn Storage>) -> Self {
        let mut tool = Self::default();
        let Some(storage) = storage else {
            return tool;
        };
        tool.own = storage
            .get_string(OWN_PRINTERS)
            .map(|saved| read_printers(&saved))
            .unwrap_or_default();
        if let Some(name) = storage.get_string(CHOSEN_PRINTER)
            && let Some(at) = tool.printers().iter().position(|p| p.name == name)
        {
            tool.chosen = at;
        }
        tool
    }

    pub fn save(&self, storage: &mut dyn Storage) {
        storage.set_string(OWN_PRINTERS, write_printers(&self.own));
        if let Some(printer) = self.printers().get(self.chosen) {
            storage.set_string(CHOSEN_PRINTER, printer.name.clone());
        }
    }

    /// The printers that come with the app, then the person's own.
    fn printers(&self) -> Vec<PrinterSpace> {
        PRINTERS
            .iter()
            .map(|&(name, size)| PrinterSpace {
                name: name.to_owned(),
                size,
            })
            .chain(self.own.iter().cloned())
            .collect()
    }

    /// The build space of the chosen printer.
    pub fn space(&self) -> [f64; 3] {
        let printers = self.printers();
        printers
            .get(self.chosen)
            .or(printers.first())
            .map_or([0.0; 3], |p| p.size)
    }

    /// Suggests the cuts again if the model, the printer or the margin
    /// changed.
    fn suggest(&mut self, model: &OpenModel, again: bool) {
        let now = model.model();
        let space = self.space();
        let is_current = self.suggested_for.as_ref().is_some_and(|(m, s, margin)| {
            Arc::ptr_eq(m, now) && *s == space && *margin == self.margin
        });
        if is_current && !again {
            return;
        }
        self.parts = too_big(now, space, self.margin);
        let suggested = suggest_cuts(now, &self.parts, space, self.margin);
        self.no_space = suggested.is_none();
        self.cuts = suggested.unwrap_or_default();
        self.suggested_for = Some((Arc::clone(now), space, self.margin));
    }

    /// Starts working out the pieces again if anything they depend on
    /// changed, and gives the last pieces found.
    fn pieces(&mut self, ui: &egui::Ui, model: &OpenModel) -> Option<Vec<FitPiece>> {
        let now = model.model();
        let space = self.space();
        let is_current = self.found.as_ref().is_some_and(|found| {
            Arc::ptr_eq(&found.model, now)
                && found.cuts == self.cuts
                && found.space == space
                && found.margin == self.margin
        });
        if !is_current {
            let result = Arc::new(Mutex::new(None));
            let (into, model_now, cuts, parts, margin) = (
                Arc::clone(&result),
                Arc::clone(now),
                self.cuts.clone(),
                self.parts.clone(),
                self.margin,
            );
            let context = ui.ctx().clone();
            std::thread::spawn(move || {
                let found = pieces(&model_now, &cuts, &parts, space, margin);
                *into.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
                context.request_repaint();
            });
            self.found = Some(Found {
                model: Arc::clone(now),
                cuts: self.cuts.clone(),
                space,
                margin: self.margin,
                pieces: result,
            });
        }
        let found = self.found.as_ref()?;
        found
            .pieces
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Shows the panel. `peg` is the one set in the connectors tool. Returns
    /// what the person asked for.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut OpenModel,
        unit: Unit,
        peg: &Peg,
    ) -> Option<FitAsk> {
        look::heading(ui, text::TOOL_FIT);
        ui.label(text::FIT_ABOUT);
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
                ui.label(text::CUT_REPAIR_FIRST);
                ui.add_space(4.0);
                return ui
                    .button(text::CUT_TO_REPAIR)
                    .clicked()
                    .then_some(FitAsk::Repair);
            }
        }
        self.printer_settings(ui, unit);
        self.suggest(model, false);
        ui.add_space(8.0);
        ui.label(RichText::new(text::FIT_CUTS).strong());
        if self.no_space {
            ui.label(RichText::new(text::FIT_NO_SPACE).color(ui.visuals().warn_fg_color));
            return None;
        }
        self.cut_list(ui, model, unit);
        let found = self.pieces(ui, model);
        let warn = ui.visuals().warn_fg_color;
        let mut can_cut = !self.cuts.is_empty();
        match &found {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(text::FIT_MEASURING);
                });
                can_cut = false;
            }
            Some(found) if self.cuts.is_empty() => {
                if found.iter().all(|piece| piece.fits) {
                    ui.label(if self.parts.is_empty() && model.model().parts.len() > 1 {
                        text::FIT_ALL_FIT
                    } else {
                        text::FIT_FITS
                    });
                } else {
                    ui.label(RichText::new(text::FIT_TOO_BIG_UNCUT).color(warn));
                }
            }
            Some(found) => {
                let too_big: Vec<(usize, &FitPiece)> = found
                    .iter()
                    .enumerate()
                    .filter(|(_, piece)| !piece.fits)
                    .collect();
                ui.label(text::fit_pieces(found.len(), too_big.len()));
                for (index, piece) in too_big {
                    let [x, y, z] = piece.size().map(|size| unit.number(size));
                    let size = format!("{x} × {y} × {z} {}", unit.symbol());
                    ui.label(RichText::new(text::fit_too_big(index + 1, &size)).color(warn));
                }
            }
        }
        ui.add_space(8.0);
        ui.checkbox(&mut self.numbers, text::FIT_NUMBERS)
            .on_hover_text(text::FIT_NUMBERS_HINT);
        ui.checkbox(&mut self.connectors, text::FIT_CONNECTORS);
        if self.connectors {
            ui.label(RichText::new(text::fit_peg(peg, unit)).small());
        }
        ui.add_space(4.0);
        if ui
            .add_enabled(can_cut, look::main_button(ui, text::FIT_CUT_BUTTON))
            .clicked()
        {
            return Some(FitAsk::Fit(Command::Fit {
                cuts: self.cuts.clone(),
                parts: self.parts.clone(),
                numbers: self.numbers,
                peg: self.connectors.then_some(*peg),
            }));
        }
        None
    }

    fn printer_settings(&mut self, ui: &mut egui::Ui, unit: Unit) {
        self.printer_choice(ui, unit);
        let per_unit = unit.in_millimetres();
        egui::Grid::new("margin").num_columns(2).show(ui, |ui| {
            let label = ui.label(text::FIT_MARGIN);
            let mut shown = self.margin / per_unit;
            let value = egui::DragValue::new(&mut shown)
                .range(0.0..=50.0 / per_unit)
                .speed(0.1 / per_unit)
                .max_decimals(if unit == Unit::Inches { 3 } else { 1 })
                .suffix(format!(" {}", unit.symbol()));
            if ui
                .add(value)
                .labelled_by(label.id)
                .on_hover_text(text::FIT_MARGIN_HINT)
                .changed()
            {
                self.margin = shown * per_unit;
            }
            ui.end_row();
        });
    }

    /// The list of printers, and a way to add one's own. Arrange uses the
    /// same printer.
    pub fn printer_choice(&mut self, ui: &mut egui::Ui, unit: Unit) {
        let printers = self.printers();
        self.chosen = self.chosen.min(printers.len().saturating_sub(1));
        ui.label(RichText::new(text::FIT_PRINTER).strong());
        let size_text = |p: &PrinterSpace| {
            let [x, y, z] = p.size.map(|size| unit.number(size));
            format!("{} ({x} × {y} × {z} {})", p.name, unit.symbol())
        };
        egui::ComboBox::from_id_salt("printer")
            .width(ui.available_width())
            .selected_text(printers.get(self.chosen).map(size_text).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (index, printer) in printers.iter().enumerate() {
                    ui.selectable_value(&mut self.chosen, index, size_text(printer));
                }
            });
        let own_at = self.chosen.checked_sub(PRINTERS.len());
        if let Some(at) = own_at
            && ui.small_button(text::FIT_FORGET).clicked()
        {
            self.own.remove(at);
            self.chosen = 0;
        }
        let per_unit = unit.in_millimetres();
        egui::CollapsingHeader::new(text::FIT_OWN)
            .id_salt("own printer")
            .show(ui, |ui| {
                egui::Grid::new("own printer grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        let label = ui.label(text::FIT_OWN_NAME);
                        ui.text_edit_singleline(&mut self.new_name)
                            .labelled_by(label.id);
                        ui.end_row();
                        for (axis, name) in [text::FIT_ACROSS, text::FIT_DEEP, text::FIT_HIGH]
                            .into_iter()
                            .enumerate()
                        {
                            let label = ui.label(name);
                            let mut shown = self.new_size[axis] / per_unit;
                            let value = egui::DragValue::new(&mut shown)
                                .range(10.0 / per_unit..=2000.0 / per_unit)
                                .speed(1.0 / per_unit)
                                .suffix(format!(" {}", unit.symbol()));
                            if ui.add(value).labelled_by(label.id).changed() {
                                self.new_size[axis] = shown * per_unit;
                            }
                            ui.end_row();
                        }
                    });
                let name = self.new_name.trim().to_owned();
                let is_new = !name.is_empty() && !printers.iter().any(|p| p.name == name);
                if ui
                    .add_enabled(is_new, egui::Button::new(text::FIT_KEEP))
                    .clicked()
                {
                    self.own.push(PrinterSpace {
                        name,
                        size: self.new_size,
                    });
                    self.chosen = PRINTERS.len() + self.own.len() - 1;
                    self.new_name.clear();
                }
            });
    }

    /// The cuts, each with its position, and buttons to add, remove and
    /// suggest them again.
    fn cut_list(&mut self, ui: &mut egui::Ui, model: &OpenModel, unit: Unit) {
        let bounds = model.bounds;
        let per_unit = unit.in_millimetres();
        let mut remove = None;
        egui::Grid::new("fit cuts").num_columns(3).show(ui, |ui| {
            for (index, cut) in self.cuts.iter_mut().enumerate() {
                let axis = ["X", "Y", "Z"][cut.axis.min(2)];
                let label = ui.label(text::fit_cut(index + 1, axis));
                let low = f64::from(bounds.min[cut.axis]) / per_unit;
                let high = f64::from(bounds.max[cut.axis]) / per_unit;
                let mut shown = cut.at / per_unit;
                let value = egui::DragValue::new(&mut shown)
                    .range(low..=high)
                    .speed(0.5 / per_unit)
                    .max_decimals(if unit == Unit::Inches { 3 } else { 1 })
                    .suffix(format!(" {}", unit.symbol()));
                if ui
                    .add(value)
                    .labelled_by(label.id)
                    .on_hover_text(text::FIT_MOVE_HINT)
                    .changed()
                {
                    cut.at = shown * per_unit;
                }
                if ui
                    .small_button(text::FIT_REMOVE)
                    .on_hover_text(text::FIT_REMOVE_HINT)
                    .clicked()
                {
                    remove = Some(index);
                }
                ui.end_row();
            }
        });
        if let Some(index) = remove {
            self.cuts.remove(index);
        }
        ui.horizontal(|ui| {
            ui.label(text::FIT_ADD);
            for (axis, name) in ["X", "Y", "Z"].into_iter().enumerate() {
                if ui.small_button(name).clicked() {
                    let middle = (f64::from(bounds.min[axis]) + f64::from(bounds.max[axis])) / 2.0;
                    self.cuts.push(FitCut { axis, at: middle });
                }
            }
        });
        if ui.small_button(text::FIT_SUGGEST).clicked() {
            self.suggest(model, true);
        }
    }

    /// Draws each cut over the model, across the box round it, and the
    /// pieces that are too big.
    pub fn draw(&self, ui: &egui::Ui, rect: egui::Rect, model: &OpenModel, to_screen: Mat4) {
        let bounds = model.bounds;
        let low = DVec3::from(bounds.min.map(f64::from));
        let high = DVec3::from(bounds.max.map(f64::from));
        let middle = (low + high) / 2.0;
        let painter = ui.painter_at(rect);
        let place = |p: DVec3| on_screen(to_screen, rect, (p - middle).as_vec3());
        for cut in &self.cuts {
            let (one, other) = ((cut.axis + 1) % 3, (cut.axis + 2) % 3);
            let corner = |a: f64, b: f64| {
                let mut p = DVec3::ZERO;
                p[cut.axis] = cut.at;
                p[one] = a;
                p[other] = b;
                p
            };
            let corners: Vec<Pos2> = [
                corner(low[one], low[other]),
                corner(high[one], low[other]),
                corner(high[one], high[other]),
                corner(low[one], high[other]),
            ]
            .into_iter()
            .filter_map(place)
            .collect();
            if corners.len() == 4 {
                painter.add(egui::Shape::convex_polygon(
                    corners,
                    PLANE_COLOR,
                    Stroke::new(1.5, EDGE_COLOR),
                ));
            }
        }
        let Some(found) = &self.found else {
            return;
        };
        let pieces = found.pieces.lock().unwrap_or_else(|p| p.into_inner());
        for piece in pieces.iter().flatten().filter(|piece| !piece.fits) {
            let (a, b) = (DVec3::from(piece.low), DVec3::from(piece.high));
            let corner = |bits: usize| {
                DVec3::new(
                    if bits & 1 == 0 { a.x } else { b.x },
                    if bits & 2 == 0 { a.y } else { b.y },
                    if bits & 4 == 0 { a.z } else { b.z },
                )
            };
            for (from, to) in [
                (0, 1),
                (1, 3),
                (3, 2),
                (2, 0),
                (4, 5),
                (5, 7),
                (7, 6),
                (6, 4),
                (0, 4),
                (1, 5),
                (2, 6),
                (3, 7),
            ] {
                if let (Some(p), Some(q)) = (place(corner(from)), place(corner(to))) {
                    painter.line_segment([p, q], Stroke::new(2.0, TOO_BIG_COLOR));
                }
            }
        }
    }
}

fn read_printers(saved: &str) -> Vec<PrinterSpace> {
    saved
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let name = fields.next()?.trim().to_owned();
            let size: Vec<f64> = fields.filter_map(|f| f.trim().parse().ok()).collect();
            let size: [f64; 3] = size.try_into().ok()?;
            let makes_sense = !name.is_empty() && size.iter().all(|&s| s.is_finite() && s > 0.0);
            makes_sense.then_some(PrinterSpace { name, size })
        })
        .collect()
}

fn write_printers(printers: &[PrinterSpace]) -> String {
    printers
        .iter()
        .map(|p| {
            let name = p.name.replace(['\t', '\n', '\r'], " ");
            format!("{name}\t{}\t{}\t{}", p.size[0], p.size[1], p.size[2])
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_printers_are_kept_and_nonsense_is_left_out() {
        let printers = vec![
            PrinterSpace {
                name: "My big one".to_owned(),
                size: [400.0, 400.0, 450.0],
            },
            PrinterSpace {
                name: "Tab\there".to_owned(),
                size: [100.5, 120.0, 90.0],
            },
        ];
        let saved = write_printers(&printers);
        let read = read_printers(&saved);
        assert_eq!(read[0], printers[0]);
        assert_eq!(read[1].name, "Tab here");
        assert_eq!(read[1].size, printers[1].size);
        assert!(read_printers("broken\t1\t2\nno size\nzero\t0\t1\t1").is_empty());
    }
}
