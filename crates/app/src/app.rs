//! The window: tools on the left, the model in the middle, details on the right.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Key, KeyboardShortcut, Modifiers, PointerButton, RichText, Sense,
};
use glam::{Vec2, Vec3};
use stowbench_engine::{
    Command, Format, OPENS, Peg, Progress, clearance_test, is_painted, save_copy,
};

use crate::arrange::{ArrangeAsk, ArrangeTool, draw_plates};
use crate::brush::Seen;
use crate::camera::Camera;
use crate::check_panel::CheckPanel;
use crate::connect::{ConnectAsk, ConnectTool, TEST_CLEARANCES};
use crate::cut::{CutAsk, CutTool};
use crate::edit::{EditAsk, EditTool};
use crate::fit::{FitAsk, FitTool};
use crate::guide::{EXAMPLE, Guide, GuideAsk};
use crate::leave::{self, Leaving, Next, Step};
use crate::look;
use crate::paint::{PaintTool, PaletteStep, swatch};
use crate::rebuild::RebuildTool;
use crate::repair::RepairTool;
use crate::resize::ResizeTool;
use crate::save_window::{Answer, Choices, SaveWindow};
use crate::session::{CheckState, MOST_SMOOTH_TRIANGLES, OpenModel, Session};
use crate::settings::{Settings, Unit};
use crate::simplify::SimplifyTool;
use crate::speed::{Now, SpeedTest};
use crate::split::{SplitAsk, SplitTool};
use crate::{about, crash, text, viewport};

const OPEN_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const SAVE_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);

const UNDO_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const REDO_SHORTCUTS: [KeyboardShortcut; 2] = [
    KeyboardShortcut::new(Modifiers::COMMAND, Key::Y),
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z),
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    View,
    Resize,
    Repair,
    Rebuild,
    Simplify,
    Paint,
    Edit,
    Cut,
    Split,
    Connect,
    Fit,
    Arrange,
}

pub struct StowBench {
    settings: Settings,
    tool: Tool,
    resize: ResizeTool,
    repair: RepairTool,
    rebuild: RebuildTool,
    simplify: SimplifyTool,
    paint: PaintTool,
    cut: CutTool,
    split: SplitTool,
    connect: ConnectTool,
    fit: FitTool,
    arrange: ArrangeTool,
    edit: EditTool,
    /// The part whose name can be changed in the list of parts.
    chosen_part: Option<usize>,
    /// What is in the name box while the person types there.
    part_name: Option<String>,
    check: CheckPanel,
    session: Session,
    camera: Camera,
    save_window: Option<SaveWindow>,
    leaving: Option<Leaving>,
    /// The person knows what will be lost.
    may_close: bool,
    is_about_open: bool,
    guide: Guide,
    is_guide_open: bool,
    /// The report of a fault that did not stop the app.
    crash: Option<PathBuf>,
    is_crash_test: bool,
    /// The name of the graphics card and its driver.
    graphics: String,
    speed: Option<SpeedTest>,
    /// The size of the 3D view on the screen, in dots.
    view_size: [f32; 2],
}

/// What the person asked for by pressing a button or a key.
#[derive(Default)]
struct Asked {
    open: bool,
    save: bool,
    undo: bool,
    redo: bool,
    change: Option<Command>,
    palette: Option<PaletteStep>,
    apply_preview: bool,
    save_test: Option<Peg>,
    choose_font: bool,
}

impl StowBench {
    pub fn new(context: &eframe::CreationContext<'_>, is_crash_test: bool) -> Result<Self, String> {
        let graphics = context
            .wgpu_render_state
            .as_ref()
            .ok_or(text::ERROR_START)?;
        viewport::install(graphics);
        let card = graphics.adapter.get_info();
        let graphics = format!(
            "{}, {}, driver {} {}",
            card.name, card.backend, card.driver, card.driver_info
        );
        crash::note_graphics(graphics.clone());

        let settings = Settings::load(context.storage);
        look::apply(&context.egui_ctx);
        context.egui_ctx.set_theme(settings.theme);
        Ok(Self {
            settings,
            tool: Tool::default(),
            resize: ResizeTool::default(),
            repair: RepairTool::default(),
            rebuild: RebuildTool::default(),
            simplify: SimplifyTool::default(),
            paint: PaintTool::default(),
            cut: CutTool::default(),
            split: SplitTool::default(),
            connect: ConnectTool::default(),
            fit: FitTool::load(context.storage),
            arrange: ArrangeTool::default(),
            edit: EditTool::default(),
            chosen_part: None,
            part_name: None,
            check: CheckPanel::default(),
            session: Session::default(),
            camera: Camera::fitting(1.0),
            save_window: None,
            leaving: None,
            may_close: false,
            is_about_open: false,
            guide: Guide::default(),
            is_guide_open: false,
            crash: None,
            is_crash_test,
            graphics,
            speed: None,
            view_size: [0.0; 2],
        })
    }

    pub fn test_speed(&mut self, context: &egui::Context, file: Option<PathBuf>) {
        self.speed = Some(SpeedTest::new(file, self.graphics.clone(), context));
    }

    /// Goes on with the speed test, if there is one.
    fn update_speed_test(&mut self, context: &egui::Context) {
        let Some(speed) = &mut self.speed else {
            return;
        };
        let model = self.session.model();
        let wanted = speed.update(&Now {
            is_opening: self.session.opening().is_some(),
            is_checking: model
                .is_some_and(|model| matches!(model.check_state(), CheckState::Running(_))),
            triangles: model.map(|model| model.model().triangle_count()),
            view: self.view_size,
        });
        if speed.is_running() {
            context.request_repaint();
        }
        self.camera.turn(Vec2::new(wanted.turn, 0.0));
        if let Some(file) = wanted.open {
            self.open(context, file);
        }
    }

    pub fn open(&mut self, context: &egui::Context, path: PathBuf) {
        let context = context.clone();
        self.session.open(path, move || context.request_repaint());
    }

    /// Opens the guide's example model, from a copy in the temporary folder.
    fn open_example(&mut self, context: &egui::Context) {
        let folder = std::env::temp_dir().join(text::APP_NAME);
        let path = folder.join("rocket.stl");
        let written =
            std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, EXAMPLE));
        if written.is_ok() {
            self.leave(context, Next::Open(path));
        }
    }

    fn choose_file(&mut self, context: &egui::Context, frame: &eframe::Frame) {
        let chosen = rfd::FileDialog::new()
            .add_filter(text::FILE_TYPES, &OPENS)
            .set_parent(frame)
            .pick_file();
        if let Some(path) = chosen {
            self.leave(context, Next::Open(path));
        }
    }

    /// Closes the app or opens another file, but asks first if that would lose
    /// changes.
    fn leave(&mut self, context: &egui::Context, next: Next) {
        if self.session.model().is_some_and(OpenModel::is_changed) {
            // Only one question at a time.
            self.save_window = None;
            self.is_about_open = false;
            self.leaving = Some(Leaving::new(next));
            context.request_repaint();
        } else {
            self.go(context, next);
        }
    }

    fn go(&mut self, context: &egui::Context, next: Next) {
        match next {
            Next::Open(path) => self.open(context, path),
            Next::Close => {
                self.may_close = true;
                context.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Goes on with closing or opening, if the person asked for that.
    fn update_leaving(&mut self, context: &egui::Context) {
        let (Some(mut leaving), Some(model)) = (self.leaving.take(), self.session.model()) else {
            return;
        };
        let now = leave::Now {
            is_changed: model.is_changed(),
            is_saving: self.session.saving().is_some(),
            is_choosing: self.save_window.is_some(),
        };
        match leaving.step(now) {
            Step::Go => self.go(context, leaving.next),
            Step::Stay => {}
            Step::Wait => self.leaving = Some(leaving),
            Step::Ask => match leaving.ask(context, &model.file_name) {
                leave::Answer::Undecided => self.leaving = Some(leaving),
                leave::Answer::Cancel => {}
                leave::Answer::Discard => self.go(context, leaving.next),
                leave::Answer::Save => {
                    self.save_window = Some(SaveWindow::new(model));
                    self.leaving = Some(leaving);
                    context.request_repaint();
                }
            },
        }
    }

    /// True if there is a model, and nothing else is being saved.
    fn can_save(&self) -> bool {
        self.session.model().is_some() && self.session.saving().is_none()
    }

    fn choose_where_to_save(
        &mut self,
        context: &egui::Context,
        frame: &eframe::Frame,
        format: Format,
        choices: Choices,
    ) {
        let Some(model) = self.session.model() else {
            return;
        };
        let extension = format.file_type().extension();
        let chosen = rfd::FileDialog::new()
            .add_filter(extension.to_uppercase(), &[extension])
            .set_directory(&model.folder)
            .set_file_name(text::copy_name(&model.file_name, extension))
            .set_parent(frame)
            .save_file();
        let Some(mut path) = chosen else {
            return;
        };
        // The dialog has asked before replacing a file with the chosen name,
        // but not if the name has to change here.
        let mut may_replace = true;
        let is_right = path
            .extension()
            .is_some_and(|found| found.eq_ignore_ascii_case(extension));
        if !is_right {
            path.as_mut_os_string().push(format!(".{extension}"));
            may_replace = false;
        }
        let context = context.clone();
        let keep = choices.only_shown.then(|| model.visible.clone());
        // The dialog only asked about the name chosen, not the names of the
        // plates.
        let may_replace = may_replace && !choices.by_plate;
        let by_plate = choices.by_plate;
        self.session
            .save_as(path, format, may_replace, keep, by_plate, move || {
                context.request_repaint();
            });
    }

    fn tools(&mut self, ui: &mut egui::Ui, asked: &mut Asked) {
        ui.add_space(10.0);
        let size = [ui.available_width(), 32.0];
        asked.open |= ui
            .add_sized(size, egui::Button::new(text::OPEN_BUTTON))
            .on_hover_text(text::OPEN_HINT)
            .clicked();
        ui.add_enabled_ui(self.can_save(), |ui| {
            asked.save |= ui
                .add_sized(size, egui::Button::new(text::SAVE_BUTTON))
                .on_hover_text(text::SAVE_HINT)
                .clicked();
        });
        let is_opening = self.session.opening().is_some();
        let model = self.session.model();
        let history = model.filter(|model| !is_opening && !model.is_busy());
        let history = history.map(|model| &model.history);
        ui.columns_const(|[left, right]| {
            for (ui, name, keys, change, pressed) in [
                (
                    left,
                    text::UNDO,
                    text::UNDO_HINT,
                    history.and_then(|history| history.can_undo()),
                    &mut asked.undo,
                ),
                (
                    right,
                    text::REDO,
                    text::REDO_HINT,
                    history.and_then(|history| history.can_redo()),
                    &mut asked.redo,
                ),
            ] {
                ui.add_enabled_ui(change.is_some(), |ui| {
                    let size = [ui.available_width(), 28.0];
                    let mut button = ui.add_sized(size, egui::Button::new(name));
                    if let Some(change) = change {
                        let change = text::change(change);
                        button = button.on_hover_text(format!("{name} {change} ({keys})"));
                    }
                    *pressed |= button.clicked();
                });
            }
        });
        ui.add_space(16.0);
        look::group_title(ui, text::TOOLS);
        ui.add_space(-2.0);
        // Rows close together, so the list reads as one block.
        ui.spacing_mut().item_spacing.y = 2.0;
        for (tool, name) in [
            (Tool::View, text::TOOL_VIEW),
            (Tool::Resize, text::TOOL_RESIZE),
            (Tool::Repair, text::TOOL_REPAIR),
            (Tool::Rebuild, text::TOOL_REBUILD),
            (Tool::Simplify, text::TOOL_SIMPLIFY),
            (Tool::Paint, text::TOOL_PAINT),
            (Tool::Edit, text::TOOL_EDIT),
            (Tool::Cut, text::TOOL_CUT),
            (Tool::Split, text::TOOL_SPLIT),
            (Tool::Connect, text::TOOL_CONNECT),
            (Tool::Fit, text::TOOL_FIT),
            (Tool::Arrange, text::TOOL_ARRANGE),
        ] {
            let width = ui.available_width();
            let chosen = self.tool == tool;
            let row = egui::Button::selectable(chosen, name)
                .min_size(egui::vec2(width, 32.0))
                .right_text("");
            if ui.add(row).clicked() {
                self.tool = tool;
            }
        }
        // At the bottom of the panel: two rows of buttons.
        ui.spacing_mut().item_spacing.y = 8.0;
        let below = 2.0 * 28.0 + ui.spacing().item_spacing.y + 12.0;
        ui.add_space((ui.available_height() - below).max(8.0));
        let size = egui::vec2(ui.available_width(), 28.0);
        let settings = egui::Button::new(text::SETTINGS).min_size(size);
        egui::containers::menu::MenuButton::from_button(settings).ui(ui, |ui| self.settings(ui));
        ui.columns_const(|[left, right]| {
            let size = [left.available_width(), 28.0];
            if left
                .add_sized(size, egui::Button::new(text::GUIDE))
                .on_hover_text(text::GUIDE_HINT)
                .clicked()
            {
                self.is_guide_open = !self.is_guide_open;
            }
            if right
                .add_sized(size, egui::Button::new(text::ABOUT))
                .clicked()
            {
                self.is_about_open = true;
            }
        });
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        let theme = &mut self.settings.theme;
        let themes = [
            (egui::ThemePreference::System, text::THEME_SYSTEM),
            (egui::ThemePreference::Light, text::THEME_LIGHT),
            (egui::ThemePreference::Dark, text::THEME_DARK),
        ];
        let before = *theme;
        let label = |name: &str| RichText::new(name).strong();
        ui.set_min_width(150.0);
        ui.label(label(text::THEME));
        // Rows rather than a drop-down list, which would close the menu.
        for (choice, name) in themes {
            ui.selectable_value(theme, choice, name);
        }
        if *theme != before {
            ui.ctx().set_theme(*theme);
        }
        ui.add_space(8.0);
        ui.label(label(text::UNIT));
        ui.horizontal(|ui| {
            for unit in [Unit::Millimetres, Unit::Inches] {
                ui.selectable_value(&mut self.settings.unit, unit, unit.symbol());
            }
        });
    }

    /// Changes the model, and everything that depends on it.
    fn edit(&mut self, context: &egui::Context, change: impl FnOnce(&mut OpenModel) -> bool) {
        // The model is about to make way for another one, so a change would be
        // lost.
        if !self.can_change() {
            return;
        }
        let Some(model) = self.session.model_mut() else {
            return;
        };
        let before = Before::of(model);
        if change(model) {
            self.follow_change(context, before);
        }
    }

    /// True if nothing else is about to replace the model.
    fn can_change(&self) -> bool {
        let model = self.session.model();
        self.session.opening().is_none() && model.is_none_or(|model| model.changing().is_none())
    }

    /// Brings the rest of the window up to date with a changed model.
    fn follow_change(&mut self, context: &egui::Context, before: Before) {
        let Some(model) = self.session.model_mut() else {
            return;
        };
        // Parts moved on their plates: the plates stay still on the screen.
        if self.tool == Tool::Arrange && before.has_plates && model.model().plates.is_some() {
            let middle = Vec3::from(model.bounds.center());
            self.camera
                .follow_middle(middle - before.middle, radius(model));
        } else {
            self.camera.rescale(radius(model));
        }
        let context = context.clone();
        model.start_check(move || context.request_repaint());
        self.resize.start_over();
    }

    /// Makes a slow change in the background.
    fn start_change(&mut self, context: &egui::Context, command: Command) {
        if self.can_change()
            && let Some(model) = self.session.model_mut()
        {
            let context = context.clone();
            model.start_change(command, move || context.request_repaint());
        }
    }

    /// Collects a change that was made in the background.
    fn update_change(&mut self, context: &egui::Context) {
        let model = self.session.model_mut();
        let before = model.as_deref().map(Before::of).unwrap_or_default();
        match model.and_then(OpenModel::update_change) {
            Some(Ok(())) => self.follow_change(context, before),
            Some(Err(explanation)) => self.session.show_problem(text::ERROR_CHANGE, explanation),
            None => {}
        }
    }

    fn details(&mut self, ui: &mut egui::Ui, asked: &mut Asked) {
        ui.add_space(10.0);
        let can_change = self.can_change();
        let is_opening = self.session.opening().is_some();
        let Some(model) = self.session.model_mut() else {
            look::heading(ui, text::MODEL);
            ui.label(text::NO_MODEL);
            return;
        };
        let unit = self.settings.unit;
        let size = model.bounds.size();
        let [width, depth, height] = size.map(|length| unit.number(length.into()));
        ui.add(egui::Label::new(RichText::new(&model.file_name).heading().strong()).truncate())
            .on_hover_text(&model.file_name);
        let triangles = model.model().triangle_count();
        let sizes = text::model_size(&width, &depth, &height, unit.symbol(), triangles);
        ui.label(RichText::new(sizes).weak())
            .on_hover_text(text::MODEL_SIZE_HINT);
        if model.model().triangle_count() > MOST_SMOOTH_TRIANGLES {
            ui.add_space(4.0);
            let color = ui.visuals().warn_fg_color;
            let warning = text::large_model(MOST_SMOOTH_TRIANGLES);
            ui.label(RichText::new(warning).color(color));
        }
        // The tool's settings come first, in a box of their own, above the
        // mesh check, because that gets longer when a loose piece is chosen in
        // Repair.
        if self.tool != Tool::View {
            ui.add_space(12.0);
            look::card(ui, |ui| {
                if self.tool == Tool::Repair {
                    let (check, camera) = (&mut self.check, &mut self.camera);
                    ui.add_enabled_ui(!is_opening, |ui| {
                        asked.change = self.repair.show(ui, model, check, camera, unit);
                    });
                }
                if self.tool == Tool::Rebuild {
                    ui.add_enabled_ui(!is_opening, |ui| {
                        asked.change = self.rebuild.show(ui, model, unit);
                    });
                }
                if self.tool == Tool::Simplify {
                    ui.add_enabled_ui(!is_opening, |ui| {
                        (asked.change, asked.apply_preview) = self.simplify.show(ui, model, unit);
                    });
                }
                if self.tool == Tool::Paint {
                    ui.add_enabled_ui(!is_opening, |ui| {
                        asked.palette = self.paint.show(ui, model, unit);
                    });
                }
                if self.tool == Tool::Cut {
                    ui.add_enabled_ui(!is_opening, |ui| match self.cut.show(ui, model, unit) {
                        Some(CutAsk::Cut(command)) => asked.change = Some(command),
                        Some(CutAsk::Repair) => self.tool = Tool::Repair,
                        None => {}
                    });
                }
                if self.tool == Tool::Connect {
                    ui.add_enabled_ui(!is_opening, |ui| match self.connect.show(ui, model, unit) {
                        Some(ConnectAsk::Connect(command)) => asked.change = Some(command),
                        Some(ConnectAsk::SaveTest(peg)) => asked.save_test = Some(peg),
                        None => {}
                    });
                }
                if self.tool == Tool::Fit {
                    let peg = *self.connect.peg();
                    ui.add_enabled_ui(!is_opening, |ui| {
                        match self.fit.show(ui, model, unit, &peg) {
                            Some(FitAsk::Fit(command)) => asked.change = Some(command),
                            Some(FitAsk::Repair) => self.tool = Tool::Repair,
                            None => {}
                        }
                    });
                }
                if self.tool == Tool::Edit {
                    ui.add_enabled_ui(!is_opening, |ui| match self.edit.show(ui, model, unit) {
                        Some(EditAsk::Change(command)) => asked.change = Some(command),
                        Some(EditAsk::ChooseFont) => asked.choose_font = true,
                        None => {}
                    });
                }
                if self.tool == Tool::Arrange {
                    ui.add_enabled_ui(!is_opening, |ui| {
                        match self.arrange.show(ui, model, unit, &mut self.fit) {
                            Some(ArrangeAsk::Change(command)) => asked.change = Some(command),
                            Some(ArrangeAsk::Fit) => self.tool = Tool::Fit,
                            None => {}
                        }
                    });
                }
                if self.tool == Tool::Split {
                    ui.add_enabled_ui(!is_opening, |ui| match self.split.show(ui, model, unit) {
                        Some(SplitAsk::Split(command)) => asked.change = Some(command),
                        Some(SplitAsk::Repair) => self.tool = Tool::Repair,
                        None => {}
                    });
                }
                if self.tool == Tool::Resize {
                    let now = Arc::clone(model.model());
                    let has_hidden = model.visible.contains(&false);
                    ui.add_enabled_ui(can_change, |ui| {
                        asked.change = self
                            .resize
                            .show(ui, size, unit, |change| change.run(&now).map(drop));
                    });
                    if has_hidden {
                        ui.label(RichText::new(text::RESIZE_HIDDEN).small());
                    }
                }
            });
        }
        section_line(ui);
        if self.check.show(ui, model, &mut self.camera) {
            let context = ui.ctx().clone();
            model.start_check(move || context.request_repaint());
        }
        for note in &model.notes {
            ui.add_space(4.0);
            ui.label(RichText::new(note).small().weak());
        }
        // The paint tool has a list of its own.
        if !model.model().palette.is_empty() && self.tool != Tool::Paint {
            section_line(ui);
            filament_list(ui, model);
        }
        if model.model().parts.len() > 1 {
            section_line(ui);
            if let Some(command) = part_list(ui, model, &mut self.chosen_part, &mut self.part_name)
            {
                asked.change = Some(command);
            }
        }
        ui.add_space(12.0);
    }

    /// Returns true if the person asked to choose a file.
    fn model_view(&mut self, ui: &mut egui::Ui, asked: &mut Asked) -> bool {
        let rect = ui.available_rect_before_wrap();
        let mut choose = false;
        self.view_size = (rect.size() * ui.ctx().pixels_per_point()).into();
        if let Some(model) = self.session.model() {
            // Some tools show another model than the one that is open. Then
            // the marks of the mesh check are not for it.
            let other = match self.tool {
                Tool::Rebuild => model
                    .rebuilt()
                    .filter(|rebuilt| rebuilt.shows_old)
                    .map(|rebuilt| &rebuilt.old_view),
                Tool::Simplify => model
                    .preview()
                    .filter(|preview| !preview.shows_old)
                    .map(|preview| &preview.view),
                _ => None,
            };
            let has_marks = other.is_none();
            // A preview of paint has the same shape.
            let other = match self.tool {
                Tool::Paint if self.paint.has_preview() => {
                    model.paint_preview().map(|preview| &preview.view)
                }
                _ => other,
            };
            let view = Arc::clone(other.unwrap_or(&model.view));
            let visible = model.visible.clone();
            let response = ui.allocate_rect(rect, Sense::click_and_drag());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Canvas, true, text::VIEW_LABEL)
            });
            let has_brush = self.has_brush();
            let is_painting = has_brush && self.use_brush(ui, &response);
            let is_dragging = match self.tool {
                Tool::Arrange => self.drag_parts(ui, &response, asked),
                Tool::Edit => self.place_text(ui, &response),
                _ => false,
            };
            self.move_camera(ui, &response, has_brush, is_painting || is_dragging);
            let has_preview = self.can_paint() && self.paint.has_preview();
            if has_preview {
                self.hover_edges(ui, &response);
            } else if let Some(model) = self.session.model_mut() {
                model.hide_paint();
            }
            if self.tool == Tool::Paint && !has_brush && !has_preview {
                self.paint_on_click(ui, &response, asked);
            }
            if self.tool == Tool::Split {
                self.split_on_click(ui, &response, asked);
            }
            if self.tool == Tool::Connect {
                self.connect_on_click(ui, &response);
            }
            // The brush or the preview can have changed it.
            let view = match self.session.model() {
                Some(model) if is_painting => Arc::clone(&model.view),
                Some(model) if has_preview => {
                    let preview = model.paint_preview().map(|preview| &preview.view);
                    Arc::clone(preview.unwrap_or(&model.view))
                }
                _ => view,
            };
            if rect.width() >= 1.0 && rect.height() >= 1.0 {
                let mark = self.check.mark().filter(|_| has_marks);
                let to_camera = self.camera.view();
                let to_screen = self.camera.projection(rect.width() / rect.height());
                ui.painter().add(viewport::picture(
                    rect, view, &visible, mark, to_camera, to_screen,
                ));
                if has_marks && let Some(model) = self.session.model() {
                    draw_plates(ui, rect, model, to_screen * to_camera);
                    self.check.draw(ui, rect, model, to_screen * to_camera);
                    if self.tool == Tool::Cut && model.changing().is_none() {
                        self.cut.draw(ui, rect, model, to_screen * to_camera);
                    }
                    if self.tool == Tool::Fit && model.changing().is_none() {
                        self.fit.draw(ui, rect, model, to_screen * to_camera);
                    }
                    if self.tool == Tool::Connect && model.changing().is_none() {
                        self.connect.draw(ui, rect, model, to_screen * to_camera);
                    }
                    if self.tool == Tool::Edit && model.changing().is_none() {
                        self.edit.draw(ui, rect, model, to_screen * to_camera);
                    }
                    if self.tool == Tool::Arrange && model.changing().is_none() {
                        self.arrange.draw(ui, rect, model, to_screen * to_camera);
                    }
                    if has_brush {
                        let seen = seen(&self.camera, rect, model);
                        let brush = self.paint.brush();
                        brush.draw(ui, &response, &seen, model, to_screen * to_camera);
                    }
                }
            }
            self.view_corner(ui, rect);
            if response.has_focus() {
                let stroke = ui.visuals().widgets.hovered.bg_stroke;
                ui.painter()
                    .rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
            }
        } else if self.session.opening().is_none() {
            ui.vertical_centered(|ui| {
                ui.add_space((rect.height() / 2.0 - 60.0).max(0.0));
                ui.label(RichText::new(text::EMPTY_TITLE).size(24.0));
                ui.label(text::EMPTY_BODY);
                ui.add_space(12.0);
                choose = ui.add(look::main_button(ui, text::OPEN_BUTTON)).clicked();
            });
        }

        if let Some((file, progress)) = self.session.opening() {
            let mut cancel = false;
            message(ui, "opening", rect, |ui| {
                ui.label(text::opening(file));
                cancel = progress_bar(ui, progress, text::CANCEL);
            });
            if cancel {
                self.session.cancel_opening();
            }
        }
        if let Some((file, progress)) = self.session.saving() {
            message(ui, "saving", rect, |ui| {
                ui.label(text::saving(file));
                if progress_bar(ui, progress, text::CANCEL) {
                    progress.cancel();
                }
            });
        }
        if let Some(file) = self.session.saved() {
            let mut dismiss = false;
            message(ui, "saved", rect, |ui| {
                ui.horizontal(|ui| {
                    ui.label(text::saved(file));
                    dismiss = ui.button(text::DISMISS).clicked();
                });
            });
            if dismiss {
                self.session.dismiss_saved();
            }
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
        if let Some(speed) = &self.speed {
            let mut dismiss = false;
            message(ui, "speed", rect, |ui| dismiss = speed.show(ui));
            if dismiss {
                self.speed = None;
            }
        }
        if let Some(report) = &self.crash {
            let mut dismiss = false;
            message(ui, "crash", rect, |ui| {
                ui.label(RichText::new(text::CRASH_TITLE).heading());
                ui.label(text::CRASH_STAYS);
                ui.label(text::crash_report(report));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button(text::CRASH_FOLDER).clicked()
                        && let Some(folder) = report.parent()
                    {
                        about::show_folder(folder);
                    }
                    dismiss = ui.button(text::DISMISS).clicked();
                });
            });
            if dismiss {
                self.crash = None;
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

    /// The button that fits the model to the window, in a corner of the 3D
    /// view, and a line on how to move around, with every key on hover.
    fn view_corner(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let margin = 12.0;
        let size = egui::vec2(120.0, 28.0);
        let place = egui::Rect::from_min_size(
            rect.right_bottom() - size - egui::vec2(margin, margin),
            size,
        );
        let fit = ui
            .put(place, egui::Button::new(text::FIT_BUTTON))
            .on_hover_text(text::FIT_HINT);
        if fit.clicked() {
            self.camera.reset();
        }
        let has_brush = self.tool == Tool::Paint && self.paint.has_brush();
        let (tip, controls): (&str, &[(&str, &str)]) = if has_brush {
            (text::BRUSH_VIEW_TIP, &text::BRUSH_CONTROLS)
        } else {
            (text::VIEW_TIP, &text::CONTROLS)
        };
        let width = (rect.width() - size.x - 3.0 * margin).max(0.0);
        let line = egui::Rect::from_min_size(
            egui::pos2(rect.left() + margin, place.top()),
            egui::vec2(width, size.y),
        );
        let label = egui::Label::new(RichText::new(tip).small().weak())
            .truncate()
            .sense(Sense::hover());
        ui.put(line, label)
            .on_hover_ui(|ui| pairs(ui, "controls", controls));
    }

    /// Fills the area that was clicked.
    fn paint_on_click(&self, ui: &egui::Ui, response: &egui::Response, asked: &mut Asked) {
        let Some(model) = self.session.model() else {
            return;
        };
        if model.model().palette.is_empty() {
            return;
        }
        if response.hovered() && !response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let Some(spot) = response.interact_pointer_pos() else {
            return;
        };
        if !response.clicked_by(PointerButton::Primary) || !self.can_change() {
            return;
        }
        let seen = seen(&self.camera, response.rect, model);
        let (start, direction) = seen.line_through(spot);
        let visible = &model.visible;
        let model_now = model.model();
        let target = model_now.first_hit(start.into(), direction.into(), visible);
        if let Some(target) = target {
            asked.change = self.paint.click(model_now, target);
        }
    }

    /// Splits off the color area that was clicked.
    fn split_on_click(&self, ui: &egui::Ui, response: &egui::Response, asked: &mut Asked) {
        let Some(model) = self.session.model() else {
            return;
        };
        if model.model().palette.is_empty() || model.changing().is_some() {
            return;
        }
        if response.hovered() && !response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let Some(spot) = response.interact_pointer_pos() else {
            return;
        };
        if !response.clicked_by(PointerButton::Primary) || !self.can_change() {
            return;
        }
        let seen = seen(&self.camera, response.rect, model);
        let (start, direction) = seen.line_through(spot);
        let model_now = model.model();
        let target = model_now.first_hit(start.into(), direction.into(), &model.visible);
        if let Some(target) = target
            && is_painted(&model_now.parts[target.part])
        {
            asked.change = Some(self.split.click(target));
        }
    }

    /// Moves parts on their plates with the mouse. Returns true while a part
    /// is being dragged.
    fn drag_parts(&mut self, ui: &egui::Ui, response: &egui::Response, asked: &mut Asked) -> bool {
        let Some(model) = self.session.model() else {
            return false;
        };
        let seen = seen(&self.camera, response.rect, model);
        let (is_dragging, command) = self.arrange.use_mouse(ui, response, &seen, model);
        if command.is_some() && self.can_change() {
            asked.change = command;
        }
        is_dragging
    }

    /// Places text where a face is clicked, and drags it along the face.
    /// Returns true while it is being dragged.
    fn place_text(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        let Some(model) = self.session.model() else {
            return false;
        };
        let seen = seen(&self.camera, response.rect, model);
        self.edit.use_mouse(ui, response, &seen, model)
    }

    /// Adds a font from a file that the person chooses.
    fn choose_font(&mut self, frame: &eframe::Frame) {
        let mut dialog = rfd::FileDialog::new()
            .add_filter(text::EDIT_FONT_FILES, &["ttf", "otf", "ttc", "otc"])
            .set_parent(frame);
        // Windows keeps its fonts here.
        let windows_fonts = std::path::Path::new("C:\\Windows\\Fonts");
        if windows_fonts.is_dir() {
            dialog = dialog.set_directory(windows_fonts);
        }
        if let Some(path) = dialog.pick_file() {
            self.edit.add_font(&path);
        }
    }

    /// Places or takes away a connector where the face was clicked.
    fn connect_on_click(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let Some(model) = self.session.model() else {
            return;
        };
        if model.changing().is_some() || !self.connect.takes_clicks() {
            return;
        }
        if response.hovered() && !response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let Some(spot) = response.interact_pointer_pos() else {
            return;
        };
        if !response.clicked_by(PointerButton::Primary) {
            return;
        }
        let seen = seen(&self.camera, response.rect, model);
        let (start, direction) = seen.line_through(spot);
        let model_now = Arc::clone(model.model());
        let target = model_now.first_hit(start.into(), direction.into(), &model.visible);
        if let Some(target) = target {
            self.connect.click(&model_now, target);
        }
    }

    /// Saves a clearance test piece where the person chooses.
    fn save_clearance_test(&mut self, frame: &eframe::Frame, peg: Peg) {
        let folder = self.session.model().map(|model| model.folder.clone());
        let mut dialog = rfd::FileDialog::new()
            .add_filter("3MF", &["3mf"])
            .set_file_name(text::CLEARANCE_TEST_FILE)
            .set_parent(frame);
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        let Some(mut path) = dialog.save_file() else {
            return;
        };
        let is_right = path
            .extension()
            .is_some_and(|found| found.eq_ignore_ascii_case("3mf"));
        if !is_right {
            path.as_mut_os_string().push(".3mf");
        }
        let test = clearance_test(&peg, &TEST_CLEARANCES);
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.connect.test_saved = Some(
            save_copy(&test, &path, Format::ThreeMf(None), true)
                .map(|()| name)
                .map_err(|error| error.to_string()),
        );
    }

    /// True if the paint tool can change the model now.
    fn can_paint(&self) -> bool {
        let has_colors = |model: &OpenModel| !model.model().palette.is_empty();
        self.tool == Tool::Paint
            && self.can_change()
            && self.session.model().is_some_and(has_colors)
    }

    /// True if dragging on the model paints.
    fn has_brush(&self) -> bool {
        self.can_paint() && self.paint.has_brush()
    }

    fn hover_edges(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let Some(model) = self.session.model_mut() else {
            return;
        };
        let seen = seen(&self.camera, response.rect, model);
        self.paint.hover_edges(ui, response, &seen, model);
    }

    /// Returns true if the mouse is painting.
    fn use_brush(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        let Some(model) = self.session.model_mut() else {
            return false;
        };
        let seen = seen(&self.camera, response.rect, model);
        self.paint.use_brush(ui, response, &seen, model)
    }

    fn move_camera(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        has_brush: bool,
        is_painting: bool,
    ) {
        if response.clicked() || response.drag_started() {
            response.request_focus();
        }
        let height = response.rect.height().max(1.0);
        let drag = response.drag_delta();
        let drag = Vec2::new(drag.x, drag.y);
        let shift = ui.input(|input| input.modifiers.shift);
        // With a brush, the left button may have no room beside the model.
        let turns = response.dragged_by(PointerButton::Primary)
            || (has_brush && response.dragged_by(PointerButton::Secondary));
        if is_painting {
            // The mouse is busy.
        } else if turns && !shift {
            // Dragging the full height of the view is half a turn.
            self.camera.turn(drag / height * std::f32::consts::PI);
        } else if response.dragged() {
            self.camera.pan(drag / height);
        }
        if response.hovered() {
            let (scroll, pinch) =
                ui.input(|input| (input.smooth_scroll_delta(), input.zoom_delta()));
            // With Shift, the wheel counts as scrolling to the side.
            if has_brush && shift {
                self.paint.brush().resize(scroll.x + scroll.y);
            }
            let scroll = if shift { 0.0 } else { scroll.y };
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
        if let Some(report) = crash::take_latest() {
            self.crash = Some(report);
        }
        if self.is_crash_test && self.session.opening().is_none() {
            // The name stands for anything that must not be in the report.
            let name = self.session.model().map(|model| &model.file_name);
            panic!("this is a test, with {name:?} open");
        }
        if self.session.update()
            && let Some(model) = self.session.model_mut()
        {
            let repaint = context.clone();
            model.start_check(move || repaint.request_repaint());
            self.camera = Camera::fitting(radius(model));
            self.resize.start_over();
            self.paint.forget_model();
            self.arrange.forget_model();
            let title = text::window_title(&model.file_name);
            context.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }

        self.update_change(&context);
        self.update_speed_test(&context);

        // One model is open at a time, so only the first file is used.
        let dropped = ui.input(|input| Some(input.raw.dropped_files.first()?.path().to_owned()));
        if let Some(path) = dropped {
            self.leave(&context, Next::Open(path));
        }
        let wants_to_close = ui.input(|input| input.viewport().close_requested());
        if wants_to_close && !self.may_close {
            let is_changed = self.session.model().is_some_and(OpenModel::is_changed);
            if is_changed {
                context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.leave(&context, Next::Close);
            }
        }

        let mut asked = Asked {
            open: ui.input_mut(|input| input.consume_shortcut(&OPEN_SHORTCUT)),
            save: ui.input_mut(|input| input.consume_shortcut(&SAVE_SHORTCUT)),
            ..Default::default()
        };
        // A text box has its own use for these keys, and its own undo.
        let is_typing = context.text_edit_focused();
        if !is_typing && self.save_window.is_none() {
            // Redo first, because undo would also accept its keys.
            asked.redo = ui.input_mut(|input| {
                REDO_SHORTCUTS
                    .iter()
                    .any(|shortcut| input.consume_shortcut(shortcut))
            });
            asked.undo = ui.input_mut(|input| input.consume_shortcut(&UNDO_SHORTCUT));
        }
        if !is_typing && ui.input(|input| input.key_pressed(Key::Home)) {
            self.camera.reset();
        }

        egui::Panel::left("tools")
            .resizable(false)
            .exact_size(176.0)
            .show(ui, |ui| self.tools(ui, &mut asked));
        egui::Panel::right("details")
            .default_size(280.0)
            .size_range(240.0..=420.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.details(ui, &mut asked));
            });
        egui::CentralPanel::no_frame().show(ui, |ui| {
            look::view_background(ui, ui.max_rect());
            asked.open |= self.model_view(ui, &mut asked);
        });

        if asked.undo {
            self.edit(&context, OpenModel::undo);
        } else if asked.redo {
            self.edit(&context, OpenModel::redo);
        } else if asked.apply_preview {
            self.edit(&context, OpenModel::apply_preview);
        } else if let Some((change, step)) = asked.palette {
            self.edit(&context, |model| model.change_palette(change, step));
        } else if let Some(change) = asked.change {
            match change {
                // This is quick, and the panel has checked that it will work.
                Command::Resize(_) | Command::Rename { .. } => {
                    self.edit(&context, |model| model.apply(change).is_ok());
                }
                _ => self.start_change(&context, change),
            }
        }

        if self.is_about_open {
            self.is_about_open = about::show(&context);
        }
        if context.input_mut(|input| input.consume_key(Modifiers::NONE, Key::F1)) {
            self.is_guide_open = !self.is_guide_open;
        }
        if self.is_guide_open {
            let mut is_open = true;
            let ask = self.guide.show(&context, &mut is_open);
            self.is_guide_open = is_open;
            if let Some(GuideAsk::OpenExample) = ask {
                self.open_example(&context);
            }
        }

        if let Some(mut window) = self.save_window.take()
            && let Some(model) = self.session.model()
        {
            match window.show(&context, model) {
                Answer::Undecided => self.save_window = Some(window),
                Answer::Cancel => {}
                Answer::Save(format, choices) => {
                    self.choose_where_to_save(&context, frame, format, choices);
                }
            }
        } else if let Some(peg) = asked.save_test {
            self.save_clearance_test(frame, peg);
        } else if asked.choose_font {
            self.choose_font(frame);
        } else if asked.save && self.can_save() {
            self.save_window = self.session.model().map(SaveWindow::new);
            context.request_repaint();
        } else if asked.open {
            self.choose_file(&context, frame);
        }
        self.update_leaving(&context);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.settings.save(storage);
        self.fit.save(storage);
    }

    /// Only the choices in [`Settings`] are worth keeping.
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn on_exit(&mut self) {
        self.session.finish_saving();
    }
}

fn seen<'a>(camera: &'a Camera, rect: egui::Rect, model: &OpenModel) -> Seen<'a> {
    Seen {
        camera,
        rect,
        middle: model.bounds.center().map(f64::from).into(),
    }
}

/// What the view needs to know about a model before it changes.
#[derive(Clone, Copy, Default)]
struct Before {
    middle: Vec3,
    has_plates: bool,
}

impl Before {
    fn of(model: &OpenModel) -> Self {
        Self {
            middle: Vec3::from(model.bounds.center()),
            has_plates: model.model().plates.is_some(),
        }
    }
}

/// Half the length of the longest diagonal.
fn radius(model: &OpenModel) -> f32 {
    Vec3::from(model.bounds.size()).length() / 2.0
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
    let palette = &model.model().palette;
    section(ui, text::FILAMENTS, palette.len(), |ui| {
        long_list(ui, "filaments", palette.len(), |ui, index| {
            let filament = &palette[index];
            ui.horizontal(|ui| {
                swatch(ui, filament.color);
                let name = text::filament(index + 1, filament.name.as_deref());
                ui.label(&name).on_hover_text(&name);
            });
        });
    });
}

/// A thin line between the parts of the panel.
fn section_line(ui: &mut egui::Ui) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(4.0);
}

/// A part of the panel that opens with a click on its title, with a count
/// beside the title. It starts closed, to keep the panel short.
fn section<R>(
    ui: &mut egui::Ui,
    title: &str,
    count: usize,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let header = RichText::new(format!("{title}  {}", text::count(count)))
        .strong()
        .size(14.5);
    egui::CollapsingHeader::new(header)
        .id_salt(title)
        .default_open(false)
        .show(ui, contents)
        .body_returned
}

/// A list that scrolls when it is long. Only the rows that can be seen are
/// drawn, so it stays fast.
pub fn long_list(
    ui: &mut egui::Ui,
    id: &str,
    count: usize,
    mut row: impl FnMut(&mut egui::Ui, usize),
) {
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

/// Shows how far a job is. Returns true if the person wants to stop it.
pub fn progress_bar(ui: &mut egui::Ui, progress: &Progress, stop: &str) -> bool {
    // Often enough to look smooth.
    ui.ctx().request_repaint_after(Duration::from_millis(50));
    ui.horizontal(|ui| {
        let height = ui.spacing().interact_size.y;
        ui.add(
            egui::ProgressBar::new(progress.share())
                .desired_width(150.0)
                .desired_height(height)
                .show_percentage(),
        );
        ui.button(stop).clicked()
    })
    .inner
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

/// Every part, with a box to show or hide it. A click on a name lets the
/// person change it. Returns the change.
fn part_list(
    ui: &mut egui::Ui,
    model: &mut OpenModel,
    chosen_part: &mut Option<usize>,
    part_name: &mut Option<String>,
) -> Option<Command> {
    let count = model.model().parts.len();
    section(ui, text::PARTS, count, |ui| {
        part_rows(ui, model, chosen_part, part_name)
    })
    .flatten()
}

/// The rows of the list of parts, with a box for a new name under them.
fn part_rows(
    ui: &mut egui::Ui,
    model: &mut OpenModel,
    chosen_part: &mut Option<usize>,
    part_name: &mut Option<String>,
) -> Option<Command> {
    ui.horizontal(|ui| {
        if ui.button(text::SHOW_ALL).clicked() {
            model.visible.fill(true);
        }
        if ui.button(text::HIDE_ALL).clicked() {
            model.visible.fill(false);
        }
    });
    let count = model.model().parts.len();
    let chosen = chosen_part.filter(|&index| index < count);
    let mut choose = None;
    long_list(ui, "parts", count, |ui, index| {
        ui.horizontal(|ui| {
            ui.checkbox(&mut model.visible[index], "")
                .on_hover_text(text::PART_SHOW);
            let name = &model.history.model().parts[index].name;
            let shown = if name.is_empty() { text::NO_NAME } else { name };
            let row = ui.selectable_label(chosen == Some(index), shown);
            if row.on_hover_text(text::PART_RENAME_HINT).clicked() {
                choose = Some(index);
            }
        });
    });
    if let Some(index) = choose {
        *chosen_part = (chosen != Some(index)).then_some(index);
        *part_name = None;
    }
    let is_new = choose.is_some();
    let index = chosen_part.filter(|&index| index < count)?;
    let own = &model.model().parts[index].name;
    let mut name = part_name.take().unwrap_or_else(|| own.clone());
    let mut change = None;
    ui.horizontal(|ui| {
        let label = ui.label(text::PAINT_NAME);
        let field = egui::TextEdit::singleline(&mut name).desired_width(150.0);
        let field = ui.add(field).labelled_by(label.id);
        if is_new {
            field.request_focus();
        }
        if field.lost_focus() || ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            if name.trim() != own.as_str() && !name.trim().is_empty() {
                change = Some(Command::Rename {
                    part: index,
                    name: name.trim().to_owned(),
                });
            }
        } else if field.has_focus() || name != *own {
            *part_name = Some(name);
        }
    });
    change
}
