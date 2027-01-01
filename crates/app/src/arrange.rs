//! The arrange tool: lays the shown parts out on the print plates of the
//! printer chosen in Fit to printer.

use std::sync::Arc;

use eframe::egui::{self, PointerButton, RichText, Stroke};
use glam::{DVec3, Mat4};
use stowbench_engine::{
    Arrange, Command, GAP, Model, Plates, TURN_STEP, Target, footprint, misplaced_groups,
    too_big_to_arrange,
};

use crate::app::progress_bar;
use crate::brush::{Seen, on_screen};
use crate::fit::FitTool;
use crate::look;
use crate::session::OpenModel;
use crate::settings::Unit;
use crate::text;

/// The model, shown parts and options that the too-big list was worked out for, and the list.
type TooBigCache = (Arc<Model>, Vec<bool>, Arrange, Vec<usize>);

/// A group and its outline seen from above.
type Outline = (usize, Vec<[f64; 2]>);

pub struct ArrangeTool {
    gap: f64,
    by_color: bool,
    lay_flat: bool,
    /// Arranging again leaves groups that were moved by hand where they are.
    keep_by_hand: bool,
    /// The parts too big to arrange, and what they were found for.
    too_big: Option<TooBigCache>,
    /// The group that was clicked last, which the turn buttons turn.
    chosen: Option<usize>,
    /// A group being dragged.
    drag: Option<Drag>,
    /// The groups that overlap or hang off their plate, with their outlines,
    /// and the model they were found for.
    misplaced: Option<(Arc<Model>, Vec<Outline>)>,
    /// The outline of the chosen group, and the model it was found for.
    chosen_outline: Option<(Arc<Model>, usize, Vec<[f64; 2]>)>,
}

/// A group being dragged along the plates.
struct Drag {
    group: usize,
    /// The height of the spot that was grabbed. It follows the mouse.
    height: f64,
    from: [f64; 2],
    to: [f64; 2],
    outline: Vec<[f64; 2]>,
}

/// What the person asked for in the panel.
pub enum ArrangeAsk {
    Change(Command),
    Fit,
}

impl Default for ArrangeTool {
    fn default() -> Self {
        Self {
            gap: GAP,
            by_color: true,
            lay_flat: false,
            keep_by_hand: true,
            too_big: None,
            chosen: None,
            drag: None,
            misplaced: None,
            chosen_outline: None,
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
            keep_by_hand: self.keep_by_hand,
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
        look::heading(ui, text::TOOL_ARRANGE);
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
        let now = Arc::clone(model.model());
        if let Some(plates) = &now.plates {
            ui.label(text::arrange_plates(plates.count));
            if !plates.by_hand.is_empty() {
                ui.checkbox(&mut self.keep_by_hand, text::ARRANGE_KEEP)
                    .on_hover_text(text::ARRANGE_KEEP_HINT);
            }
        }
        let can_arrange = parts.len() > too_big.len();
        if ui
            .add_enabled(can_arrange, look::main_button(ui, text::ARRANGE_BUTTON))
            .clicked()
        {
            let options = self.options(fit);
            asked = Some(ArrangeAsk::Change(Command::Arrange { parts, options }));
        }
        if now.plates.is_some() {
            asked = self.by_hand_panel(ui, &now).or(asked);
        }
        asked
    }

    /// The part of the panel about moving parts by hand.
    fn by_hand_panel(&mut self, ui: &mut egui::Ui, model: &Arc<Model>) -> Option<ArrangeAsk> {
        let mut asked = None;
        ui.add_space(8.0);
        ui.label(RichText::new(text::ARRANGE_BY_HAND).weak());
        let misplaced = self.misplaced(model).len();
        if misplaced > 0 {
            let bad = ui.visuals().error_fg_color;
            ui.label(RichText::new(text::arrange_misplaced(misplaced)).color(bad));
        }
        let group = self.chosen.filter(|&group| group < model.groups.len())?;
        let name = model
            .parts
            .iter()
            .find(|part| part.group == group)
            .map(|part| part.name.as_str())
            .unwrap_or_default();
        ui.add_space(4.0);
        ui.label(text::arrange_chosen(name));
        ui.horizontal(|ui| {
            for (label, turn) in [
                (text::ARRANGE_TURN_LEFT, TURN_STEP),
                (text::ARRANGE_TURN_RIGHT, -TURN_STEP),
            ] {
                if ui
                    .button(label)
                    .on_hover_text(text::ARRANGE_TURN_HINT)
                    .clicked()
                {
                    asked = Some(ArrangeAsk::Change(Command::Move {
                        group,
                        shift: [0.0, 0.0],
                        turn,
                    }));
                }
            }
        });
        asked
    }

    /// The groups that overlap or hang off their plate, with their outlines.
    fn misplaced(&mut self, model: &Arc<Model>) -> &[Outline] {
        let is_current = self
            .misplaced
            .as_ref()
            .is_some_and(|(found_for, _)| Arc::ptr_eq(found_for, model));
        if !is_current {
            let found = misplaced_groups(model)
                .into_iter()
                .map(|group| (group, footprint(model, group)))
                .collect();
            self.misplaced = Some((Arc::clone(model), found));
        }
        self.misplaced
            .as_ref()
            .map(|(_, found)| found.as_slice())
            .unwrap_or_default()
    }

    fn chosen_outline(&mut self, model: &Arc<Model>) -> Option<&[[f64; 2]]> {
        let group = self.chosen.filter(|&group| group < model.groups.len())?;
        let is_current = self
            .chosen_outline
            .as_ref()
            .is_some_and(|(found_for, of, _)| Arc::ptr_eq(found_for, model) && *of == group);
        if !is_current {
            self.chosen_outline = Some((Arc::clone(model), group, footprint(model, group)));
        }
        self.chosen_outline
            .as_ref()
            .map(|(_, _, outline)| outline.as_slice())
    }

    /// Forgets the chosen group, for another model.
    pub fn forget_model(&mut self) {
        self.chosen = None;
        self.drag = None;
        self.misplaced = None;
        self.chosen_outline = None;
    }

    /// Picks up, drags and drops groups with the left button, and chooses
    /// the group that is clicked. Returns true while a group is being
    /// dragged, when the mouse doesn't turn the view, and the move when it is
    /// dropped.
    pub fn use_mouse(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        seen: &Seen,
        model: &OpenModel,
    ) -> (bool, Option<Command>) {
        let now = model.model();
        if now.plates.is_none() || model.changing().is_some() {
            self.drag = None;
            return (false, None);
        }
        let shift = ui.input(|input| input.modifiers.shift);
        if response.drag_started_by(PointerButton::Primary) && !shift {
            let origin = ui.input(|input| input.pointer.press_origin());
            if let Some((group, height)) = origin.and_then(|spot| grabbed(seen, model, spot))
                && let Some(from) = origin.and_then(|spot| on_level(seen, spot, height))
            {
                self.chosen = Some(group);
                self.drag = Some(Drag {
                    group,
                    height,
                    from,
                    to: from,
                    outline: footprint(now, group),
                });
            }
        }
        if response.clicked_by(PointerButton::Primary) {
            self.chosen = response
                .interact_pointer_pos()
                .and_then(|spot| grabbed(seen, model, spot))
                .map(|(group, _)| group);
        }
        let Some(drag) = &mut self.drag else {
            return (false, None);
        };
        if let Some(spot) = response.interact_pointer_pos()
            && let Some(to) = on_level(seen, spot, drag.height)
        {
            drag.to = to;
        }
        if response.dragged_by(PointerButton::Primary) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            return (true, None);
        }
        // Dropped.
        let Some(drag) = self.drag.take() else {
            return (false, None);
        };
        let shift = [drag.to[0] - drag.from[0], drag.to[1] - drag.from[1]];
        let has_moved = shift[0].hypot(shift[1]) > 0.01;
        let command = has_moved.then_some(Command::Move {
            group: drag.group,
            shift,
            turn: 0.0,
        });
        (true, command)
    }

    /// Draws the outlines of groups that overlap or hang off their plate in
    /// red, the chosen group's outline, and a group being dragged.
    pub fn draw(&mut self, ui: &egui::Ui, rect: egui::Rect, model: &OpenModel, to_screen: Mat4) {
        let now = Arc::clone(model.model());
        let Some(plates) = &now.plates else {
            return;
        };
        let middle = DVec3::from(model.bounds.center().map(f64::from));
        let painter = ui.painter_at(rect);
        let outline = |points: &[[f64; 2]], shift: [f64; 2], color: egui::Color32, width: f32| {
            let corners: Vec<_> = points
                .iter()
                .filter_map(|&[x, y]| {
                    let spot = DVec3::new(x + shift[0], y + shift[1], 0.0) - middle;
                    on_screen(to_screen, rect, spot.as_vec3())
                })
                .collect();
            if corners.len() == points.len() && corners.len() >= 3 {
                painter.add(egui::Shape::closed_line(corners, Stroke::new(width, color)));
            }
        };
        let bad = ui.visuals().error_fg_color;
        let accent = look::accent(ui);
        if self.drag.is_none()
            && let Some(points) = self.chosen_outline(&now)
        {
            let points = points.to_vec();
            outline(&points, [0.0, 0.0], accent, 1.5);
        }
        for (_, points) in self.misplaced(&now) {
            outline(points, [0.0, 0.0], bad, 2.0);
        }
        if let Some(drag) = &self.drag {
            let shift = [drag.to[0] - drag.from[0], drag.to[1] - drag.from[1]];
            let fits = fits_a_plate(plates, &drag.outline, shift);
            outline(&drag.outline, shift, if fits { accent } else { bad }, 2.0);
            // Dropped past the last plate, it starts a new one.
            let [x, y] = middle_of(&drag.outline);
            let over = plates.plate_or_next_at(x + shift[0], y + shift[1]);
            if over == Some(plates.count) {
                let start = plates.count as f64 * plates.stride;
                let [width, depth] = plates.size;
                let new_plate = [
                    [start, 0.0],
                    [start + width, 0.0],
                    [start + width, depth],
                    [start, depth],
                ];
                outline(&new_plate, [0.0, 0.0], accent.gamma_multiply(0.4), 1.5);
            }
        }
    }
}

/// The group under a spot on the screen, with the height of the spot that
/// the mouse is on.
fn grabbed(seen: &Seen, model: &OpenModel, spot: egui::Pos2) -> Option<(usize, f64)> {
    let (start, direction) = seen.line_through(spot);
    let now = model.model();
    let target = now.first_hit(start.into(), direction.into(), &model.visible)?;
    Some((now.parts[target.part].group, hit_height(now, target)))
}

/// How high the spot that a line hit is.
fn hit_height(model: &Model, target: Target) -> f64 {
    let part = &model.parts[target.part];
    let points = part.mesh.points();
    let corners = part.mesh.triangles()[target.triangle]
        .map(|corner| part.placement.apply(points[corner as usize])[2]);
    let [first, second] = target.along;
    f64::from(corners[0] + (corners[1] - corners[0]) * first + (corners[2] - corners[0]) * second)
}

/// Where the line through a spot on the screen meets the level at `height`.
fn on_level(seen: &Seen, spot: egui::Pos2, height: f64) -> Option<[f64; 2]> {
    let (start, direction) = seen.line_through(spot);
    if direction.z.abs() < 1e-9 {
        return None;
    }
    let along = (height - start.z) / direction.z;
    (along > 0.0).then(|| {
        let at = start + direction * along;
        [at.x, at.y]
    })
}

fn middle_of(points: &[[f64; 2]]) -> [f64; 2] {
    let (low, high) = points
        .iter()
        .fold(([f64::MAX; 2], [f64::MIN; 2]), |(low, high), &[x, y]| {
            (
                [low[0].min(x), low[1].min(y)],
                [high[0].max(x), high[1].max(y)],
            )
        });
    [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0]
}

/// True if an outline, moved, is wholly on the plate under its middle.
fn fits_a_plate(plates: &Plates, points: &[[f64; 2]], shift: [f64; 2]) -> bool {
    let [x, y] = middle_of(points);
    let Some(plate) = plates.plate_or_next_at(x + shift[0], y + shift[1]) else {
        return false;
    };
    let left = plate as f64 * plates.stride;
    points.iter().all(|&[x, y]| {
        let (x, y) = (x + shift[0], y + shift[1]);
        x >= left && x <= left + plates.size[0] && y >= 0.0 && y <= plates.size[1]
    })
}

/// Draws the outline of each plate, with its number, under the parts.
pub fn draw_plates(ui: &egui::Ui, rect: egui::Rect, model: &OpenModel, to_screen: Mat4) {
    let Some(plates) = &model.model().plates else {
        return;
    };
    let bounds = model.bounds;
    let low = DVec3::from(bounds.min.map(f64::from));
    let high = DVec3::from(bounds.max.map(f64::from));
    let middle = (low + high) / 2.0;
    let painter = ui.painter_at(rect);
    let color = look::accent(ui).gamma_multiply(0.8);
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
            painter.add(egui::Shape::closed_line(corners, Stroke::new(1.5, color)));
        }
        if let Some(spot) = place(start, -0.04 * depth) {
            painter.text(
                spot,
                egui::Align2::LEFT_TOP,
                text::arrange_plate(plate + 1),
                egui::FontId::proportional(13.0),
                color,
            );
        }
    }
}
