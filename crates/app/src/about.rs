//! The About window, and everything that opens another program.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use eframe::egui;

use crate::look;
use crate::{speed, text};

/// The list of the libraries' licenses, made for a release. See
/// `docs/release.md`.
const LICENSES: &str = "licenses.html";

/// Returns false if the person closed the window.
pub fn show(context: &egui::Context) -> bool {
    let mut is_open = true;
    let window = egui::Modal::new(egui::Id::unique("about")).show(context, |ui| {
        ui.set_width(400.0);
        look::heading(ui, text::version());
        ui.add_space(8.0);
        ui.label(text::ABOUT_LICENSE);
        ui.add_space(4.0);
        ui.label(text::ABOUT_OFFLINE);
        ui.add_space(8.0);
        if ui
            .button(text::ABOUT_PROJECT)
            .on_hover_text(text::opens_in_browser(env!("CARGO_PKG_REPOSITORY")))
            .clicked()
        {
            open(OsStr::new(env!("CARGO_PKG_REPOSITORY")));
        }
        // Next to the app in a release. A build from source has none.
        let licenses = std::env::current_exe()
            .ok()
            .and_then(|app| Some(app.parent()?.join(LICENSES)))
            .filter(|file| file.exists());
        if let Some(file) = licenses
            && ui
                .button(text::ABOUT_LICENSES)
                .on_hover_text(text::opens_in_browser(&file.display().to_string()))
                .clicked()
        {
            open(file.as_os_str());
        }
        let folder = eframe::storage_dir(text::APP_NAME).filter(|folder| folder.exists());
        if let Some(folder) = folder
            && ui
                .button(text::ABOUT_FOLDER)
                .on_hover_text(folder.display().to_string())
                .clicked()
        {
            show_folder(&folder);
        }
        if ui
            .button(text::SPEED_BUTTON)
            .on_hover_text(text::SPEED_HINT)
            .clicked()
            && let Ok(app) = std::env::current_exe()
        {
            // In a window of its own, so the open model stays as it is.
            let _ = Command::new(app).arg(speed::ARGUMENT).spawn();
        }
        ui.add_space(12.0);
        if ui.button(text::DISMISS).clicked() {
            is_open = false;
        }
    });
    is_open && !window.should_close()
}

pub fn show_folder(folder: &Path) {
    open(folder.as_os_str());
}

/// Hands an address or a folder to the system, which opens it in the browser or
/// file manager. Only call this for something the person clicked.
fn open(target: &OsStr) {
    let opener = if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    // There is nothing useful to do if it fails.
    let _ = Command::new(opener).arg(target).spawn();
}
