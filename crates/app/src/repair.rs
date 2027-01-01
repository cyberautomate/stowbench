//! The repair tool: its panel, and which loose pieces the person chose.

use std::sync::Arc;

use eframe::egui::{self, RichText};
use stowbench_engine::{Command, Piece, ProblemKind};

use crate::app::{long_list, progress_bar};
use crate::camera::Camera;
use crate::check_panel::CheckPanel;
use crate::look;
use crate::session::{CheckState, Finding, OpenModel, Spot};
use crate::settings::Unit;
use crate::text;

/// Pieces smaller than this in every direction are hardly ever meant to be
/// there. In millimetres.
const TINY: f64 = 1.0;

#[derive(Default)]
pub struct RepairTool {
    /// The list that the loose pieces come from.
    findings: Option<Arc<Vec<Finding>>>,
    /// Whether each loose piece will be removed.
    remove: Vec<bool>,
    /// The size of each loose piece, once it is known.
    sizes: Vec<Option<[f64; 3]>>,
}

impl RepairTool {
    /// Shows the panel. Returns the repair that the person asked for.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut OpenModel,
        check: &mut CheckPanel,
        camera: &mut Camera,
        unit: Unit,
    ) -> Option<Command> {
        look::heading(ui, text::TOOL_REPAIR);
        ui.label(text::REPAIR_ABOUT);
        ui.add_space(4.0);
        if let Some((command, progress)) = model.changing() {
            ui.label(text::running(command));
            if progress_bar(ui, progress, text::CANCEL) {
                model.cancel_change();
            }
            return None;
        }
        let CheckState::Done(findings) = model.check_state() else {
            ui.label(text::REPAIR_NO_CHECK);
            return None;
        };
        let findings = Arc::clone(findings);
        report(ui, model);

        let loose = findings
            .iter()
            .find(|found| found.kind == ProblemKind::LoosePiece);
        // A change makes a new list, with other pieces in it.
        let is_known = self
            .findings
            .as_ref()
            .is_some_and(|known| Arc::ptr_eq(known, &findings));
        if !is_known {
            self.findings = Some(Arc::clone(&findings));
            let count = loose.map_or(0, |loose| loose.places.len());
            self.remove = vec![false; count];
            self.sizes = vec![None; count];
        }
        if let Some(loose) = loose {
            self.pieces(ui, model, &findings, loose, check, camera, unit);
        }

        let has_problems = findings
            .iter()
            .any(|found| found.kind != ProblemKind::LoosePiece);
        let can_repair = has_problems || self.remove.contains(&true);
        if findings.is_empty() && model.repaired().is_none() {
            ui.label(text::REPAIR_NOTHING);
        }
        ui.add_space(4.0);
        let button = look::main_button(ui, text::REPAIR_APPLY);
        if !ui.add_enabled(can_repair, button).clicked() {
            return None;
        }
        let places = loose.into_iter().flat_map(|loose| &loose.places);
        let chosen = places.zip(&self.remove).filter(|(_, remove)| **remove);
        let remove = chosen.map(|(spot, _)| Piece {
            part: spot.part,
            triangles: spot.place(ProblemKind::LoosePiece).triangles.clone(),
        });
        Some(Command::Repair {
            remove: remove.collect(),
        })
    }

    #[expect(clippy::too_many_arguments, reason = "only used in one place")]
    fn pieces(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut OpenModel,
        findings: &Arc<Vec<Finding>>,
        loose: &Finding,
        check: &mut CheckPanel,
        camera: &mut Camera,
        unit: Unit,
    ) {
        ui.add_space(4.0);
        ui.label(RichText::new(text::REPAIR_PIECES).strong());
        ui.label(RichText::new(text::REPAIR_PIECES_ABOUT).small());
        ui.horizontal(|ui| {
            let tiny = ui
                .button(text::REPAIR_PIECES_TINY)
                .on_hover_text(text::REPAIR_PIECES_TINY_HINT);
            if tiny.clicked() {
                let sizes = loose.places.iter().zip(&mut self.sizes);
                for ((spot, known), remove) in sizes.zip(&mut self.remove) {
                    let size = known.get_or_insert_with(|| size(model, spot));
                    *remove = size.iter().all(|&length| length < TINY);
                }
            }
            if ui.button(text::REPAIR_PIECES_NONE).clicked() {
                self.remove.fill(false);
            }
        });
        let mut look = None;
        long_list(ui, "loose pieces", loose.places.len(), |ui, index| {
            let size = self.sizes[index].get_or_insert_with(|| size(model, &loose.places[index]));
            let sizes = size.map(|length| unit.number(length));
            let name = format!("{} {}", sizes.join(" × "), unit.symbol());
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.remove[index], "");
                let is_marked = check.chosen(ProblemKind::LoosePiece) == Some(index);
                if ui.selectable_label(is_marked, name).clicked() {
                    look = Some(index);
                }
            });
        });
        if let Some(index) = look {
            check.choose(findings, loose, index, model, camera);
        }
    }
}

/// Says what the last repair did.
fn report(ui: &mut egui::Ui, model: &OpenModel) {
    let Some(repaired) = model.repaired() else {
        return;
    };
    let mut lines: Vec<String> = repaired
        .fixed
        .iter()
        .map(|&(kind, number)| text::fixed(kind, number))
        .collect();
    if repaired.removed > 0 {
        lines.push(text::fixed(ProblemKind::LoosePiece, repaired.removed));
    }
    if lines.is_empty() {
        ui.label(RichText::new(text::REPAIR_NO_CHANGE).strong());
    } else {
        ui.label(RichText::new(text::REPAIR_DONE).strong());
        for line in lines {
            ui.label(format!("• {line}"));
        }
    }
    if repaired.left > 0 {
        let color = ui.visuals().warn_fg_color;
        ui.label(RichText::new(text::left(repaired.left)).color(color));
    }
    ui.add_space(4.0);
}

/// The size of a loose piece as it sits in the model, in millimetres.
fn size(model: &OpenModel, spot: &Spot) -> [f64; 3] {
    let part = &model.model().parts[spot.part];
    let (mut min, mut max) = ([f64::MAX; 3], [f64::MIN; 3]);
    for &triangle in &spot.place(ProblemKind::LoosePiece).triangles {
        for corner in part.mesh.triangles()[triangle as usize] {
            let point = part.placement.apply(part.mesh.points()[corner as usize]);
            for (axis, value) in point.map(f64::from).into_iter().enumerate() {
                min[axis] = min[axis].min(value);
                max[axis] = max[axis].max(value);
            }
        }
    }
    std::array::from_fn(|axis| (max[axis] - min[axis]).max(0.0))
}
