//! Every word the app shows, apart from errors that come from the engine.
//!
//! Keeping them together makes them easy to review, and to translate later.

use stowbench_engine::Command;

pub const APP_NAME: &str = "StowBench";

pub const TOOLS: &str = "Tools";
pub const TOOL_VIEW: &str = "View";
pub const TOOL_RESIZE: &str = "Resize";

pub const UNDO: &str = "Undo";
pub const UNDO_HINT: &str = "Ctrl+Z";
pub const REDO: &str = "Redo";
pub const REDO_HINT: &str = "Ctrl+Y";

pub const UNIT: &str = "Unit";
pub const THEME: &str = "Theme";
pub const THEME_SYSTEM: &str = "Match Windows";
pub const THEME_LIGHT: &str = "Light";
pub const THEME_DARK: &str = "Dark";

pub const IN_PROPORTION: &str = "Keep proportions";
pub const IN_PROPORTION_HINT: &str = "Clear this to change each direction by itself.";
pub const SIZE_NEW: &str = "New size";
pub const RESIZE_APPLY: &str = "Resize";
pub const RESIZE_HIDDEN: &str = "Hidden parts are resized too.";
pub const RESIZE_RESET: &str = "Start over";
pub const ERROR_NO_NUMBER: &str = "Type a number, such as 80 or 12.5.";
pub const ERROR_COMMA: &str = "The comma can mean two things here. Type 1250 for a thousand and more, or 1.25 for a little over one.";
pub const ERROR_NOT_ABOVE_ZERO: &str = "Type a number that is more than zero.";

pub const OPEN_BUTTON: &str = "Open file…";
pub const OPEN_HINT: &str = "Ctrl+O";
pub const SAVE_BUTTON: &str = "Save a copy…";
pub const SAVE_HINT: &str = "Ctrl+S";
pub const SAVE_TITLE: &str = "Save a copy";
pub const SAVE_TYPE: &str = "Type of file";
pub const SAVE_3MF: &str = "3MF (recommended)";
pub const SAVE_STL: &str = "STL";
pub const SAVE_OBJ: &str = "OBJ";
pub const SAVE_SLICER: &str = "Which slicer will you open it in?";
pub const SLICER_BAMBU: &str = "Bambu Studio or OrcaSlicer";
pub const SLICER_PRUSA: &str = "PrusaSlicer";
pub const SLICER_OTHER: &str = "Another program";
pub const SAVE_LOSSES: &str = "The copy won't have:";
pub const SAVE_PRINTER: &str = "To show the colors, the slicer will open this file with a general printer. Choose your own printer there.";
pub const SAVE_HIDDEN: &str = "Hidden parts are saved too.";
pub const SAVE_CHOOSE: &str = "Choose where to save…";
pub const CANCEL: &str = "Cancel";
pub const FILE_TYPES: &str = "3D models (STL, OBJ, 3MF)";
pub const EMPTY_TITLE: &str = "Drop an STL, OBJ or 3MF file here";
pub const EMPTY_BODY: &str = "or choose one from your computer";
pub const DROP_NOW: &str = "Drop the file to open it";

pub const MODEL: &str = "Model";
pub const NO_MODEL: &str = "Nothing is open yet.";
pub const FILE: &str = "File";
pub const WIDTH: &str = "Width (X)";
pub const DEPTH: &str = "Depth (Y)";
pub const HEIGHT: &str = "Height (Z)";
pub const TRIANGLES: &str = "Triangles";
pub const FILAMENTS: &str = "Filaments";
pub const PARTS: &str = "Parts";
pub const SHOW_ALL: &str = "Show all";
pub const HIDE_ALL: &str = "Hide all";

pub const VIEW: &str = "View";
pub const FIT_BUTTON: &str = "Fit to window";
pub const FIT_HINT: &str = "Home";
pub const CONTROLS: [(&str, &str); 4] = [
    ("Turn", "Drag, or arrow keys"),
    ("Move", "Right-drag, or Shift+arrows"),
    ("Zoom", "Mouse wheel, or + and −"),
    ("Reset", "Home"),
];
pub const VIEW_LABEL: &str = "3D view of the model";

pub const DISMISS: &str = "Close";
pub const ERROR_UNEXPECTED: &str =
    "Something went wrong inside StowBench while opening this file. The file has not been changed.";
pub const ERROR_SAVE_UNEXPECTED: &str = "Something went wrong inside StowBench while saving. If there was already a file with this name, it has not been changed.";
pub const ERROR_START: &str =
    "StowBench could not start its 3D view. Updating your graphics driver may help.";

pub fn opening(file: &str) -> String {
    format!("Opening {file}…")
}

pub fn saving(file: &str) -> String {
    format!("Saving {file}…")
}

pub fn saved(file: &str) -> String {
    format!("Saved {file}")
}

pub fn could_not_save(file: &str) -> String {
    format!("Could not save {file}")
}

/// The name suggested for a copy of a file.
pub fn copy_name(file: &str, extension: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    format!("{stem} copy.{extension}")
}

pub fn could_not_open(file: &str) -> String {
    format!("Could not open {file}")
}

pub fn window_title(file: &str) -> String {
    format!("{file} - {APP_NAME}")
}

/// The name of a change, after "Undo" or "Redo".
pub fn change(command: Command) -> &'static str {
    match command {
        Command::Resize(_) => "resize",
    }
}

/// Up to two digits after the point, and none that say nothing.
pub fn short_number(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    text.to_owned()
}

pub fn filament(number: usize, name: Option<&str>) -> String {
    match name {
        Some(name) => format!("{number}  {name}"),
        None => format!("{number}"),
    }
}

/// Writes 1234567 as 1,234,567.
pub fn count(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{count, short_number};

    #[test]
    fn short_numbers_have_no_empty_digits() {
        let shown = [100.0, 12.5, 33.333, 0.25].map(short_number);
        assert_eq!(shown, ["100", "12.5", "33.33", "0.25"].map(String::from));
    }

    #[test]
    fn counts_are_grouped_in_thousands() {
        let shown = [0, 12, 999, 1000, 123_456, 2_000_000].map(count);
        assert_eq!(
            shown,
            ["0", "12", "999", "1,000", "123,456", "2,000,000"].map(String::from)
        );
    }
}
