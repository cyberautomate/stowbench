//! The edit tool: text, raised or engraved, on a flat face of the model,
//! and simple shapes on a face or alone.

use std::path::Path;
use std::sync::Arc;

use eframe::egui::{self, PointerButton, RichText, Stroke};
use glam::{DVec3, Mat4};
use stowbench_engine::{
    Command, FilamentNumber, FontData, Model, OnFace, Plane, Shape, ShapeEdit, Target, TextEdit,
    add_shape, letter_outlines,
};

use crate::app::progress_bar;
use crate::brush::{Seen, on_screen};
use crate::look;
use crate::session::OpenModel;
use crate::settings::Unit;
use crate::text;

/// Inter, which comes with the app. Its license is in `fonts/OFL.txt`.
const INTER: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");

/// The text as it would be added, and its outlines on the face or why it
/// can't be made.
type Preview = (TextEdit, Result<Vec<Vec<[f64; 3]>>, String>);

/// The shape as it would be added, and lines round it or why it can't be.
type ShapePreview = (ShapeEdit, Result<Vec<Vec<[f64; 3]>>, String>);

/// What the tool adds.
#[derive(Clone, Copy, PartialEq)]
enum Adds {
    Text,
    Shape,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Box,
    Cylinder,
    Cone,
    Sphere,
}

pub struct EditTool {
    adds: Adds,
    text: String,
    /// Inter first, then any font files chosen.
    fonts: Vec<FontData>,
    font: usize,
    /// How tall capital letters are, in millimetres.
    height: f64,
    /// How far raised text stands up, in millimetres.
    raised_height: f64,
    /// How deep engraved text goes, in millimetres.
    depth: f64,
    /// Degrees, anticlockwise on the face.
    turn: f64,
    raised: bool,
    filament: Option<FilamentNumber>,
    /// Where the text goes, once a face is clicked.
    placed: Option<Placed>,
    /// True while the text is being dragged along its face.
    dragging: bool,
    /// What went wrong reading a font file.
    pub font_problem: Option<String>,
    /// The outlines on the face, and what they were made for.
    preview: Option<Preview>,
    /// The model the placement was made on.
    model: Option<Arc<Model>>,
    kind: Kind,
    /// Width, depth and height of a box, in millimetres.
    box_size: [f64; 3],
    /// Diameter and height of a cylinder or cone, in millimetres.
    round_size: [f64; 2],
    sphere_diameter: f64,
    /// The shape goes on the plate beside the model, not on a face.
    alone: bool,
    shape_preview: Option<ShapePreview>,
}

/// Text placed on a face, not yet added.
#[derive(Clone, Copy, PartialEq)]
struct Placed {
    part: usize,
    point: [f64; 3],
    normal: [f64; 3],
}

/// What the person asked for in the panel.
pub enum EditAsk {
    Change(Command),
    ChooseFont,
}

impl Default for EditTool {
    fn default() -> Self {
        Self {
            adds: Adds::Text,
            text: String::from(text::EDIT_SAMPLE),
            fonts: vec![FontData {
                name: String::from("Inter"),
                bytes: Arc::from(INTER),
            }],
            font: 0,
            height: 8.0,
            raised_height: 1.0,
            depth: 0.6,
            turn: 0.0,
            raised: true,
            filament: None,
            placed: None,
            dragging: false,
            font_problem: None,
            preview: None,
            model: None,
            kind: Kind::Box,
            box_size: [20.0, 20.0, 10.0],
            round_size: [20.0, 10.0],
            sphere_diameter: 20.0,
            alone: false,
            shape_preview: None,
        }
    }
}

impl EditTool {
    /// Adds a font from a file, and chooses it.
    pub fn add_font(&mut self, path: &Path) {
        let name = path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.font_problem = None;
        match std::fs::read(path) {
            Ok(bytes) => {
                if let Err(stowbench_engine::TextError::NotAFont) =
                    letter_outlines(&bytes, "A", 10.0)
                {
                    self.font_problem = Some(text::edit_not_a_font(&name));
                    return;
                }
                self.fonts.push(FontData {
                    name,
                    bytes: Arc::from(bytes),
                });
                self.font = self.fonts.len() - 1;
            }
            Err(error) => self.font_problem = Some(text::edit_font_unreadable(&name, &error)),
        }
    }

    /// The shape as it would be added, once it is placed or alone.
    fn shape_edit(&self) -> Option<ShapeEdit> {
        let on = if self.alone {
            None
        } else {
            let placed = self.placed?;
            Some(OnFace {
                part: placed.part,
                place: Plane {
                    point: placed.point,
                    normal: placed.normal,
                },
            })
        };
        let shape = match self.kind {
            Kind::Box => Shape::Box {
                width: self.box_size[0],
                depth: self.box_size[1],
                height: self.box_size[2],
            },
            Kind::Cylinder => Shape::Cylinder {
                diameter: self.round_size[0],
                height: self.round_size[1],
            },
            Kind::Cone => Shape::Cone {
                diameter: self.round_size[0],
                height: self.round_size[1],
            },
            Kind::Sphere => Shape::Sphere {
                diameter: self.sphere_diameter,
            },
        };
        Some(ShapeEdit {
            shape,
            on,
            turn: self.turn,
            filament: self.filament,
        })
    }

    /// The text as it would be added, once it is placed.
    fn edit(&self) -> Option<TextEdit> {
        let placed = self.placed?;
        Some(TextEdit {
            part: placed.part,
            place: Plane {
                point: placed.point,
                normal: placed.normal,
            },
            text: self.text.clone(),
            font: self.fonts[self.font].clone(),
            height: self.height,
            depth: if self.raised {
                self.raised_height
            } else {
                self.depth
            },
            turn: self.turn,
            raised: self.raised,
            filament: self.filament,
        })
    }

    /// Forgets the placement if the model changed under it.
    fn follow(&mut self, model: &OpenModel) {
        let now = model.model();
        if self
            .model
            .as_ref()
            .is_some_and(|was| !Arc::ptr_eq(was, now))
        {
            self.placed = None;
            self.dragging = false;
        }
        self.model = Some(Arc::clone(now));
    }

    /// Shows the panel. Returns what the person asked for.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut OpenModel,
        unit: Unit,
    ) -> Option<EditAsk> {
        look::heading(ui, text::TOOL_EDIT);
        ui.label(text::EDIT_ABOUT);
        ui.add_space(4.0);
        if let Some((command, progress)) = model.changing() {
            ui.label(text::running(command));
            if progress_bar(ui, progress, text::CANCEL) {
                model.cancel_change();
            }
            return None;
        }
        self.follow(model);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.adds, Adds::Text, text::EDIT_ADDS_TEXT);
            ui.selectable_value(&mut self.adds, Adds::Shape, text::EDIT_ADDS_SHAPE);
        });
        ui.add_space(4.0);
        if self.adds == Adds::Shape {
            return self.show_shape(ui, model, unit);
        }
        let mut asked = None;
        ui.label(RichText::new(text::EDIT_TEXT).strong());
        ui.add(
            egui::TextEdit::multiline(&mut self.text)
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(4.0);
        let length = |ui: &mut egui::Ui, label: &str, hint: &str, value: &mut f64, most: f64| {
            length_field(ui, unit, label, hint, value, most);
        };
        egui::Grid::new("edit text").num_columns(2).show(ui, |ui| {
            ui.label(text::EDIT_FONT);
            let names: Vec<String> = self.fonts.iter().map(|font| font.name.clone()).collect();
            egui::ComboBox::from_id_salt("font")
                .selected_text(&names[self.font])
                .show_ui(ui, |ui| {
                    for (at, name) in names.iter().enumerate() {
                        ui.selectable_value(&mut self.font, at, name);
                    }
                });
            ui.end_row();
            length(
                ui,
                text::EDIT_HEIGHT,
                text::EDIT_HEIGHT_HINT,
                &mut self.height,
                500.0,
            );
            ui.label(text::EDIT_KIND);
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.raised, true, text::EDIT_RAISED);
                ui.radio_value(&mut self.raised, false, text::EDIT_ENGRAVED);
            });
            ui.end_row();
            if self.raised {
                length(
                    ui,
                    text::EDIT_STANDS,
                    text::EDIT_STANDS_HINT,
                    &mut self.raised_height,
                    100.0,
                );
            } else {
                length(
                    ui,
                    text::EDIT_DEPTH,
                    text::EDIT_DEPTH_HINT,
                    &mut self.depth,
                    100.0,
                );
            }
            turn_row(ui, &mut self.turn, text::EDIT_TURN_HINT);
            if self.raised {
                filament_row(
                    ui,
                    &model.model().palette,
                    &mut self.filament,
                    text::EDIT_SAME_FILAMENT,
                );
            }
        });
        if ui.button(text::EDIT_CHOOSE_FONT).clicked() {
            asked = Some(EditAsk::ChooseFont);
        }
        if let Some(problem) = &self.font_problem {
            ui.label(RichText::new(problem).color(ui.visuals().error_fg_color));
        }
        ui.add_space(8.0);
        if let Some(Err(problem)) = self.preview().map(|(_, result)| result) {
            ui.label(RichText::new(problem).color(ui.visuals().error_fg_color));
        } else if self.placed.is_none() {
            ui.label(RichText::new(text::EDIT_CLICK).weak());
        } else {
            ui.label(RichText::new(text::EDIT_DRAG).weak());
        }
        let can_add = self.preview().is_some_and(|(_, result)| result.is_ok());
        if ui
            .add_enabled(can_add, look::main_button(ui, text::EDIT_ADD))
            .clicked()
            && let Some(edit) = self.edit()
        {
            asked = Some(EditAsk::Change(Command::Text(edit)));
            self.placed = None;
        }
        asked
    }

    /// The panel for shapes.
    fn show_shape(&mut self, ui: &mut egui::Ui, model: &OpenModel, unit: Unit) -> Option<EditAsk> {
        let mut asked = None;
        let length = |ui: &mut egui::Ui, label: &str, hint: &str, value: &mut f64| {
            length_field(ui, unit, label, hint, value, 1000.0);
        };
        egui::Grid::new("edit shape").num_columns(2).show(ui, |ui| {
            ui.label(text::EDIT_SHAPE);
            let names = [
                (Kind::Box, text::EDIT_BOX),
                (Kind::Cylinder, text::EDIT_CYLINDER),
                (Kind::Cone, text::EDIT_CONE),
                (Kind::Sphere, text::EDIT_SPHERE),
            ];
            let chosen = names
                .iter()
                .find(|(kind, _)| *kind == self.kind)
                .map_or("", |(_, name)| name);
            egui::ComboBox::from_id_salt("shape")
                .selected_text(chosen)
                .show_ui(ui, |ui| {
                    for (kind, name) in names {
                        ui.selectable_value(&mut self.kind, kind, name);
                    }
                });
            ui.end_row();
            match self.kind {
                Kind::Box => {
                    let [width, depth, height] = &mut self.box_size;
                    length(ui, text::EDIT_WIDTH, text::EDIT_WIDTH_HINT, width);
                    length(
                        ui,
                        text::EDIT_SHAPE_DEPTH,
                        text::EDIT_SHAPE_DEPTH_HINT,
                        depth,
                    );
                    length(
                        ui,
                        text::EDIT_SHAPE_HEIGHT,
                        text::EDIT_SHAPE_HEIGHT_HINT,
                        height,
                    );
                }
                Kind::Cylinder | Kind::Cone => {
                    let [diameter, height] = &mut self.round_size;
                    length(ui, text::EDIT_DIAMETER, text::EDIT_DIAMETER_HINT, diameter);
                    length(
                        ui,
                        text::EDIT_SHAPE_HEIGHT,
                        text::EDIT_SHAPE_HEIGHT_HINT,
                        height,
                    );
                }
                Kind::Sphere => {
                    length(
                        ui,
                        text::EDIT_DIAMETER,
                        text::EDIT_SPHERE_HINT,
                        &mut self.sphere_diameter,
                    );
                }
            }
            ui.label(text::EDIT_WHERE);
            ui.vertical(|ui| {
                ui.radio_value(&mut self.alone, false, text::EDIT_ON_FACE);
                ui.radio_value(&mut self.alone, true, text::EDIT_ALONE);
            });
            ui.end_row();
            turn_row(ui, &mut self.turn, text::EDIT_SHAPE_TURN_HINT);
            let none = if self.alone {
                text::EDIT_NO_FILAMENT
            } else {
                text::EDIT_SAME_FILAMENT
            };
            filament_row(ui, &model.model().palette, &mut self.filament, none);
        });
        ui.add_space(8.0);
        let problem = self
            .shape_preview(model)
            .and_then(|(_, result)| result.err());
        if let Some(problem) = problem {
            ui.label(RichText::new(problem).color(ui.visuals().error_fg_color));
        } else if self.alone {
            ui.label(RichText::new(text::EDIT_SHAPE_ALONE).weak());
        } else if self.placed.is_none() {
            ui.label(RichText::new(text::EDIT_SHAPE_CLICK).weak());
        } else {
            ui.label(RichText::new(text::EDIT_SHAPE_DRAG).weak());
        }
        let can_add = self
            .shape_preview(model)
            .is_some_and(|(_, result)| result.is_ok());
        if ui
            .add_enabled(can_add, look::main_button(ui, text::EDIT_ADD_SHAPE))
            .clicked()
            && let Some(edit) = self.shape_edit()
        {
            asked = Some(EditAsk::Change(Command::Shape(edit)));
            self.placed = None;
        }
        asked
    }

    /// Lines round the shape where it would go, made again when anything
    /// changes.
    fn shape_preview(&mut self, model: &OpenModel) -> Option<ShapePreview> {
        let edit = self.shape_edit()?;
        let is_current = self
            .shape_preview
            .as_ref()
            .is_some_and(|(made_for, _)| *made_for == edit);
        if !is_current {
            let now = model.model();
            let lines = add_shape(now, &edit)
                .map(|_| edit.outline(now))
                .map_err(|error| error.to_string());
            self.shape_preview = Some((edit, lines));
        }
        self.shape_preview.clone()
    }

    /// The outlines of the text on its face, made again when anything
    /// changes.
    fn preview(&mut self) -> Option<&Preview> {
        let edit = self.edit()?;
        let is_current = self
            .preview
            .as_ref()
            .is_some_and(|(made_for, _)| *made_for == edit);
        if !is_current {
            let outlines = edit.outlines_on_face().map_err(|error| error.to_string());
            self.preview = Some((edit, outlines));
        }
        self.preview.as_ref()
    }

    /// Places the text where a face is clicked, and drags it along the face.
    /// Returns true while it is being dragged, when the mouse doesn't turn
    /// the view.
    pub fn use_mouse(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        seen: &Seen,
        model: &OpenModel,
    ) -> bool {
        if model.changing().is_some() {
            self.dragging = false;
            return false;
        }
        self.follow(model);
        if response.hovered() && !response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let shift = ui.input(|input| input.modifiers.shift);
        if response.drag_started_by(PointerButton::Primary) && !shift {
            let origin = ui.input(|input| input.pointer.press_origin());
            let hit = origin.and_then(|spot| face_under(seen, model, spot));
            self.dragging = match (hit, self.placed) {
                (Some(hit), Some(placed)) => is_same_face(&hit, &placed),
                _ => false,
            };
        }
        if response.clicked_by(PointerButton::Primary)
            && let Some(hit) = response
                .interact_pointer_pos()
                .and_then(|spot| face_under(seen, model, spot))
        {
            self.placed = Some(hit);
            self.alone = false;
        }
        if !self.dragging {
            return false;
        }
        if !response.dragged_by(PointerButton::Primary) {
            self.dragging = false;
            return true;
        }
        if let (Some(placed), Some(spot)) = (&mut self.placed, response.interact_pointer_pos()) {
            let (start, direction) = seen.line_through(spot);
            let normal = DVec3::from(placed.normal);
            let across = direction.dot(normal);
            if across.abs() > 1e-9 {
                let along = (DVec3::from(placed.point) - start).dot(normal) / across;
                if along > 0.0 {
                    placed.point = (start + direction * along).into();
                }
            }
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        true
    }

    /// Draws the outlines of the text where it will go.
    pub fn draw(&mut self, ui: &egui::Ui, rect: egui::Rect, model: &OpenModel, to_screen: Mat4) {
        let middle = DVec3::from(model.bounds.center().map(f64::from));
        let color = look::accent(ui);
        if self.adds == Adds::Shape {
            let Some((_, Ok(lines))) = self.shape_preview(model) else {
                return;
            };
            let painter = ui.painter_at(rect);
            for line in lines {
                let corners: Vec<_> = line
                    .iter()
                    .filter_map(|&point| {
                        on_screen(to_screen, rect, (DVec3::from(point) - middle).as_vec3())
                    })
                    .collect();
                if corners.len() == line.len() && corners.len() >= 2 {
                    painter.add(egui::Shape::line(corners, Stroke::new(1.5, color)));
                }
            }
            return;
        }
        let Some((edit, Ok(outlines))) = self.preview() else {
            return;
        };
        let lift = DVec3::from(edit.place.normal).normalize_or_zero() * 0.05;
        let painter = ui.painter_at(rect);
        for outline in outlines {
            let corners: Vec<_> = outline
                .iter()
                .filter_map(|&point| {
                    on_screen(
                        to_screen,
                        rect,
                        (DVec3::from(point) + lift - middle).as_vec3(),
                    )
                })
                .collect();
            if corners.len() == outline.len() && corners.len() >= 3 {
                painter.add(egui::Shape::closed_line(corners, Stroke::new(1.5, color)));
            }
        }
    }
}

/// The part, spot and facing of the face under a spot on the screen.
fn face_under(seen: &Seen, model: &OpenModel, spot: egui::Pos2) -> Option<Placed> {
    let (start, direction) = seen.line_through(spot);
    let now = model.model();
    let target = now.first_hit(start.into(), direction.into(), &model.visible)?;
    let (point, normal) = hit_on(now, target)?;
    Some(Placed {
        part: target.part,
        point,
        normal,
    })
}

/// Where a line hit a triangle, and which way the triangle faces, in the
/// model.
fn hit_on(model: &Model, target: Target) -> Option<([f64; 3], [f64; 3])> {
    let part = model.parts.get(target.part)?;
    let points = part.mesh.points();
    let corners =
        part.mesh.triangles().get(target.triangle)?.map(|corner| {
            DVec3::from(part.placement.apply(points[corner as usize]).map(f64::from))
        });
    let [first, second] = target.along.map(f64::from);
    let point = corners[0] + (corners[1] - corners[0]) * first + (corners[2] - corners[0]) * second;
    let mut normal = (corners[1] - corners[0])
        .cross(corners[2] - corners[0])
        .try_normalize()?;
    // A mirror image turns the order of corners round.
    if part.placement.is_mirrored() {
        normal = -normal;
    }
    Some((point.into(), normal.into()))
}

fn is_same_face(hit: &Placed, placed: &Placed) -> bool {
    let (a, b) = (DVec3::from(hit.normal), DVec3::from(placed.normal));
    let offset = (DVec3::from(hit.point) - DVec3::from(placed.point)).dot(b);
    hit.part == placed.part && a.dot(b) > 0.999 && offset.abs() < 1e-3
}

/// A row of the panel with a length in the chosen unit.
fn length_field(
    ui: &mut egui::Ui,
    unit: Unit,
    label: &str,
    hint: &str,
    value: &mut f64,
    most: f64,
) {
    let per_unit = unit.in_millimetres();
    let decimals = if unit == Unit::Inches { 3 } else { 1 };
    let label = ui.label(label);
    let mut shown = *value / per_unit;
    let field = egui::DragValue::new(&mut shown)
        .range(0.1 / per_unit..=most / per_unit)
        .speed(0.1 / per_unit)
        .max_decimals(decimals)
        .suffix(format!(" {}", unit.symbol()));
    if ui
        .add(field)
        .labelled_by(label.id)
        .on_hover_text(hint)
        .changed()
    {
        *value = shown * per_unit;
    }
    ui.end_row();
}

/// A row of the panel with a turn in degrees.
fn turn_row(ui: &mut egui::Ui, turn: &mut f64, hint: &str) {
    let label = ui.label(text::EDIT_TURN);
    ui.add(
        egui::DragValue::new(turn)
            .range(-180.0..=180.0)
            .speed(1.0)
            .max_decimals(1)
            .suffix("°"),
    )
    .labelled_by(label.id)
    .on_hover_text(hint);
    ui.end_row();
}

/// A row of the panel to choose a filament, if the model has colors.
/// `none` names the choice of no filament of its own.
fn filament_row(
    ui: &mut egui::Ui,
    palette: &[stowbench_engine::Filament],
    filament: &mut Option<FilamentNumber>,
    none: &str,
) {
    if palette.is_empty() {
        return;
    }
    ui.label(text::EDIT_FILAMENT);
    let name = |number: Option<FilamentNumber>| match number {
        None => String::from(none),
        Some(number) => {
            let at = usize::from(number.get());
            let name = palette
                .get(at - 1)
                .and_then(|filament| filament.name.as_deref());
            text::filament(at, name)
        }
    };
    egui::ComboBox::from_id_salt("edit filament")
        .selected_text(name(*filament))
        .show_ui(ui, |ui| {
            ui.selectable_value(filament, None, name(None));
            for at in 1..=palette.len() {
                let number = u16::try_from(at).ok().and_then(FilamentNumber::new);
                ui.selectable_value(filament, number, name(number));
            }
        });
    ui.end_row();
}
