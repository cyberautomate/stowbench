//! How the app looks: its colors, shapes and spacing, in a light and a dark
//! version, and a few pieces that the panels share.
//!
//! The surfaces and text are greys, so the colors of the model stand out.
//! Buttons have a raised background, an edge and brighter text than the labels
//! around them, so they stand apart from plain text. The main action of each
//! tool is filled with one warm accent, which also marks the chosen tool.
//! The rules follow the unslop and impeccable design guides.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke, TextStyle, Theme,
    Vec2,
};

/// Rounded corners of buttons, rows and fields.
const ROUND: u8 = 8;
/// Rounded corners of the box around a tool's settings.
const CARD_ROUND: u8 = 12;

/// The font, Inter, in two weights. Its license is in `fonts/OFL.txt`.
const FONT: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");
const FONT_MEDIUM: &[u8] = include_bytes!("../fonts/Inter-Medium.ttf");
/// The name of the heavier weight, for headings.
const MEDIUM: &str = "medium";

/// The colors of one version of the look. The surfaces and text are greys,
/// so the model's own colors stand out. One warm accent, like the brass of a
/// printer's build plate, marks the main action of a tool and what is chosen.
struct Colors {
    /// The panels on either side.
    panel: Color32,
    /// Behind the model, at the top and at the bottom.
    view_top: Color32,
    view: Color32,
    /// The box around a tool's settings, menus and windows.
    card: Color32,
    /// Buttons, and the chosen row.
    raised: Color32,
    /// A button under the pointer, and one being pressed.
    hover: Color32,
    pressed: Color32,
    /// Lines between things, and the edge of a box.
    line: Color32,
    /// The edge of a button, stronger, so a button stands apart from text.
    edge: Color32,
    hover_edge: Color32,
    /// Text on buttons, headings and values.
    text: Color32,
    /// Labels and explanations.
    secondary: Color32,
    /// Number boxes, check boxes and sliders.
    field: Color32,
    /// The main action of a tool, and the text on it.
    accent: Color32,
    on_accent: Color32,
    /// The text of the chosen row.
    chosen_text: Color32,
    good: Color32,
    warn: Color32,
    /// Something that is wrong, such as parts that overlap.
    bad: Color32,
}

const DARK: Colors = Colors {
    panel: Color32::from_rgb(20, 20, 21),
    view_top: Color32::from_rgb(38, 38, 41),
    view: Color32::from_rgb(17, 17, 18),
    card: Color32::from_rgb(27, 27, 29),
    raised: Color32::from_rgb(40, 40, 43),
    hover: Color32::from_rgb(50, 50, 54),
    pressed: Color32::from_rgb(58, 58, 63),
    line: Color32::from_rgb(38, 38, 40),
    edge: Color32::from_rgb(64, 64, 68),
    hover_edge: Color32::from_rgb(96, 96, 102),
    text: Color32::from_rgb(237, 237, 237),
    secondary: Color32::from_rgb(161, 161, 166),
    field: Color32::from_rgb(14, 14, 15),
    accent: Color32::from_rgb(232, 168, 72),
    on_accent: Color32::from_rgb(28, 20, 8),
    chosen_text: Color32::from_rgb(244, 196, 120),
    good: Color32::from_rgb(76, 195, 138),
    warn: Color32::from_rgb(240, 150, 70),
    bad: Color32::from_rgb(240, 96, 88),
};

const LIGHT: Colors = Colors {
    panel: Color32::from_rgb(250, 250, 250),
    view_top: Color32::from_rgb(244, 244, 245),
    view: Color32::from_rgb(212, 212, 216),
    card: Color32::from_rgb(255, 255, 255),
    raised: Color32::from_rgb(255, 255, 255),
    hover: Color32::from_rgb(244, 244, 245),
    pressed: Color32::from_rgb(232, 232, 234),
    line: Color32::from_rgb(232, 232, 234),
    edge: Color32::from_rgb(208, 208, 212),
    hover_edge: Color32::from_rgb(150, 150, 156),
    text: Color32::from_rgb(23, 23, 23),
    secondary: Color32::from_rgb(82, 82, 82),
    field: Color32::from_rgb(255, 255, 255),
    accent: Color32::from_rgb(232, 160, 56),
    on_accent: Color32::from_rgb(28, 20, 8),
    chosen_text: Color32::from_rgb(130, 78, 6),
    good: Color32::from_rgb(22, 140, 74),
    warn: Color32::from_rgb(190, 96, 0),
    bad: Color32::from_rgb(196, 40, 36),
};

/// Sets the font, and the look for both themes.
pub fn apply(context: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("inter".into(), egui::FontData::from_static(FONT).into());
    fonts.font_data.insert(
        MEDIUM.into(),
        egui::FontData::from_static(FONT_MEDIUM).into(),
    );
    // The fonts that come with egui stay behind Inter, for signs it lacks.
    let usual = fonts.families[&FontFamily::Proportional].clone();
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "inter".into());
    let mut medium = vec![MEDIUM.to_owned()];
    medium.extend(usual);
    fonts
        .families
        .insert(FontFamily::Name(MEDIUM.into()), medium);
    context.set_fonts(fonts);
    for (theme, colors) in [(Theme::Dark, &DARK), (Theme::Light, &LIGHT)] {
        context.style_mut_of(theme, |style| set(style, colors));
    }
}

fn set(style: &mut egui::Style, colors: &Colors) {
    let medium = FontFamily::Name(MEDIUM.into());
    let text_styles = [
        (
            TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(13.5, FontFamily::Proportional),
        ),
        (TextStyle::Heading, FontId::new(15.5, medium)),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
    ];
    style.text_styles = text_styles.into_iter().collect();

    let spacing = &mut style.spacing;
    spacing.item_spacing = Vec2::new(8.0, 8.0);
    spacing.button_padding = Vec2::new(12.0, 6.0);
    spacing.interact_size = Vec2::new(40.0, 28.0);
    spacing.window_margin = Margin::same(16);
    spacing.menu_margin = Margin::same(8);
    spacing.indent = 16.0;

    let visuals = &mut style.visuals;
    let round = CornerRadius::same(ROUND);
    visuals.panel_fill = colors.panel;
    visuals.window_fill = colors.card;
    visuals.window_stroke = Stroke::new(1.0, colors.edge);
    visuals.window_corner_radius = CornerRadius::same(CARD_ROUND);
    visuals.menu_corner_radius = CornerRadius::same(CARD_ROUND);
    visuals.extreme_bg_color = colors.view;
    visuals.text_edit_bg_color = Some(colors.field);
    visuals.faint_bg_color = colors.card;
    visuals.hyperlink_color = colors.chosen_text;
    visuals.warn_fg_color = colors.warn;
    visuals.error_fg_color = colors.bad;
    visuals.selection.bg_fill = colors.raised;
    visuals.selection.stroke = Stroke::new(1.0, colors.chosen_text);
    visuals.indent_has_left_vline = false;
    visuals.window_shadow.color = Color32::from_black_alpha(48);
    visuals.popup_shadow.color = Color32::from_black_alpha(40);

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = colors.panel;
    widgets.noninteractive.weak_bg_fill = colors.panel;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors.line);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, colors.secondary);
    widgets.noninteractive.corner_radius = round;

    widgets.inactive.bg_fill = colors.field;
    widgets.inactive.weak_bg_fill = colors.raised;
    widgets.inactive.bg_stroke = Stroke::new(1.0, colors.edge);
    widgets.inactive.fg_stroke = Stroke::new(1.0, colors.text);
    widgets.inactive.corner_radius = round;

    for state in [&mut widgets.hovered, &mut widgets.open] {
        state.bg_fill = colors.hover;
        state.weak_bg_fill = colors.hover;
        state.bg_stroke = Stroke::new(1.0, colors.hover_edge);
        state.fg_stroke = Stroke::new(1.5, colors.text);
        state.corner_radius = round;
        state.expansion = 0.0;
    }
    widgets.active.bg_fill = colors.pressed;
    widgets.active.weak_bg_fill = colors.pressed;
    widgets.active.bg_stroke = Stroke::new(1.0, colors.hover_edge);
    widgets.active.fg_stroke = Stroke::new(2.0, colors.text);
    widgets.active.corner_radius = round;
    widgets.active.expansion = 0.0;
}

fn colors(ui: &egui::Ui) -> &'static Colors {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

/// The main action of a tool: a button filled with the accent color.
pub fn main_button(ui: &egui::Ui, name: &str) -> egui::Button<'static> {
    let colors = colors(ui);
    egui::Button::new(RichText::new(name).color(colors.on_accent))
        .fill(colors.accent)
        .stroke(Stroke::NONE)
}

/// The brass of the accent, for lines drawn over the model such as the
/// outlines of print plates.
pub fn accent(ui: &egui::Ui) -> Color32 {
    colors(ui).accent
}

/// A green word for something that is fine.
pub fn good(ui: &egui::Ui) -> Color32 {
    colors(ui).good
}

/// The title of a panel or window, in the main text color.
pub fn heading(ui: &mut egui::Ui, title: impl Into<String>) -> egui::Response {
    let color = colors(ui).text;
    ui.label(RichText::new(title).heading().color(color))
}

/// A small heading over a group of things, such as the list of tools.
pub fn group_title(ui: &mut egui::Ui, name: &str) {
    ui.label(RichText::new(name).small().weak());
}

/// A box around a tool's settings, so they stand apart from the rest.
pub fn card<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let colors = colors(ui);
    egui::Frame::new()
        .fill(colors.card)
        .stroke(Stroke::new(1.0, colors.line))
        .corner_radius(CornerRadius::same(CARD_ROUND))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui)
        })
        .inner
}

/// Fills the space behind the model, lighter at the top.
pub fn view_background(ui: &egui::Ui, rect: egui::Rect) {
    let colors = colors(ui);
    let mut mesh = egui::Mesh::default();
    for (corner, color) in [
        (rect.left_top(), colors.view_top),
        (rect.right_top(), colors.view_top),
        (rect.right_bottom(), colors.view),
        (rect.left_bottom(), colors.view),
    ] {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
}
