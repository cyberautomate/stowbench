//! StowBench: tools for people with 3D printers.

// Without this, Windows opens a console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod app;
mod arrange;
mod brush;
mod camera;
mod check_panel;
mod connect;
mod crash;
mod cut;
mod edit;
mod fit;
mod guide;
mod leave;
mod look;
mod paint;
mod rebuild;
mod repair;
mod resize;
mod save_window;
mod session;
mod settings;
mod simplify;
mod speed;
mod split;
mod text;
mod viewport;

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;

use eframe::egui;

fn main() -> eframe::Result {
    crash::install();
    let mut arguments = std::env::args_os().skip(1).peekable();
    // Lets anyone see what a crash report has in it.
    let is_crash_test = arguments.next_if(|a| a == "--crash-test").is_some();
    let is_speed_test = arguments.next_if(|a| a == speed::ARGUMENT).is_some();
    let file = arguments.next().map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(text::APP_NAME)
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([640.0, 400.0]),
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: viewport::DEPTH_BITS,
        multisampling: viewport::SAMPLES,
        wgpu_options: viewport::graphics_options(is_speed_test),
        ..Default::default()
    };
    let run = || {
        eframe::run_native(
            text::APP_NAME,
            options,
            Box::new(move |context| {
                let mut app = app::StowBench::new(context, is_crash_test)?;
                if is_speed_test {
                    app.test_speed(&context.egui_ctx, file);
                } else if let Some(file) = file {
                    app.open(&context.egui_ctx, file);
                }
                Ok(Box::new(app))
            }),
        )
    };
    let result = catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|fault| {
        let report = crash::take_latest().map_or_else(
            || text::CRASH_NO_REPORT.to_owned(),
            |path| text::crash_report(&path),
        );
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(text::APP_NAME)
            .set_description(format!("{}\n\n{report}", text::CRASH_CLOSED))
            .show();
        resume_unwind(fault)
    });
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
