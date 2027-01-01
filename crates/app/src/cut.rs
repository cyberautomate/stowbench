//! The cut tool: a flat plane that the person places, and its panel.

use eframe::egui::{self, Color32, Pos2, RichText, Stroke};
use glam::{DVec3, Mat4};
use stowbench_engine::{Command, Model, Plane, ProblemKind};

use crate::app::progress_bar;
use crate::brush::on_screen;
use crate::look;
use crate::session::{CheckState, OpenModel};
use crate::settings::Unit;
use crate::text;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    X,
    Y,
    Z,
}

pub struct CutTool {
    /// The main direction that the plane faces before it is tilted.
    axis: Axis,
    /// How far the plane is tilted around the two other axes, in degrees.
    tilt: [f64; 2],
    /// How far the plane is from the middle of the model, along the way it
    /// faces, in millimetres.
    position: f64,
}

/// What the person asked for in the panel.
pub enum CutAsk {
    Cut(Command),
    Repair,
}

impl Default for CutTool {
    fn default() -> Self {
        Self {
            axis: Axis::Z,
            tilt: [0.0; 2],
            position: 0.0,
        }
    }
}

/// The color of the plane, which lets the model show through.
const PLANE_COLOR: Color32 = Color32::from_rgba_unmultiplied_const(70, 150, 240, 50);
const EDGE_COLOR: Color32 = Color32::from_rgb(90, 170, 255);

impl CutTool {
    /// The direction that the plane faces.
    fn normal(&self) -> DVec3 {
        let [first, second] = self.tilt.map(f64::to_radians);
        // Tilting turns the main direction towards the other two axes.
        let (main, one, other) = match self.axis {
            Axis::X => (DVec3::X, DVec3::Y, DVec3::Z),
            Axis::Y => (DVec3::Y, DVec3::Z, DVec3::X),
            Axis::Z => (DVec3::Z, DVec3::X, DVec3::Y),
        };
        (main + one * first.tan() + other * second.tan()).normalize()
    }

    /// The middle of the model, and how far it reaches along the plane's
    /// direction to each side.
    fn reach(model: &OpenModel, normal: DVec3) -> (DVec3, f64) {
        let bounds = model.bounds;
        let middle = DVec3::from(bounds.center().map(f64::from));
        let half = DVec3::from(bounds.size().map(f64::from)) / 2.0;
        (middle, half.dot(normal.abs()))
    }

    /// The plane in the model.
    fn plane(&self, model: &OpenModel) -> Plane {
        let normal = self.normal();
        let (middle, _) = Self::reach(model, normal);
        Plane {
            point: (middle + normal * self.position).into(),
            normal: normal.into(),
        }
    }

    /// Shows the panel. Returns what the person asked for.
    pub fn show(&mut self, ui: &mut egui::Ui, model: &mut OpenModel, unit: Unit) -> Option<CutAsk> {
        look::heading(ui, text::TOOL_CUT);
        ui.label(text::CUT_ABOUT);
        ui.add_space(4.0);
        if let Some((command, progress)) = model.changing() {
            ui.label(text::running(command));
            if progress_bar(ui, progress, text::CANCEL) {
                model.cancel_change();
            }
            return None;
        }
        // A part must be closed to be cut.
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
                    .then_some(CutAsk::Repair);
            }
        }

        ui.label(RichText::new(text::CUT_DIRECTION).strong());
        ui.horizontal(|ui| {
            for (axis, name, hint) in [
                (Axis::X, "X", text::CUT_X_HINT),
                (Axis::Y, "Y", text::CUT_Y_HINT),
                (Axis::Z, "Z", text::CUT_Z_HINT),
            ] {
                let button = ui.selectable_label(self.axis == axis && self.tilt == [0.0; 2], name);
                if button.on_hover_text(hint).clicked() {
                    self.axis = axis;
                    self.tilt = [0.0; 2];
                    self.position = 0.0;
                }
            }
        });
        ui.add_space(4.0);
        egui::Grid::new("cut").num_columns(2).show(ui, |ui| {
            for (index, name) in [text::CUT_TILT_ONE, text::CUT_TILT_OTHER]
                .into_iter()
                .enumerate()
            {
                let label = ui.label(name);
                let slider = egui::Slider::new(&mut self.tilt[index], -80.0..=80.0)
                    .suffix("°")
                    .max_decimals(1);
                ui.add(slider).labelled_by(label.id);
                ui.end_row();
            }
            let (_, reach) = Self::reach(model, self.normal());
            let per_unit = unit.in_millimetres();
            let label = ui.label(text::CUT_POSITION);
            let mut shown = self.position / per_unit;
            let slider = egui::Slider::new(&mut shown, -reach / per_unit..=reach / per_unit)
                .clamping(egui::SliderClamping::Never)
                .max_decimals(if unit == Unit::Inches { 3 } else { 2 })
                .suffix(format!(" {}", unit.symbol()));
            if ui
                .add(slider)
                .labelled_by(label.id)
                .on_hover_text(text::CUT_POSITION_HINT)
                .changed()
            {
                self.position = shown * per_unit;
            }
            ui.end_row();
        });
        let parts: Vec<usize> = (0..model.model().parts.len())
            .filter(|&index| model.visible[index])
            .collect();
        if model.visible.contains(&false) {
            ui.label(RichText::new(text::CUT_HIDDEN).small());
        }
        let plane = self.plane(model);
        let goes_through = parts
            .iter()
            .any(|&index| crosses(model.model(), index, &plane));
        if !goes_through {
            ui.label(text::CUT_MISSES);
        }
        ui.add_space(4.0);
        let button = ui.add_enabled(goes_through, look::main_button(ui, text::CUT_BUTTON));
        button
            .clicked()
            .then_some(CutAsk::Cut(Command::Cut { plane, parts }))
    }

    /// Draws the plane over the model, so the model shows through it.
    pub fn draw(&self, ui: &egui::Ui, rect: egui::Rect, model: &OpenModel, to_screen: Mat4) {
        let plane = self.plane(model);
        let (normal, point) = (DVec3::from(plane.normal), DVec3::from(plane.point));
        let middle = DVec3::from(model.bounds.center().map(f64::from));
        let size = DVec3::from(model.bounds.size().map(f64::from)).length() * 0.45;
        let helper = if normal.x.abs() < 0.9 {
            DVec3::X
        } else {
            DVec3::Y
        };
        let one = normal.cross(helper).normalize() * size;
        let other = normal.cross(one).normalize() * size;
        let corners: Vec<Pos2> = [one + other, one - other, -one - other, -one + other]
            .into_iter()
            .filter_map(|corner| on_screen(to_screen, rect, (point + corner - middle).as_vec3()))
            .collect();
        if corners.len() < 4 {
            return;
        }
        let painter = ui.painter_at(rect);
        painter.add(egui::Shape::convex_polygon(
            corners.clone(),
            PLANE_COLOR,
            Stroke::new(1.5, EDGE_COLOR),
        ));
        // An arrow from the middle shows which part comes first.
        let arrow = [point, point + normal * size * 0.3]
            .map(|end| on_screen(to_screen, rect, (end - middle).as_vec3()));
        if let [Some(from), Some(to)] = arrow {
            painter.arrow(from, to - from, Stroke::new(2.0, EDGE_COLOR));
        }
    }
}

/// True if a plane goes through the box around a placed part.
fn crosses(model: &Model, part: usize, plane: &Plane) -> bool {
    let part = &model.parts[part];
    let Some(bounds) = part.mesh.bounds() else {
        return false;
    };
    let normal = DVec3::from(plane.normal);
    let point = DVec3::from(plane.point);
    let mut sides = [false; 2];
    for bits in 0..8 {
        let corner = std::array::from_fn(|axis| {
            if (bits >> axis) & 1 == 1 {
                bounds.max[axis]
            } else {
                bounds.min[axis]
            }
        });
        let placed = DVec3::from(part.placement.apply(corner).map(f64::from));
        let height = (placed - point).dot(normal);
        sides[usize::from(height > 0.0)] |= height.abs() > 1e-9;
    }
    sides == [true, true]
}
