//! The mesh check: its list of problems, and the mark on the one that is
//! chosen.

use std::sync::Arc;

use eframe::egui::{self, Color32, Pos2, RichText, Stroke};
use glam::{Mat4, Vec3};
use stowbench_engine::ProblemKind;

use crate::app::progress_bar;
use crate::brush::on_screen;
use crate::camera::Camera;
use crate::look;
use crate::session::{CheckState, Finding, OpenModel};
use crate::text;
use crate::viewport::Mark;

/// Not a color that many filaments have.
const MARK_COLOR: Color32 = Color32::from_rgb(255, 0, 200);
/// More lines than this would only be a blur, and slow to draw.
const MOST_LINES: usize = 4000;
/// A mark smaller than this on the screen gets a ring around it.
const SMALL: f32 = 24.0;

#[derive(Default)]
pub struct CheckPanel {
    chosen: Option<Chosen>,
}

struct Chosen {
    /// The list that this was chosen from.
    findings: Arc<Vec<Finding>>,
    kind: ProblemKind,
    /// Which of its places, counted from zero.
    at: usize,
    mark: Arc<Mark>,
}

impl CheckPanel {
    /// Shows the panel. Moves the camera if the person chose a problem. Returns
    /// true if the person asked for a new check.
    pub fn show(&mut self, ui: &mut egui::Ui, model: &mut OpenModel, camera: &mut Camera) -> bool {
        let findings = match model.check_state() {
            CheckState::Running(progress) => {
                self.chosen = None;
                ui.label(RichText::new(text::CHECK).strong());
                ui.label(text::CHECK_RUNNING);
                if progress_bar(ui, progress, text::CHECK_SKIP) {
                    progress.cancel();
                }
                return false;
            }
            CheckState::Stopped(reason) => {
                self.chosen = None;
                ui.label(RichText::new(text::CHECK).strong());
                ui.label(*reason);
                return ui.button(text::CHECK_AGAIN).clicked();
            }
            CheckState::Done(findings) => Arc::clone(findings),
        };
        // An edit can change what there is to find.
        self.chosen
            .take_if(|chosen| !Arc::ptr_eq(&chosen.findings, &findings));

        // The title says how it went, so a model without problems takes one
        // line.
        if findings.iter().any(|found| found.kind.is_serious()) {
            let color = ui.visuals().warn_fg_color;
            status_line(ui, text::CHECK_SERIOUS, color);
        } else {
            let color = look::good(ui);
            status_line(ui, text::CHECK_READY, color).on_hover_text(if findings.is_empty() {
                text::CHECK_CLEAN
            } else {
                text::CHECK_MINOR
            });
            if !findings.is_empty() {
                ui.label(RichText::new(text::CHECK_MINOR).weak());
            }
        }
        for found in findings.iter() {
            let chosen = self.chosen.as_ref();
            let at = chosen.and_then(|chosen| (chosen.kind == found.kind).then_some(chosen.at));
            let name = text::problem(found.kind, found.count);
            let row = ui
                .selectable_label(at.is_some(), name)
                .on_hover_text(text::problem_meaning(found.kind));
            if row.clicked() {
                if at.is_some() {
                    self.chosen = None;
                } else {
                    self.choose(&findings, found, 0, model, camera);
                }
            }
            let Some(at) = at else {
                continue;
            };
            ui.label(text::problem_meaning(found.kind));
            let places = found.places.len();
            if places > 1 {
                ui.horizontal(|ui| {
                    // Going past the last one starts again.
                    let back = ui.button(text::PREVIOUS).clicked();
                    ui.label(text::place(at + 1, places));
                    let on = ui.button(text::NEXT).clicked();
                    if back {
                        self.choose(&findings, found, (at + places - 1) % places, model, camera);
                    } else if on {
                        self.choose(&findings, found, (at + 1) % places, model, camera);
                    }
                });
            }
            let parts = &model.model().parts;
            if parts.len() > 1 {
                let name = &parts[found.places[at.min(places - 1)].part].name;
                ui.add(egui::Label::new(text::in_part(name)).truncate())
                    .on_hover_text(name);
            }
        }
        false
    }

    /// Marks one place and moves the camera there.
    pub fn choose(
        &mut self,
        findings: &Arc<Vec<Finding>>,
        found: &Finding,
        at: usize,
        model: &mut OpenModel,
        camera: &mut Camera,
    ) {
        let spot = &found.places[at];
        // A mark on a hidden part would float in the air.
        model.visible[spot.part] = true;
        let part = &model.model().parts[spot.part];
        let place = spot.place(found.kind);
        let Some(bounds) = place.bounds(&part.mesh) else {
            return;
        };
        let to_view = to_view(model, spot.part);
        let size = to_view.transform_vector3(Vec3::from(bounds.size()));
        camera.focus(
            to_view.transform_point3(Vec3::from(bounds.center())),
            size.length() / 2.0,
            to_view.transform_vector3(Vec3::from(place.facing)),
        );

        let corners = part.mesh.triangles();
        let triangles: Vec<[u32; 3]> = place
            .triangles
            .iter()
            .map(|&triangle| corners[triangle as usize])
            .collect();
        let mut lines = place.edges.clone();
        if triangles.len() * 3 <= MOST_LINES {
            lines.extend(
                triangles
                    .iter()
                    .flat_map(|&[a, b, c]| [[a, b], [b, c], [c, a]]),
            );
        }
        lines.truncate(MOST_LINES);
        let position = |point: u32| part.mesh.points()[point as usize];
        self.chosen = Some(Chosen {
            findings: Arc::clone(findings),
            kind: found.kind,
            at,
            mark: Arc::new(Mark {
                part: spot.part,
                triangles,
                lines: lines.iter().map(|line| line.map(position)).collect(),
                middle: bounds.center(),
            }),
        });
    }

    pub fn mark(&self) -> Option<&Arc<Mark>> {
        self.chosen.as_ref().map(|chosen| &chosen.mark)
    }

    /// The place of this kind that is marked.
    pub fn chosen(&self, kind: ProblemKind) -> Option<usize> {
        let chosen = self.chosen.as_ref()?;
        (chosen.kind == kind).then_some(chosen.at)
    }

    /// Draws the lines of the mark over the picture of the model.
    pub fn draw(&self, ui: &egui::Ui, rect: egui::Rect, model: &OpenModel, to_screen: Mat4) {
        let Some(mark) = self.mark() else {
            return;
        };
        if !model.visible[mark.part] {
            return;
        }
        let to_screen = to_screen * to_view(model, mark.part);
        let place = |point: [f32; 3]| on_screen(to_screen, rect, point.into());
        let lines: Vec<[Pos2; 2]> = mark
            .lines
            .iter()
            .filter_map(|&[a, b]| Some([place(a)?, place(b)?]))
            .collect();
        let painter = ui.painter_at(rect);
        // A dark edge keeps the mark visible on any color.
        for stroke in [
            Stroke::new(5.0, Color32::from_black_alpha(160)),
            Stroke::new(2.5, MARK_COLOR),
        ] {
            for &line in &lines {
                painter.line_segment(line, stroke);
            }
            if let Some(middle) = place(mark.middle) {
                let reach = lines
                    .as_flattened()
                    .iter()
                    .map(|end| end.distance(middle))
                    .fold(0.0, f32::max);
                // A large piece has no lines, and doesn't need a ring.
                if reach < SMALL && !lines.is_empty() {
                    painter.circle_stroke(middle, SMALL + 4.0, stroke);
                }
            }
        }
    }
}

/// "Mesh check", then a colored dot and how it went, on one line.
fn status_line(ui: &mut egui::Ui, status: &str, color: Color32) -> egui::Response {
    ui.horizontal(|ui| {
        ui.label(RichText::new(text::CHECK).strong());
        ui.add_space(4.0);
        let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.0, color);
        ui.label(RichText::new(status).color(color))
    })
    .inner
}

/// Turns positions in the mesh of a part into positions in the 3D view, which
/// has the middle of the model at zero.
fn to_view(model: &OpenModel, part: usize) -> Mat4 {
    let rows = model.model().parts[part].placement.0;
    let middle = model.bounds.center();
    let row = |at: usize| {
        let [x, y, z, distance] = rows[at];
        let distance = distance - f64::from(middle[at]);
        glam::Vec4::new(x as f32, y as f32, z as f32, distance as f32)
    };
    Mat4::from_cols(row(0), row(1), row(2), glam::Vec4::W).transpose()
}
