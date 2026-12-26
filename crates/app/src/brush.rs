//! The brush of the paint tool: how it follows the mouse, and its size.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use eframe::egui::{self, Color32, Pos2, Stroke as Line};
use glam::{DVec3, Mat4, Vec2, Vec3};
use stowbench_engine::{Dab, FilamentNumber, Hit, Model, Progress, Surfaces};

use crate::app::progress_bar;
use crate::camera::Camera;
use crate::session::{OnDrop, OpenModel};
use crate::settings::Unit;
use crate::text;

/// The smallest and largest size, in millimetres.
const SIZES: [f64; 2] = [0.2, 100.0];

pub struct BrushTool {
    /// How wide the brush is, in millimetres.
    size: f64,
    surfaces: Option<Arc<Surfaces>>,
    preparing: Option<Preparing>,
    /// The model that could not be prepared.
    failed: Option<Arc<Model>>,
    stroke: Option<Stroke>,
}

/// Getting ready to paint on a model, in the background. It stops when this is
/// dropped.
struct Preparing {
    model: Arc<Model>,
    progress: Progress,
    result: Receiver<Option<Surfaces>>,
}

impl Drop for Preparing {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

/// What the person is painting while the mouse button is down.
struct Stroke {
    step: u64,
    filament: FilamentNumber,
    /// Where the mouse was.
    at: Pos2,
    last: Option<Hit>,
    dabs: Vec<Dab>,
}

impl Default for BrushTool {
    fn default() -> Self {
        Self {
            size: 3.0,
            surfaces: None,
            preparing: None,
            failed: None,
            stroke: None,
        }
    }
}

/// Where the model is seen from, and where on the screen.
pub struct Seen<'a> {
    pub camera: &'a Camera,
    pub rect: egui::Rect,
    /// The middle of the model, which is at zero for the camera.
    pub middle: DVec3,
}

impl Seen<'_> {
    fn aspect(&self) -> f32 {
        self.rect.width() / self.rect.height()
    }

    /// The line from the eye through a spot on the screen.
    pub fn line_through(&self, spot: Pos2) -> (DVec3, DVec3) {
        let spot = (spot - self.rect.center()) / self.rect.size() * 2.0;
        let spot = Vec2::new(spot.x, -spot.y);
        let (start, direction) = self.camera.line_through(spot, self.aspect());
        (start.as_dvec3() + self.middle, direction.as_dvec3())
    }

    /// How many millimetres of the model are behind one dot on the screen.
    fn dot(&self, point: DVec3) -> f64 {
        let to = |x: f32| self.line_through(self.rect.center() + egui::vec2(x, 0.0));
        let ((start, one), (_, other)) = (to(0.0), to(1.0));
        let far = (point - start).dot(one);
        (one - other).length() * far
    }
}

impl BrushTool {
    /// Forgets the model that was open before.
    pub fn forget_model(&mut self) {
        *self = Self {
            size: self.size,
            ..Self::default()
        };
    }

    /// Shows the size.
    pub fn show(&mut self, ui: &mut egui::Ui, unit: Unit) {
        let mut size = self.size / unit.in_millimetres();
        ui.horizontal(|ui| {
            let label = ui.label(text::BRUSH_SIZE);
            let [least, most] = SIZES.map(|size| size / unit.in_millimetres());
            let slider = egui::Slider::new(&mut size, least..=most)
                .logarithmic(true)
                .max_decimals(if unit == Unit::Inches { 3 } else { 1 })
                .suffix(format!(" {}", unit.symbol()));
            if ui.add(slider).labelled_by(label.id).changed() {
                self.size = size * unit.in_millimetres();
            }
        });
        ui.label(egui::RichText::new(text::BRUSH_HINT).small());
    }

    /// Shows how far the preparations are, or that they failed.
    pub fn show_preparing(&mut self, ui: &mut egui::Ui) {
        if let Some(preparing) = &self.preparing {
            ui.label(text::BRUSH_PREPARING);
            if progress_bar(ui, &preparing.progress, text::CANCEL) {
                self.failed = Some(Arc::clone(&preparing.model));
                self.preparing = None;
            }
        } else if self.failed.is_some() {
            ui.label(text::BRUSH_FAILED);
            if ui.button(text::BRUSH_AGAIN).clicked() {
                self.failed = None;
            }
        }
    }

    /// Makes the brush larger or smaller. One unit is about a tenth of a turn
    /// of the mouse wheel.
    pub fn resize(&mut self, scroll: f32) {
        let factor = f64::from(scroll * 0.004).exp();
        self.size = (self.size * factor).clamp(SIZES[0], SIZES[1]);
    }

    /// What it takes to paint on a model quickly. There is none until it is
    /// ready.
    pub fn surfaces(
        &mut self,
        context: &egui::Context,
        model: &Arc<Model>,
    ) -> Option<Arc<Surfaces>> {
        self.prepare(context, model)
            .then(|| self.surfaces.clone())?
    }

    /// Gets ready to paint on a model. Returns true if that is done.
    fn prepare(&mut self, context: &egui::Context, model: &Arc<Model>) -> bool {
        if let Some(preparing) = &self.preparing {
            match preparing.result.try_recv() {
                Ok(Some(surfaces)) => {
                    self.surfaces = Some(Arc::new(surfaces));
                    self.preparing = None;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.failed = Some(Arc::clone(&preparing.model));
                    self.preparing = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let is_ready = |surfaces: &Arc<Surfaces>| surfaces.is_for(model);
        if self.surfaces.as_ref().is_some_and(is_ready) {
            self.failed = None;
            return true;
        }
        let has_failed = |failed: &Arc<Model>| has_same_meshes(failed, model);
        if self.failed.as_ref().is_some_and(has_failed) {
            return false;
        }
        self.failed = None;
        let is_same = |preparing: &Preparing| has_same_meshes(&preparing.model, model);
        if self.preparing.as_ref().is_some_and(is_same) {
            return false;
        }
        // The old ones take memory, and are of no use now.
        self.surfaces = None;
        let progress = Progress::default();
        let (sender, result) = channel();
        self.preparing = Some(Preparing {
            model: Arc::clone(model),
            progress: progress.clone(),
            result,
        });
        let (model, context) = (Arc::clone(model), context.clone());
        thread::spawn(move || {
            let _done = OnDrop::new(move || context.request_repaint());
            let sender = sender;
            // The receiver is gone if this is no longer wanted.
            let _ = sender.send(Surfaces::new(&model, &progress));
        });
        false
    }

    /// Paints where the mouse goes. Returns true if the mouse is painting, so
    /// that it doesn't turn the model as well.
    ///
    /// `step` is a number that no other change has used.
    pub fn update(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        seen: &Seen<'_>,
        model: &mut OpenModel,
        filament: FilamentNumber,
        step: u64,
    ) -> bool {
        if !self.prepare(ui.ctx(), model.model()) {
            self.stroke = None;
            return false;
        }
        let Some(surfaces) = self.surfaces.clone() else {
            return false;
        };
        let (is_pressed, is_down, shift, now, moves) = ui.input(|input| {
            let moves = input.events.iter().filter_map(|event| match event {
                egui::Event::PointerMoved(spot) => Some(*spot),
                _ => None,
            });
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.modifiers.shift,
                input.pointer.interact_pos(),
                moves.collect::<Vec<_>>(),
            )
        });
        let hit = |model: &OpenModel, spot: Pos2| {
            let (start, direction) = seen.line_through(spot);
            let visible = &model.visible;
            surfaces.first_hit(model.model(), start.into(), direction.into(), visible)
        };
        if is_pressed
            && !shift
            && response.contains_pointer()
            && let Some(at) = now
            && let Some(first) = hit(model, at)
        {
            self.stroke = Some(Stroke {
                step,
                filament,
                at,
                last: None,
                dabs: Vec::new(),
            });
            self.dab(&surfaces, seen, model, Some(first), at);
        }
        if self.stroke.is_none() {
            return false;
        }
        let radius = self.size / 2.0;
        for (index, &to) in moves.iter().enumerate() {
            let Some(stroke) = &self.stroke else { break };
            let from = stroke.at;
            // Close together, so that the stroke follows the surface. But not
            // closer than anyone can see.
            let dots = stroke.last.map_or(1.0, |last| {
                radius / seen.dot(last.point.into()).max(f64::MIN_POSITIVE)
            });
            let far = from.distance(to);
            let is_last = !is_down && index + 1 == moves.len();
            if far < (dots * 0.1).max(1.0) as f32 && !is_last {
                continue;
            }
            let steps = (f64::from(far) / (dots * 0.5).max(1.0)).ceil().max(1.0) as usize;
            for step in 1..=steps {
                let spot = from.lerp(to, step as f32 / steps as f32);
                let hit = hit(model, spot);
                self.dab(&surfaces, seen, model, hit, spot);
            }
        }
        if !is_down {
            self.stroke = None;
        }
        model.show_brush();
        true
    }

    /// Paints one stretch of the stroke. Without a hit, the mouse is beside
    /// the model.
    fn dab(
        &mut self,
        surfaces: &Surfaces,
        seen: &Seen<'_>,
        model: &mut OpenModel,
        hit: Option<Hit>,
        at: Pos2,
    ) {
        let Some(stroke) = &mut self.stroke else {
            return;
        };
        let moved = f64::from(stroke.at.distance(at));
        stroke.at = at;
        let last = std::mem::replace(&mut stroke.last, hit);
        let Some(hit) = hit else {
            return;
        };
        let radius = self.size / 2.0;
        let point = DVec3::from(hit.point);
        // If the next spot is much farther than the mouse went, it is on
        // something behind or in front of the last one.
        let reach = (moved * seen.dot(point) * 4.0).max(radius * 2.0);
        let is_near = |last: &Hit| {
            last.target.part == hit.target.part && DVec3::from(last.point).distance(point) <= reach
        };
        let dab = Dab {
            hit,
            from: last.filter(is_near).unwrap_or(hit).point,
            eye: seen.line_through(at).0.into(),
            radius,
            filament: stroke.filament,
        };
        stroke.dabs.push(dab);
        model.brush(surfaces, &stroke.dabs, stroke.step);
    }

    /// Shows how large the brush is where the mouse is.
    pub fn draw(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        seen: &Seen<'_>,
        model: &OpenModel,
        to_screen: Mat4,
    ) {
        let Some(surfaces) = &self.surfaces else {
            return;
        };
        let Some(spot) = response.hover_pos().or(self.stroke.as_ref().map(|s| s.at)) else {
            return;
        };
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        let (start, direction) = seen.line_through(spot);
        let visible = &model.visible;
        let model = model.model();
        let hit = surfaces.first_hit(model, start.into(), direction.into(), visible);
        let Some(hit) = hit else {
            return;
        };
        if !hit.is_front {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            return;
        }
        let part = &model.parts[hit.target.part];
        let corners = part.mesh.triangles()[hit.target.triangle];
        let [a, b, c] = corners.map(|corner| {
            let point = part.placement.apply(part.mesh.points()[corner as usize]);
            DVec3::from(point.map(f64::from))
        });
        // A ring that lies on the surface
        let up = (b - a)
            .cross(c - a)
            .normalize_or(-direction.normalize_or_zero());
        let (right, front) = up.any_orthonormal_pair();
        let radius = self.size / 2.0;
        let ring = (0..=48).filter_map(|step| {
            let (sin, cos) = (f64::from(step) / 48.0 * std::f64::consts::TAU).sin_cos();
            let point = DVec3::from(hit.point) + (right * cos + front * sin) * radius;
            on_screen(to_screen, seen.rect, (point - seen.middle).as_vec3())
        });
        let ring: Vec<Pos2> = ring.collect();
        let painter = ui.painter_at(seen.rect);
        // Two colors, so that it can be seen on any filament
        for line in [
            Line::new(3.0, Color32::from_black_alpha(160)),
            Line::new(1.5, Color32::WHITE),
        ] {
            painter.line(ring.clone(), line);
        }
    }
}

/// The place of a point on the screen. Anything behind the camera has none.
pub fn on_screen(to_screen: Mat4, rect: egui::Rect, point: Vec3) -> Option<Pos2> {
    let at = to_screen * point.extend(1.0);
    (at.w > 0.0).then(|| {
        let x = (at.x / at.w + 1.0) / 2.0 * rect.width();
        let y = (1.0 - at.y / at.w) / 2.0 * rect.height();
        rect.min + egui::vec2(x, y)
    })
}

/// True if both models have the same shapes. Their colors can differ.
fn has_same_meshes(one: &Model, other: &Model) -> bool {
    one.parts.len() == other.parts.len()
        && one
            .parts
            .iter()
            .zip(&other.parts)
            .all(|(one, other)| Arc::ptr_eq(&one.mesh, &other.mesh))
}
