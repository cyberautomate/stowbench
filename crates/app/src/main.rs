//! StowBench: tools for people with 3D printers.

// Without this, Windows opens a console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod camera;
mod check_panel;
mod resize;
mod save_window;
mod session;
mod settings;
mod text;
mod viewport;

use std::path::PathBuf;

use eframe::egui;

fn main() -> eframe::Result {
    let file = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(text::APP_NAME)
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([640.0, 400.0]),
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: viewport::DEPTH_BITS,
        multisampling: viewport::SAMPLES,
        ..Default::default()
    };
    let result = eframe::run_native(
        text::APP_NAME,
        options,
        Box::new(|context| Ok(Box::new(app::StowBench::new(context, file)?))),
    );
    if let Err(error) = &result {
        // There may be no console, so an error would otherwise go unseen.
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(text::APP_NAME)
            .set_description(format!("{}\n\n{error}", text::ERROR_START))
            .show();
    }
    result
}
