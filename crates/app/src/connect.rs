//! The connectors tool: matching holes in the two faces of a cut, and pegs
//! that join them.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText, Stroke};
use glam::{DVec3, Mat4};
use stowbench_engine::{CLEARANCE, Command, Joint, Model, Peg, PegShape, Target, best_spots};

use crate::app::progress_bar;
use crate::brush::on_screen;
use crate::look;
use crate::session::OpenModel;
use crate::settings::Unit;
use crate::text;

pub struct ConnectTool {
    peg: Peg,
    /// How many pegs to place when StowBench chooses.
    count: usize,
    /// The joint chosen, by its position in the list found.
    chosen: usize,
    /// Where the holes go, in the model's millimetres.
    spots: Vec<[f64; 3]>,
    /// The joints of the model, found in the background.
    found: Option<Found>,
    /// True if StowBench found no room for a peg when asked to choose.
    no_room: bool,
    /// What saving the clearance test gave.
    pub test_saved: Option<Result<String, String>>,
}

struct Found {
    model: Arc<Model>,
    joints: Arc<Mutex<Option<Vec<Joint>>>>,
}

/// What the person asked for in the panel.
pub enum ConnectAsk {
    Connect(Command),
    SaveTest(Peg),
}

/// Clearances on the test piece, tightest first.
pub const TEST_CLEARANCES: [f64; 5] = [0.1, 0.15, 0.2, 0.25, 0.3];

const SPOT_COLOR: Color32 = Color32::from_rgb(255, 170, 40);

impl Default for ConnectTool {
    fn default() -> Self {
        Self {
            peg: Peg::default(),
            count: 2,
            chosen: 0,
            spots: Vec::new(),
            found: None,
            no_room: false,
            test_saved: None,
        }
    }
}

impl ConnectTool {
    /// The peg set in the panel.
    pub fn peg(&self) -> &Peg {
        &self.peg
    }

    /// The joint chosen, once the joints are found.
    fn joint(&self) -> Option<Joint> {
        let found = self.found.as_ref()?;
        let joints = found.joints.lock().unwrap_or_else(|p| p.into_inner());
        joints.as_ref()?.get(self.chosen).cloned()
    }

    /// Starts finding the joints again if the model changed. Hidden parts
    /// count too, because a face can only be clicked with the part on it
    /// hidden.
    fn look(&mut self, ui: &egui::Ui, model: &OpenModel) {
        let now = model.model();
        let is_current = self
            .found
            .as_ref()
            .is_some_and(|found| Arc::ptr_eq(&found.model, now));
        if is_current {
            return;
        }
        let joints = Arc::new(Mutex::new(None));
        let (into, model_now) = (Arc::clone(&joints), Arc::clone(now));
        let context = ui.ctx().clone();
        std::thread::spawn(move || {
            let found = stowbench_engine::joints(&model_now, &[]);
            *into.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
            context.request_repaint();
        });
        // Spots on a face that has changed would be in the wrong place.
        self.spots.clear();
        self.chosen = 0;
        self.found = Some(Found {
            model: Arc::clone(now),
            joints,
        });
    }

    /// Shows the panel. Returns what the person asked for.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut OpenModel,
        unit: Unit,
    ) -> Option<ConnectAsk> {
        look::heading(ui, text::TOOL_CONNECT);
        ui.label(text::CONNECT_ABOUT);
        ui.add_space(4.0);
        if let Some((command, progress)) = model.changing() {
            ui.label(text::running(command));
            if progress_bar(ui, progress, text::CANCEL) {
                model.cancel_change();
            }
            return None;
        }
        let mut ask = None;
        self.look(ui, model);
        let all: Option<Vec<Joint>> = self.found.as_ref().and_then(|found| {
            found
                .joints
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
        });
        match &all {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(text::CONNECT_LOOKING);
                });
            }
            Some(all) if all.is_empty() => {
                ui.label(text::CONNECT_NO_FACES);
            }
            Some(all) => {
                self.chosen = self.chosen.min(all.len() - 1);
                let name = |joint: &Joint| {
                    let parts = &model.model().parts;
                    let [a, b] = joint.parts.map(|index| parts[index].name.as_str());
                    text::joint(a, b, &unit.area(joint.area))
                };
                ui.label(RichText::new(text::CONNECT_FACES).strong());
                let before = self.chosen;
                egui::ComboBox::from_id_salt("joint")
                    .width(ui.available_width())
                    .selected_text(name(&all[self.chosen]))
                    .show_ui(ui, |ui| {
                        for (index, joint) in all.iter().enumerate() {
                            ui.selectable_value(&mut self.chosen, index, name(joint));
                        }
                    });
                if self.chosen != before {
                    self.spots.clear();
                }
            }
        }
        ui.add_space(8.0);
        self.peg_settings(ui, unit);
        ui.add_space(8.0);
        let joint = self.joint();
        ui.label(RichText::new(text::CONNECT_PLACES).strong());
        ui.label(RichText::new(text::CONNECT_CLICK).small());
        ui.horizontal(|ui| {
            let label = ui.label(text::CONNECT_COUNT);
            ui.add(egui::DragValue::new(&mut self.count).range(1..=8))
                .labelled_by(label.id);
            let can_choose = joint.is_some();
            if ui
                .add_enabled(can_choose, egui::Button::new(text::CONNECT_CHOOSE))
                .clicked()
                && let Some(joint) = &joint
            {
                self.spots = best_spots(model.model(), joint, &self.peg, self.count);
                self.no_room = self.spots.is_empty();
            }
        });
        if self.no_room && self.spots.is_empty() {
            ui.label(RichText::new(text::CONNECT_NO_ROOM).color(ui.visuals().warn_fg_color));
        }
        if joint.is_some() {
            ui.label(text::places(self.spots.len()));
            if !self.spots.is_empty() && ui.button(text::CONNECT_CLEAR).clicked() {
                self.spots.clear();
            }
        }
        ui.add_space(4.0);
        let can_add = joint.is_some() && !self.spots.is_empty();
        if ui
            .add_enabled(can_add, look::main_button(ui, text::CONNECT_ADD))
            .clicked()
            && let Some(joint) = joint
        {
            ask = Some(ConnectAsk::Connect(Command::Connect {
                parts: joint.parts,
                plane: joint.plane,
                spots: std::mem::take(&mut self.spots),
                peg: self.peg,
            }));
        }
        ui.add_space(12.0);
        ui.label(RichText::new(text::CONNECT_TEST).strong());
        ui.label(RichText::new(text::connect_test_about(&TEST_CLEARANCES)).small());
        if ui.button(text::CONNECT_SAVE_TEST).clicked() {
            ask = Some(ConnectAsk::SaveTest(self.peg));
        }
        match &self.test_saved {
            Some(Ok(file)) => {
                ui.label(text::saved(file));
            }
            Some(Err(problem)) => {
                ui.label(RichText::new(problem).color(ui.visuals().warn_fg_color));
            }
            None => {}
        }
        ask
    }

    fn peg_settings(&mut self, ui: &mut egui::Ui, unit: Unit) {
        ui.label(RichText::new(text::CONNECT_PEG).strong());
        ui.horizontal(|ui| {
            for (shape, name) in [
                (PegShape::Round, text::PEG_ROUND),
                (PegShape::Triangle, text::PEG_TRIANGLE),
                (PegShape::Rectangle, text::PEG_RECTANGLE),
            ] {
                ui.selectable_value(&mut self.peg.shape, shape, name);
            }
        });
        let per_unit = unit.in_millimetres();
        let digits = if unit == Unit::Inches { 3 } else { 1 };
        let length = |ui: &mut egui::Ui, name: &str, value: &mut f64, range: (f64, f64)| {
            let label = ui.label(name);
            let mut shown = *value / per_unit;
            let slider = egui::Slider::new(&mut shown, range.0 / per_unit..=range.1 / per_unit)
                .max_decimals(digits)
                .suffix(format!(" {}", unit.symbol()));
            if ui.add(slider).labelled_by(label.id).changed() {
                *value = shown * per_unit;
            }
            ui.end_row();
        };
        egui::Grid::new("peg").num_columns(2).show(ui, |ui| {
            length(ui, text::PEG_WIDTH, &mut self.peg.width, (2.0, 20.0));
            if self.peg.shape == PegShape::Rectangle {
                length(ui, text::PEG_LENGTH, &mut self.peg.length, (2.0, 40.0));
            }
            length(ui, text::PEG_DEPTH, &mut self.peg.depth, (2.0, 30.0));
        });
        egui::Grid::new("clearance").num_columns(2).show(ui, |ui| {
            let label = ui.label(text::PEG_CLEARANCE);
            let mut shown = self.peg.clearance / per_unit;
            let slider = egui::Slider::new(&mut shown, 0.0..=0.6 / per_unit)
                .max_decimals(if unit == Unit::Inches { 4 } else { 2 })
                .step_by(0.05 / per_unit)
                .suffix(format!(" {}", unit.symbol()));
            if ui
                .add(slider)
                .labelled_by(label.id)
                .on_hover_text(text::PEG_CLEARANCE_HINT)
                .changed()
            {
                self.peg.clearance = shown * per_unit;
            }
            ui.end_row();
        });
        if (self.peg.clearance - CLEARANCE).abs() > 1e-9
            && ui.small_button(text::PEG_CLEARANCE_RESET).clicked()
        {
            self.peg.clearance = CLEARANCE;
        }
    }

    /// Adds a spot where the face of the chosen joint was clicked, or takes
    /// away the spot that was clicked.
    pub fn click(&mut self, model: &Model, target: Target) {
        let Some(joint) = self.joint() else {
            return;
        };
        if !joint.parts.contains(&target.part) {
            return;
        }
        let part = &model.parts[target.part];
        let corners = part.mesh.triangles()[target.triangle].map(|corner| {
            DVec3::from(
                part.placement
                    .apply(part.mesh.points()[corner as usize])
                    .map(f64::from),
            )
        });
        let [u, v] = target.along.map(f64::from);
        let hit = corners[0] + (corners[1] - corners[0]) * u + (corners[2] - corners[0]) * v;
        let (point, normal) = (
            DVec3::from(joint.plane.point),
            DVec3::from(joint.plane.normal),
        );
        let off = (hit - point).dot(normal);
        // Only a click on the face itself.
        if off.abs() > 0.05 {
            return;
        }
        let spot = hit - normal * off;
        let near = self.peg.width.max(self.peg.length * 0.5);
        if let Some(at) = self
            .spots
            .iter()
            .position(|other| DVec3::from(*other).distance(spot) < near)
        {
            self.spots.remove(at);
        } else {
            self.spots.push(spot.into());
        }
    }

    /// True if a click on the model places a spot.
    pub fn takes_clicks(&self) -> bool {
        self.joint().is_some()
    }

    /// Draws the spots over the model: the outline of each hole.
    pub fn draw(&self, ui: &egui::Ui, rect: egui::Rect, model: &OpenModel, to_screen: Mat4) {
        let Some(joint) = self.joint() else {
            return;
        };
        let middle = DVec3::from(model.bounds.center().map(f64::from));
        let normal = DVec3::from(joint.plane.normal);
        let helper = if normal.x.abs() < 0.9 {
            DVec3::X
        } else {
            DVec3::Y
        };
        let u = helper.cross(normal).normalize();
        let v = normal.cross(u);
        let painter = ui.painter_at(rect);
        let outline = self.peg.outline(self.peg.clearance);
        for spot in &self.spots {
            let spot = DVec3::from(*spot);
            let mut ring: Vec<egui::Pos2> = outline
                .iter()
                .filter_map(|&[x, y]| {
                    let at = spot + u * x + v * y;
                    on_screen(to_screen, rect, (at - middle).as_vec3())
                })
                .collect();
            if let Some(&first) = ring.first() {
                ring.push(first);
            }
            painter.add(egui::Shape::line(ring, Stroke::new(2.0, SPOT_COLOR)));
            if let Some(center) = on_screen(to_screen, rect, (spot - middle).as_vec3()) {
                painter.circle_filled(center, 3.0, SPOT_COLOR);
            }
        }
    }
}
