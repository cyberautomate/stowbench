//! The arrange tool: lays the shown parts out on the print plates of the
//! printer chosen in Fit to printer.

use std::sync::Arc;

use eframe::egui::{self, Color32, RichText, Stroke};
use glam::{DVec3, Mat4};
use stowbench_engine::{Arrange, Command, GAP, Model, too_big_to_arrange};

use crate::app::progress_bar;
use crate::brush::on_screen;
use crate::fit::FitTool;
use crate::session::OpenModel;
use crate::settings::Unit;
use crate::text;

/// The model, shown parts and options that the too-big list was worked out for, and the list.
type TooBigCache = (Arc<Model>, Vec<bool>, Arrange, Vec<usize>);

pub struct ArrangeTool {
    gap: f64,
    by_color: bool,
    lay_flat: bool,
    /// The parts too big to arrange, and what they were found for.
    too_big: Option<TooBigCache>,
}

/// What the person asked for in the panel.
pub enum ArrangeAsk {
    Arrange(Command),
    Fit,
}

const PLATE_COLOR: Color32 = Color32::from_rgb(120, 130, 150);

impl Default for ArrangeTool {
    fn default() -> Self {
        Self {
            gap: GAP,
            by_color: true,
            lay_flat: false,
            too_big: None,
        }
    }
}

/// The parts that are shown.
fn shown(model: &OpenModel) -> Vec<usize> {
    (0..model.model().parts.len())
        .filter(|&index| model.visible.get(index) != Some(&false))
        .collect()
}

impl ArrangeTool {
    fn options(&self, fit: &FitTool) -> Arrange {
        Arrange {
            space: fit.space(),
            gap: self.gap,
            by_color: self.by_color,
            lay_flat: self.lay_flat,
        }
    }

    /// The shown parts that are too big for the printer, found again when
    /// anything they depend on changes. It is quick, so it isn't done in the
    /// background.
    fn too_big(&mut self, model: &OpenModel, options: Arrange) -> Vec<usize> {
        let now = model.model();
        let is_current = self.too_big.as_ref().is_some_and(|(m, visible, o, _)| {
            Arc::ptr_eq(m, now) && *visible == model.visible && *o == options
        });
        if !is_current {
            let found = too_big_to_arrange(now, &shown(model), &options);
            self.too_big = Some((Arc::clone(now), model.visible.clone(), options, found));
        }
        self.too_big
            .as_ref()
            .map(|(_, _, _, found)| found.clone())
            .unwrap_or_default()
    }

    /// Shows the panel. Returns what the person asked for.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut OpenModel,
        unit: Unit,
        fit: &mut FitTool,
    ) -> Option<ArrangeAsk> {
        ui.heading(text::TOOL_ARRANGE);
        ui.label(text::ARRANGE_ABOUT);
        ui.add_space(4.0);
        if let Some((command, progress)) = model.changing() {
            ui.label(text::running(command));
            if progress_bar(ui, progress, text::CANCEL) {
                model.cancel_change();
            }
            return None;
        }
        fit.printer_choice(ui, unit);
        ui.add_space(8.0);
        let per_unit = unit.in_millimetres();
        egui::Grid::new("arrange gap")
            .num_columns(2)
            .show(ui, |ui| {
                let label = ui.label(text::ARRANGE_GAP);
                let mut shown = self.gap / per_unit;
                let value = egui::DragValue::new(&mut shown)
                    .range(0.0..=50.0 / per_unit)
                    .speed(0.1 / per_unit)
                    .max_decimals(if unit == Unit::Inches { 3 } else { 1 })
                    .suffix(format!(" {}", unit.symbol()));
                if ui
                    .add(value)
                    .labelled_by(label.id)
                    .on_hover_text(text::ARRANGE_GAP_HINT)
                    .changed()
                {
                    self.gap = shown * per_unit;
                }
                ui.end_row();
            });
        ui.checkbox(&mut self.by_color, text::ARRANGE_BY_COLOR)
            .on_hover_text(text::ARRANGE_BY_COLOR_HINT);
        ui.checkbox(&mut self.lay_flat, text::ARRANGE_LAY_FLAT)
            .on_hover_text(text::ARRANGE_LAY_FLAT_HINT);
        ui.add_space(4.0);
        let options = self.options(fit);
        let parts = shown(model);
        let too_big = self.too_big(model, options);
        let mut asked = None;
        if !too_big.is_empty() {
            let warn = ui.visuals().warn_fg_color;
            ui.label(RichText::new(text::arrange_too_big(too_big.len())).color(warn));
            for &index in too_big.iter().take(5) {
                if let Some(part) = model.model().parts.get(index) {
                    ui.label(RichText::new(format!("• {}", part.name)).color(warn));
                }
            }
            if ui.button(text::ARRANGE_TO_FIT).clicked() {
                asked = Some(ArrangeAsk::Fit);
            }
        }
        if let Some(plates) = model.model().plates {
            ui.label(text::arrange_plates(plates.count));
        }
        let can_arrange = parts.len() > too_big.len();
        if ui
            .add_enabled(can_arrange, egui::Button::new(text::ARRANGE_BUTTON))
            .clicked()
        {
            asked = Some(ArrangeAsk::Arrange(Command::Arrange { parts, options }));
        }
        asked
    }
}

/// Draws the outline of each plate, with its number, under the parts.
pub fn draw_plates(ui: &egui::Ui, rect: egui::Rect, model: &OpenModel, to_screen: Mat4) {
    let Some(plates) = model.model().plates else {
        return;
    };
    let bounds = model.bounds;
    let low = DVec3::from(bounds.min.map(f64::from));
    let high = DVec3::from(bounds.max.map(f64::from));
    let middle = (low + high) / 2.0;
    let painter = ui.painter_at(rect);
    let place =
        |x: f64, y: f64| on_screen(to_screen, rect, (DVec3::new(x, y, 0.0) - middle).as_vec3());
    let [width, depth] = plates.size;
    for plate in 0..plates.count {
        let start = plate as f64 * plates.stride;
        let corners: Vec<_> = [
            (start, 0.0),
            (start + width, 0.0),
            (start + width, depth),
            (start, depth),
        ]
        .into_iter()
        .filter_map(|(x, y)| place(x, y))
        .collect();
        if corners.len() == 4 {
            painter.add(egui::Shape::closed_line(
                corners,
                Stroke::new(1.5, PLATE_COLOR),
            ));
        }
        if let Some(spot) = place(start, -0.04 * depth) {
            painter.text(
                spot,
                egui::Align2::LEFT_TOP,
                text::arrange_plate(plate + 1),
                egui::FontId::proportional(13.0),
                PLATE_COLOR,
            );
        }
    }
}
