//! The window: tools on the left, the model in the middle, details on the right.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Key, KeyboardShortcut, Modifiers, PointerButton, RichText, Sense,
};
use glam::Vec2;
use stowbench_engine::OPENS;

use crate::camera::Camera;
use crate::session::{OpenModel, Session};
use crate::{text, viewport};

const OPEN_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);

pub struct StowBench {
    session: Session,
    camera: Camera,
}

impl StowBench {
    pub fn new(
        context: &eframe::CreationContext<'_>,
        file: Option<PathBuf>,
    ) -> Result<Self, String> {
        let graphics = context
            .wgpu_render_state
            .as_ref()
            .ok_or(text::ERROR_START)?;
        viewport::install(graphics);

        let mut app = Self {
            session: Session::default(),
            camera: Camera::fitting(1.0),
        };
        if let Some(file) = file {
            app.open(&context.egui_ctx, file);
        }
        Ok(app)
    }

    fn open(&mut self, context: &egui::Context, path: PathBuf) {
        let context = context.clone();
        self.session.open(path, move || context.request_repaint());
    }

    fn choose_file(&mut self, context: &egui::Context, frame: &eframe::Frame) {
        let chosen = rfd::FileDialog::new()
            .add_filter(text::FILE_TYPES, &OPENS)
            .set_parent(frame)
            .pick_file();
        if let Some(path) = chosen {
            self.open(context, path);
        }
    }

    fn tools(&mut self, ui: &mut egui::Ui) -> bool {
        ui.add_space(8.0);
        let open = ui
            .add_sized(
                [ui.available_width(), 32.0],
                egui::Button::new(text::OPEN_BUTTON),
            )
            .on_hover_text(text::OPEN_HINT)
            .clicked();
        ui.add_space(12.0);
        ui.label(RichText::new(text::TOOLS).strong());
        // The only tool so far. The others will be listed under it.
        let _ = ui.selectable_label(true, text::TOOL_VIEW);
        open
    }

    fn details(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.heading(text::MODEL);
        let Some(model) = self.session.model_mut() else {
            ui.label(text::NO_MODEL);
            return;
        };
        let [width, depth, height] = model.bounds.size().map(text::millimetres);
        ui.label(text::FILE);
        ui.add(egui::Label::new(RichText::new(&model.file_name).strong()).truncate())
            .on_hover_text(&model.file_name);
        ui.add_space(4.0);
        pairs(
            ui,
            "size",
            &[
                (text::WIDTH, &width),
                (text::DEPTH, &depth),
                (text::HEIGHT, &height),
                (text::TRIANGLES, &text::count(model.triangle_count)),
            ],
        );
        for note in &model.notes {
            ui.add_space(4.0);
            ui.label(RichText::new(note).small());
        }
        if !model.palette.is_empty() {
            ui.add_space(16.0);
            filament_list(ui, model);
        }
        if model.part_names.len() > 1 {
            ui.add_space(16.0);
            part_list(ui, model);
        }

        ui.add_space(16.0);
        ui.heading(text::VIEW);
        let fit = ui
            .button(text::FIT_BUTTON)
            .on_hover_text(text::FIT_HINT)
            .clicked();
        if fit {
            self.camera.reset();
        }
        ui.add_space(4.0);
        pairs(ui, "controls", &text::CONTROLS);
    }

    /// Returns true if the person asked to choose a file.
    fn model_view(&mut self, ui: &mut egui::Ui) -> bool {
        let rect = ui.available_rect_before_wrap();
        let mut choose = false;
        if let Some(model) = self.session.model() {
            let view = Arc::clone(&model.view);
            let visible = model.visible.clone();
            let response = ui.allocate_rect(rect, Sense::click_and_drag());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Canvas, true, text::VIEW_LABEL)
            });
            self.move_camera(ui, &response);
            if rect.width() >= 1.0 && rect.height() >= 1.0 {
                ui.painter().add(viewport::picture(
                    rect,
                    view,
                    &visible,
                    self.camera.view(),
                    self.camera.projection(rect.width() / rect.height()),
                ));
            }
            if response.has_focus() {
                let stroke = ui.visuals().selection.stroke;
                ui.painter()
                    .rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
            }
        } else if self.session.opening().is_none() {
            ui.vertical_centered(|ui| {
                ui.add_space((rect.height() / 2.0 - 60.0).max(0.0));
                ui.label(RichText::new(text::EMPTY_TITLE).size(24.0));
                ui.label(text::EMPTY_BODY);
                ui.add_space(12.0);
                choose = ui.button(text::OPEN_BUTTON).clicked();
            });
        }

        if let Some(file) = self.session.opening() {
            message(ui, "opening", rect, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(text::opening(file));
                });
            });
        }
        if let Some(problem) = self.session.problem() {
            let mut dismiss = false;
            message(ui, "problem", rect, |ui| {
                ui.label(RichText::new(&problem.title).heading());
                ui.label(&problem.explanation);
                ui.add_space(4.0);
                dismiss = ui.button(text::DISMISS).clicked();
            });
            if dismiss {
                self.session.dismiss_problem();
            }
        }
        if ui.input(|input| !input.raw.hovered_files.is_empty()) {
            let painter = ui.painter();
            painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(160));
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                text::DROP_NOW,
                egui::FontId::proportional(24.0),
                egui::Color32::WHITE,
            );
        }
        choose
    }

    fn move_camera(&mut self, ui: &egui::Ui, response: &egui::Response) {
        if response.clicked() || response.drag_started() {
            response.request_focus();
        }
        let height = response.rect.height().max(1.0);
        let drag = response.drag_delta();
        let drag = Vec2::new(drag.x, drag.y);
        let shift = ui.input(|input| input.modifiers.shift);
        if response.dragged_by(PointerButton::Primary) && !shift {
            // Dragging the full height of the view is half a turn.
            self.camera.turn(drag / height * std::f32::consts::PI);
        } else if response.dragged() {
            self.camera.pan(drag / height);
        }
        if response.hovered() {
            let (scroll, pinch) =
                ui.input(|input| (input.smooth_scroll_delta().y, input.zoom_delta()));
            self.camera.zoom((scroll * 0.003).exp() * pinch);
        }
        if response.has_focus() {
            // Otherwise the arrow keys would move on to the next button.
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
            self.keyboard(ui);
        }
    }

    fn keyboard(&mut self, ui: &egui::Ui) {
        ui.input(|input| {
            for event in &input.events {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    continue;
                };
                let arrow = match key {
                    Key::ArrowLeft => Vec2::new(-1.0, 0.0),
                    Key::ArrowRight => Vec2::new(1.0, 0.0),
                    Key::ArrowUp => Vec2::new(0.0, -1.0),
                    Key::ArrowDown => Vec2::new(0.0, 1.0),
                    Key::Plus | Key::Equals => {
                        self.camera.zoom(1.15);
                        continue;
                    }
                    Key::Minus => {
                        self.camera.zoom(1.0 / 1.15);
                        continue;
                    }
                    _ => continue,
                };
                if modifiers.shift {
                    self.camera.pan(arrow * 0.05);
                } else {
                    self.camera.turn(arrow * 10.0_f32.to_radians());
                }
            }
        });
    }
}

impl eframe::App for StowBench {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let context = ui.ctx().clone();
        if self.session.update()
            && let Some(model) = self.session.model()
        {
            let size = glam::Vec3::from(model.bounds.size());
            self.camera = Camera::fitting(size.length() / 2.0);
            let title = text::window_title(&model.file_name);
            context.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }

        // One model is open at a time, so only the first file is used.
        let dropped = ui.input(|input| Some(input.raw.dropped_files.first()?.path().to_owned()));
        if let Some(path) = dropped {
            self.open(&context, path);
        }

        let mut choose = ui.input_mut(|input| input.consume_shortcut(&OPEN_SHORTCUT));
        if ui.input(|input| input.key_pressed(Key::Home)) {
            self.camera.reset();
        }

        egui::Panel::left("tools")
            .resizable(false)
            .exact_size(140.0)
            .show(ui, |ui| choose |= self.tools(ui));
        egui::Panel::right("details")
            .default_size(250.0)
            .size_range(220.0..=400.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.details(ui));
            });
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let background = ui.visuals().extreme_bg_color;
            ui.painter().rect_filled(ui.max_rect(), 0.0, background);
            choose |= self.model_view(ui);
        });

        if choose {
            self.choose_file(&context, frame);
        }
    }
}

fn pairs(ui: &mut egui::Ui, id: &str, rows: &[(&str, &str)]) {
    egui::Grid::new(id).num_columns(2).show(ui, |ui| {
        for (name, value) in rows {
            ui.label(*name);
            ui.label(*value);
            ui.end_row();
        }
    });
}

/// Every filament in the palette, with its color and number.
fn filament_list(ui: &mut egui::Ui, model: &OpenModel) {
    ui.heading(text::FILAMENTS);
    long_list(ui, "filaments", model.palette.len(), |ui, index| {
        let filament = &model.palette[index];
        ui.horizontal(|ui| {
            let size = egui::Vec2::splat(ui.spacing().icon_width);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let [red, green, blue] = filament.color;
            ui.painter().rect(
                rect,
                2.0,
                egui::Color32::from_rgb(red, green, blue),
                ui.visuals().widgets.noninteractive.fg_stroke,
                egui::StrokeKind::Inside,
            );
            let name = text::filament(index + 1, filament.name.as_deref());
            ui.label(&name).on_hover_text(&name);
        });
    });
}

/// A list that scrolls when it is long. Only the rows that can be seen are
/// drawn, so it stays fast.
fn long_list(ui: &mut egui::Ui, id: &str, count: usize, mut row: impl FnMut(&mut egui::Ui, usize)) {
    let height = ui.spacing().interact_size.y;
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(height * 9.0)
        .auto_shrink([false, true])
        .show_rows(ui, height, count, |ui, rows| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            for index in rows {
                row(ui, index);
            }
        });
}

/// Every part, with a box to show or hide it.
fn part_list(ui: &mut egui::Ui, model: &mut OpenModel) {
    ui.horizontal(|ui| {
        ui.heading(text::PARTS);
        ui.label(text::count(model.part_names.len()));
    });
    ui.horizontal(|ui| {
        if ui.button(text::SHOW_ALL).clicked() {
            model.visible.fill(true);
        }
        if ui.button(text::HIDE_ALL).clicked() {
            model.visible.fill(false);
        }
    });
    long_list(ui, "parts", model.part_names.len(), |ui, index| {
        let name = &model.part_names[index];
        ui.checkbox(&mut model.visible[index], name)
            .on_hover_text(name);
    });
}

/// A box over the top of the 3D view.
fn message(ui: &egui::Ui, id: &str, view: egui::Rect, contents: impl FnOnce(&mut egui::Ui)) {
    egui::Area::new(egui::Id::unique(id))
        .fixed_pos(view.center_top() + egui::vec2(0.0, 16.0))
        .pivot(Align2::CENTER_TOP)
        .show(ui.ctx(), |ui| {
            ui.set_max_width((view.width() - 32.0).clamp(120.0, 420.0));
            egui::Frame::popup(ui.style())
                .inner_margin(12.0)
                .show(ui, contents);
        });
}
