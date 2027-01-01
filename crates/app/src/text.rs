//! Every word the app shows, apart from errors that come from the engine.
//!
//! Keeping them together makes them easy to review, and to translate later.

use std::time::Duration;

use stowbench_engine::{Command, PaletteChange, Peg, PegShape, ProblemKind};

use crate::settings::Unit;

pub const APP_NAME: &str = "StowBench";

pub const TOOLS: &str = "Tools";
pub const TOOL_VIEW: &str = "View";
pub const TOOL_RESIZE: &str = "Resize";
pub const TOOL_REPAIR: &str = "Repair";
pub const TOOL_REBUILD: &str = "Rebuild";
pub const TOOL_SIMPLIFY: &str = "Simplify";
pub const TOOL_PAINT: &str = "Paint";
pub const TOOL_CUT: &str = "Cut";
pub const TOOL_SPLIT: &str = "Split by color";
pub const TOOL_CONNECT: &str = "Connectors";
pub const TOOL_FIT: &str = "Fit to printer";
pub const TOOL_ARRANGE: &str = "Arrange";
pub const TOOL_EDIT: &str = "Edit";
pub const CONNECT_ABOUT: &str = "Adds matching holes to two faces that lie on each other, such as the two faces of a cut, and pegs that join them. The pegs are added as parts of their own, ready to print.";
pub const CONNECT_LOOKING: &str = "Looking for faces that lie on each other…";
pub const CONNECT_NO_FACES: &str = "No flat faces of two parts lie on each other. Cut the model first with the Cut tool, or show both parts.";
pub const CONNECT_FACES: &str = "Faces";
pub const CONNECT_PEG: &str = "Peg";
pub const PEG_ROUND: &str = "Round";
pub const PEG_TRIANGLE: &str = "Triangle";
pub const PEG_RECTANGLE: &str = "Rectangle";
pub const PEG_WIDTH: &str = "Width";
pub const PEG_LENGTH: &str = "Length";
pub const PEG_DEPTH: &str = "Hole depth";
pub const PEG_CLEARANCE: &str = "Clearance";
pub const PEG_CLEARANCE_HINT: &str = "The gap between the peg and the wall of its hole, on each side. Print the clearance test to find the one that suits your printer.";
pub const PEG_CLEARANCE_RESET: &str = "Back to 0.2 mm";
pub const CONNECT_PLACES: &str = "Places";
pub const CONNECT_CLICK: &str = "Let StowBench choose the places with the most room, or hide one of the two parts and click its face. Click a place again to take it away.";
pub const CONNECT_COUNT: &str = "Pegs";
pub const CONNECT_CHOOSE: &str = "Choose places";
pub const CONNECT_CLEAR: &str = "Clear the places";
pub const CONNECT_NO_ROOM: &str = "No place on these faces has room for a peg of this size and depth. Choose a smaller peg or a shallower hole.";
pub const CONNECT_ADD: &str = "Add connectors";
pub const CONNECT_TEST: &str = "Clearance test";
pub const CONNECT_SAVE_TEST: &str = "Save a clearance test piece…";
pub const CLEARANCE_TEST_FILE: &str = "clearance test.3mf";
pub const SPLIT_ABOUT: &str = "Turns each color into a closed part of its own, to print one color at a time and put the parts together. Click a color on the model to split off only that area.";
pub const SPLIT_ONE_COLOR: &str = "Every part shown has one color, so there is nothing to split. Paint the model first, or open a painted 3MF file.";
pub const SPLIT_REPAIR_FIRST: &str =
    "The model has holes or other problems, so its colors can't be closed. Repair it first.";
pub const SPLIT_INSIDE: &str = "Inside";
pub const SPLIT_THROUGH: &str = "Through cut";
pub const SPLIT_THROUGH_HINT: &str = "A smooth face across the edge of each color, so every color is solid. Best for hats, raised letters and stripes.";
pub const SPLIT_INLAY: &str = "Inlay";
pub const SPLIT_INLAY_HINT: &str = "Each color becomes a piece of even thickness that drops into a pocket. Best for colors on flat or hollow surfaces.";
pub const SPLIT_DEPTH: &str = "Inlay depth";
pub const SPLIT_OTHER_WAY: &str = "Where one way can't close an area, the other is used. An area that can't be split either way keeps its paint on the main part.";
pub const SPLIT_LOOKING: &str = "Looking for patches too small to print…";
pub const SPLIT_NO_SMALL: &str = "No patches are too small to print.";
pub const SPLIT_MERGE: &str = "Give them the color around them first";
pub const SPLIT_ALL: &str = "Split every color";
pub const SPLIT_USE_INLAY: &str = "Use an inlay";
pub const SPLIT_HIDDEN: &str = "Hidden parts are not split.";
pub const SPLIT_LEFT: &str = "Some areas couldn't be split, so they are still painted on a part. Try the other way, a smaller depth, or merge small patches.";
pub const CUT_ABOUT: &str =
    "Place the see-through plane, and cut the parts that are shown into two closed parts.";
pub const CUT_REPAIR_FIRST: &str =
    "The model has holes or other problems, so it can't be cut cleanly. Repair it first.";
pub const CUT_TO_REPAIR: &str = "Go to Repair";
pub const CUT_DIRECTION: &str = "Plane";
pub const CUT_X_HINT: &str = "Stands up, facing left and right";
pub const CUT_Y_HINT: &str = "Stands up, facing front and back";
pub const CUT_Z_HINT: &str = "Lies flat";
pub const CUT_TILT_ONE: &str = "Tilt";
pub const CUT_TILT_OTHER: &str = "Tilt across";
pub const CUT_POSITION: &str = "Position";
pub const CUT_POSITION_HINT: &str = "How far the plane is from the middle of the model";
pub const CUT_HIDDEN: &str = "Hidden parts are not cut.";
pub const CUT_MISSES: &str = "The plane doesn't go through any part that is shown.";
pub const CUT_BUTTON: &str = "Cut";
pub const PART_SHOW: &str = "Show or hide this part";
pub const PART_RENAME_HINT: &str = "Click to change its name";
pub const NO_NAME: &str = "(no name)";

pub const UNDO: &str = "Undo";
pub const UNDO_HINT: &str = "Ctrl+Z";
pub const REDO: &str = "Redo";
pub const REDO_HINT: &str = "Ctrl+Y";

pub const UNIT: &str = "Unit";
pub const THEME: &str = "Theme";
pub const THEME_SYSTEM: &str = "Match Windows";
pub const THEME_LIGHT: &str = "Light";
pub const THEME_DARK: &str = "Dark";

pub const CHECK: &str = "Mesh check";
pub const CHECK_RUNNING: &str = "Looking for problems…";
pub const CHECK_SKIP: &str = "Skip";
pub const CHECK_SKIPPED: &str = "The check was skipped.";
pub const CHECK_NO_MEMORY: &str =
    "There is not enough free memory to check this model. Close some other programs and try again.";
pub const CHECK_AGAIN: &str = "Check the mesh";
pub const CHECK_FAILED: &str = "The check stopped unexpectedly. The model may be damaged.";
pub const CHECK_READY: &str = "Ready to print";
pub const CHECK_CLEAN: &str = "No problems found.";
pub const CHECK_MINOR: &str = "These are rarely a problem:";
pub const CHECK_SERIOUS: &str = "May not print correctly";
pub const PREVIOUS: &str = "Previous";
pub const NEXT: &str = "Next";

pub const REPAIR_ABOUT: &str = "Closes holes, turns flipped faces the right way, and removes empty and extra faces. Colors stay as they are.";
pub const REPAIR_NOTHING: &str = "There is nothing to repair.";
pub const REPAIR_NO_CHECK: &str = "The mesh check has to finish first.";
pub const REPAIR_PIECES: &str = "Loose pieces";
pub const REPAIR_PIECES_ABOUT: &str =
    "These stay, unless you choose them here. Click a size to see the piece.";
pub const REPAIR_PIECES_TINY: &str = "Choose tiny ones";
pub const REPAIR_PIECES_TINY_HINT: &str = "Less than 1 mm in every direction";
pub const REPAIR_PIECES_NONE: &str = "Choose none";
pub const REPAIR_APPLY: &str = "Repair";
pub const REPAIR_DONE: &str = "What changed:";
pub const REPAIR_NO_CHANGE: &str = "Nothing could be repaired.";

pub const REBUILD_ABOUT: &str = "For models that Repair can't fix. Wraps a new closed surface around the model, and copies the colors.";
pub const REBUILD_WARNING: &str = "Details smaller than the size below become softer or disappear, such as thin walls and small text.";
pub const REBUILD_DETAIL: &str = "Smallest detail to keep";
pub const REBUILD_DETAIL_ABOUT: &str =
    "A smaller size follows the model more closely, but gives more triangles and takes longer.";
pub const REBUILD_PARTS: &str = "Parts to rebuild";
pub const REBUILD_PARTS_ABOUT: &str = "The other parts stay as they are.";
pub const REBUILD_NO_PARTS: &str = "Choose at least one part.";
pub const REBUILD_LARGE: &str = "That is a lot. The model may turn slowly afterward.";
pub const REBUILD_APPLY: &str = "Rebuild";
pub const COMPARE: &str = "Compare";
pub const BEFORE: &str = "Before";
pub const AFTER: &str = "After";

pub const SIMPLIFY_ABOUT: &str = "Leaves out triangles where that changes the shape least. Slicers handle lighter models faster. Lines between colors are kept.";
pub const SIMPLIFY_CHANGE: &str = "Largest change";
pub const SIMPLIFY_CHANGE_ABOUT: &str =
    "The surface moves no further than this. 0.05 mm is too little to see on most prints.";
pub const SIMPLIFY_SHARE: &str = "Share to keep";
pub const SIMPLIFY_SHARE_ABOUT: &str = "Keeps this part of the triangles.";
pub const SIMPLIFY_PREVIEW: &str = "Preview";
pub const SIMPLIFY_NOTHING: &str = "Nothing can be left out with this setting.";
pub const SIMPLIFY_APPLY: &str = "Apply";
pub const SIMPLIFY_DISCARD: &str = "Discard";
pub const ERROR_SHARE: &str = "Type less than 100.";

pub const PAINT_START_ABOUT: &str = "This model has no colors yet. Start with two filaments: one for the whole model, and one to paint with. You can change them and add more.";
pub const PAINT_START: &str = "Add filaments";
pub const PAINT_ABOUT: &str = "Choose a filament and a way to paint. Then paint on the model.";
pub const PAINT_WAY: &str = "Way to paint";
pub const PAINT_CONNECTED: &str = "Fill the connected area";
pub const PAINT_CONNECTED_HINT: &str = "Everything around the spot that has the same color now";
pub const PAINT_PART: &str = "Fill the whole part";
pub const PAINT_PART_HINT: &str = "The part you click, whatever colors it has";
pub const PAINT_EDGES: &str = "Fill up to sharp edges";
pub const PAINT_EDGES_HINT: &str =
    "Everything around the spot, up to where the surface bends sharply";
pub const PAINT_BAND: &str = "Band between two heights";
pub const PAINT_BAND_HINT: &str = "Everything between two levels, in all parts";
pub const PAINT_BRUSH: &str = "Brush";
pub const PAINT_BRUSH_HINT: &str = "Wherever you drag";
pub const EDGES_ANGLE: &str = "Angle";
pub const EDGES_HINT: &str = "Stops where the surface bends by more than this. Point at the model to see the area, and click to paint it.";
pub const BAND_TOP: &str = "Top";
pub const BAND_BOTTOM: &str = "Bottom";
pub const BAND_HINT: &str =
    "Heights above the bottom of the model. The model shows the band before you paint it.";
pub const BAND_PAINT: &str = "Paint the band";
pub const BRUSH_SIZE: &str = "Size";
pub const BRUSH_HINT: &str = "Drag on the model to paint. To turn it, drag with the right mouse button, or start beside the model.";
pub const BRUSH_PREPARING: &str = "Getting the brush ready…";
pub const BRUSH_FAILED: &str = "The brush can't be used on this model yet, because getting it ready was stopped or needs more memory.";
pub const BRUSH_AGAIN: &str = "Try again";
pub const PAINT_ADD: &str = "Add";
pub const PAINT_REMOVE: &str = "Remove";
pub const PAINT_COLOR: &str = "Color";
pub const PAINT_NAME: &str = "Name";
pub const PAINT_NAME_HINT: &str = "Optional";

pub const ERROR_CHANGE: &str = "Could not change the model";
pub const ERROR_CHANGE_UNEXPECTED: &str =
    "Something went wrong inside StowBench. The model has not been changed.";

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
pub const SAVE_ONLY_SHOWN: &str = "Save only the parts that are shown";
pub const SAVE_BY_PLATE: &str = "One file for each plate";
pub const SAVE_BY_PLATE_HINT: &str = "Each file has only the parts on its plate, on the first plate. The files are named after the one you choose, with the plate number, such as \"Dragon plate 2.3mf\".";
pub const SAVE_OFF_PLATES: &str = "Parts that are on no plate are in none of the files.";
pub const SAVE_CHOOSE: &str = "Choose where to save…";
pub const CANCEL: &str = "Cancel";
pub const UNSAVED_TITLE: &str = "Save your changes?";
pub const UNSAVED_CLOSE: &str = "If you close StowBench now, the changes are lost.";
pub const UNSAVED_OPEN: &str = "If you open another file now, the changes are lost.";
pub const UNSAVED_DISCARD: &str = "Don't save";
pub const FILE_TYPES: &str = "3D models (STL, OBJ, 3MF)";
pub const EMPTY_TITLE: &str = "Drop an STL, OBJ or 3MF file here";
pub const EMPTY_BODY: &str = "or choose one from your computer";
pub const DROP_NOW: &str = "Drop the file to open it";

pub const MODEL: &str = "Model";
pub const NO_MODEL: &str = "Nothing is open yet.";
pub const WIDTH: &str = "Width (X)";
pub const DEPTH: &str = "Depth (Y)";
pub const HEIGHT: &str = "Height (Z)";
pub const FILAMENTS: &str = "Filaments";
pub const PARTS: &str = "Parts";
pub const SHOW_ALL: &str = "Show all";
pub const HIDE_ALL: &str = "Hide all";

pub const FIT_BUTTON: &str = "Fit to window";
pub const FIT_HINT: &str = "Home";
pub const CONTROLS: [(&str, &str); 4] = [
    ("Turn", "Drag, or arrow keys"),
    ("Move", "Right-drag, or Shift+arrows"),
    ("Zoom", "Mouse wheel, or + and −"),
    ("Reset", "Home"),
];
/// While the brush is in use.
pub const BRUSH_CONTROLS: [(&str, &str); 5] = [
    ("Turn", "Right-drag, or arrow keys"),
    ("Move", "Shift+right-drag, or Shift+arrows"),
    ("Zoom", "Mouse wheel, or + and −"),
    ("Brush size", "Shift+mouse wheel"),
    ("Reset", "Home"),
];
pub const VIEW_LABEL: &str = "3D view of the model";
/// A line in a corner of the 3D view.
pub const VIEW_TIP: &str = "Drag to turn · Right-drag to move · Wheel to zoom";
pub const BRUSH_VIEW_TIP: &str =
    "Right-drag to turn · Shift+right-drag to move · Shift+wheel for brush size";
pub const SETTINGS: &str = "Settings";
pub const MODEL_SIZE_HINT: &str = "Width (X) × depth (Y) × height (Z), and the number of triangles";

pub const DISMISS: &str = "Close";

pub const ABOUT: &str = "About";
pub const GUIDE: &str = "Guide";
pub const GUIDE_HINT: &str = "F1";
pub const GUIDE_TITLE: &str = "StowBench guide";
pub const GUIDE_EXAMPLE: &str = "Open the example rocket";
pub const ABOUT_LICENSE: &str =
    "Free and open source, under the GNU General Public License, version 3.";
pub const ABOUT_OFFLINE: &str = "StowBench never uses the internet. Your models stay on this computer. To look for a new version, visit the project page.";
pub const ABOUT_PROJECT: &str = "Project page";
pub const ABOUT_LICENSES: &str = "Licenses of the libraries";
pub const ABOUT_FOLDER: &str = "Show settings folder";

pub const SPEED_BUTTON: &str = "Speed test";
pub const SPEED_HINT: &str = "Opens a second window, turns a very large model for a few seconds, and says how smooth it was.";
pub const SPEED_TITLE: &str = "Speed test";
pub const SPEED_PREPARING: &str = "Making a large model…";
pub const SPEED_OPENING: &str = "Opening and checking it…";
pub const SPEED_TURNING: &str = "Turning it. Leave the mouse and keyboard alone for a moment…";
pub const SPEED_FAILED: &str = "The speed test could not finish.";
pub const SPEED_COPY: &str = "Copy these results";

pub const CRASH_TITLE: &str = "Something went wrong";
pub const CRASH_CLOSED: &str =
    "StowBench has a fault and has to close. Your original file has not been changed.";
pub const CRASH_STAYS: &str =
    "StowBench has a fault, but can stay open. Save a copy of your work to be safe.";
pub const CRASH_FOLDER: &str = "Show folder";
pub const CRASH_NO_REPORT: &str = "A crash report could not be saved.";
/// The start of every crash report.
pub const CRASH_REPORT_INTRO: &str = "StowBench crash report

This file is only on your computer. StowBench has not sent it anywhere, and
nothing from your model is in it. To help fix the fault, you can add it to a
problem report on the project page.

";
pub const ERROR_UNEXPECTED: &str =
    "Something went wrong inside StowBench while opening this file. The file has not been changed.";
pub const ERROR_GRAPHICS_LIMIT: &str = "This model has more detail than your graphics card can show. Use another program to simplify it first.";
pub const ERROR_CHANGE_GRAPHICS_LIMIT: &str = "The new model would have more detail than your graphics card can show. Choose settings that give fewer triangles.";
pub const ERROR_SAVE_UNEXPECTED: &str = "Something went wrong inside StowBench while saving. If there was already a file with this name, it has not been changed.";
pub const ERROR_START: &str =
    "StowBench could not start its 3D view. Updating your graphics driver may help.";

pub fn opening(file: &str) -> String {
    format!("Opening {file}…")
}

pub fn large_model(limit: usize) -> String {
    format!(
        "This is a very large model, with more than {} triangles. It may turn slowly, and changes and saving take longer.",
        count(limit)
    )
}

pub fn saving(file: &str) -> String {
    format!("Saving {file}…")
}

/// The files of a save with one file for each plate.
pub fn plate_files(first: &str, last: &str) -> String {
    format!("{first} to {last}")
}

pub fn saved(file: &str) -> String {
    format!("Saved {file}")
}

pub fn unsaved(file: &str) -> String {
    format!("You changed {file} and haven't saved a copy with those changes.")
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

/// What the speed test found.
pub struct SpeedReport<'a> {
    pub triangles: usize,
    pub opening: Duration,
    pub check: Duration,
    /// Pictures in a second.
    pub average: f64,
    /// The same for the slowest moments.
    pub slowest: f64,
    pub view: [f32; 2],
    pub graphics: &'a str,
}

pub fn speed_report(report: &SpeedReport<'_>) -> String {
    let [width, height] = report.view;
    [
        version(),
        format!("Triangles: {}", count(report.triangles)),
        format!(
            "Opening: {:.1} seconds (goal: less than 5)",
            report.opening.as_secs_f64()
        ),
        format!("Mesh check: {:.1} seconds", report.check.as_secs_f64()),
        format!(
            "Turning: {:.0} frames a second (goal: at least 30)",
            report.average
        ),
        format!("Slowest moments: {:.0} frames a second", report.slowest),
        format!("3D view: {width:.0} × {height:.0}"),
        format!("Graphics: {}", report.graphics),
    ]
    .join("\n")
}

/// How many problems of one kind there are.
pub fn problem(kind: ProblemKind, number: usize) -> String {
    let (one, more) = match kind {
        ProblemKind::Hole => ("hole", "holes"),
        ProblemKind::FlippedFace => ("flipped face", "flipped faces"),
        ProblemKind::SharedEdge => ("shared edge", "shared edges"),
        ProblemKind::EmptyFace => ("empty face", "empty faces"),
        ProblemKind::LoosePiece => ("loose piece", "loose pieces"),
    };
    format!("{} {}", count(number), if number == 1 { one } else { more })
}

/// What a repair did about one kind of problem.
pub fn fixed(kind: ProblemKind, number: usize) -> String {
    let action = match kind {
        ProblemKind::Hole => "closed",
        ProblemKind::FlippedFace => "turned",
        ProblemKind::SharedEdge => "cleared up",
        ProblemKind::EmptyFace | ProblemKind::LoosePiece => "removed",
    };
    format!("{} {action}", problem(kind, number))
}

/// Said if a repair could not fix everything.
pub fn left(number: usize) -> String {
    let (problems, them) = if number == 1 {
        ("problem is", "it")
    } else {
        ("problems are", "them")
    };
    format!(
        "{} {problems} left that can't be repaired automatically. Click {them} in the mesh check to see where, or try Rebuild.",
        count(number)
    )
}

/// What a problem means for printing.
pub fn problem_meaning(kind: ProblemKind) -> &'static str {
    match kind {
        ProblemKind::Hole => {
            "Triangles are missing here. The slicer can't tell inside from outside, so it may leave gaps or fill the wrong areas."
        }
        ProblemKind::FlippedFace => {
            "The surface faces inward here. This area may print hollow or disappear."
        }
        ProblemKind::SharedEdge => {
            "More than two faces meet at one edge here. The slicer has to guess which ones belong together."
        }
        ProblemKind::EmptyFace => {
            "A triangle here has no area. It doesn't change the print, but can confuse other programs."
        }
        ProblemKind::LoosePiece => {
            "This piece is not joined to the largest one. That can be intended, but a stray speck may print in mid-air."
        }
    }
}

/// Which of several places is shown.
pub fn place(at: usize, places: usize) -> String {
    format!("{} of {}", count(at), count(places))
}

pub fn in_part(name: &str) -> String {
    format!("In {name}")
}

pub fn version() -> String {
    format!("{APP_NAME} {}", env!("CARGO_PKG_VERSION"))
}

pub fn opens_in_browser(address: &str) -> String {
    format!("Opens in your browser: {address}")
}

pub fn crash_report(path: &std::path::Path) -> String {
    format!(
        "A crash report is saved on this computer. It has nothing from your model in it, and was not sent anywhere. You can find it here:\n\n{}",
        path.display()
    )
}

/// Says which colors a through cut would hide inside their part.
pub fn split_hidden(names: &[String]) -> String {
    let (names, verb) = match names {
        [one] => (one.clone(), "is"),
        [first @ .., last] => (format!("{} and {last}", first.join(", ")), "are"),
        [] => (String::new(), "is"),
    };
    format!(
        "{names} {verb} on a band or stripe. A through cut would make a thick part that is mostly hidden inside, which wastes filament. An inlay may suit it better. Where an inlay can't be made, the through cut is used."
    )
}

/// Names two faces that lie on each other by their parts.
pub fn joint(first: &str, second: &str, area: &str) -> String {
    format!("{first} and {second}, {area}")
}

/// Says how many places are chosen for pegs.
pub fn places(count: usize) -> String {
    match count {
        0 => "No places chosen yet.".to_owned(),
        1 => "1 place chosen.".to_owned(),
        _ => format!("{count} places chosen."),
    }
}

/// Explains the clearance test piece.
pub fn connect_test_about(clearances: &[f64]) -> String {
    let list: Vec<String> = clearances.iter().map(|c| format!("{c}")).collect();
    format!(
        "A plate with holes for the peg above, with clearances of {} mm from the corner that is cut off. Print it with the peg, and use the tightest hole the peg slides into.",
        list.join(", ")
    )
}

/// Says how many patches are too small to print.
pub fn small_patches(count: usize, smallest: f64, below: f64) -> String {
    let patches = if count == 1 {
        "patch is"
    } else {
        "patches are"
    };
    let smallest = if smallest < 0.01 {
        "less than 0.01 mm²".to_owned()
    } else {
        format!("{smallest:.2} mm²")
    };
    format!(
        "{} {patches} smaller than {below} mm², which is too small to print well. The smallest is {smallest}.",
        self::count(count)
    )
}

/// The name of a change, after "Undo" or "Redo".
pub fn change(command: &Command) -> &'static str {
    match command {
        Command::Resize(_) => "resize",
        Command::Repair { .. } => "repair",
        Command::Rebuild { .. } => "rebuild",
        Command::Simplify(_) => "simplify",
        Command::Fill { .. } => "fill",
        Command::Brush(_) => "brush stroke",
        Command::Band(_) => "height band",
        Command::Cut { .. } => "cut",
        Command::Split { .. } => "split by color",
        Command::Connect { .. } => "connectors",
        Command::Fit { .. } => "fit to printer",
        Command::Arrange { .. } => "arrange",
        Command::Move { shift, .. } if shift == &[0.0, 0.0] => "turn",
        Command::Move { .. } => "move",
        Command::Text(_) => "add text",
        Command::Shape(_) => "add a shape",
        Command::Hole(_) => "cut a hole",
        Command::Rename { .. } => "rename",
        Command::Palette(PaletteChange::Add(_)) => "add filament",
        Command::Palette(PaletteChange::Change { .. }) => "change filament",
        Command::Palette(PaletteChange::Remove { .. }) => "remove filament",
    }
}

/// What the app is busy with.
pub fn running(command: &Command) -> &'static str {
    match command {
        Command::Resize(_) => "Resizing…",
        Command::Repair { .. } => "Repairing…",
        Command::Rebuild { .. } => "Rebuilding…",
        Command::Simplify(_) => "Simplifying…",
        Command::Fill { .. } | Command::Brush(_) | Command::Band(_) | Command::Palette(_) => {
            "Painting…"
        }
        Command::Cut { .. } => "Cutting…",
        Command::Split { .. } => "Splitting by color…",
        Command::Connect { .. } => "Adding connectors…",
        Command::Fit { .. } => "Cutting to fit…",
        Command::Arrange { .. } => "Arranging…",
        Command::Move { .. } => "Moving…",
        Command::Text(_) => "Adding text…",
        Command::Shape(_) => "Adding a shape…",
        Command::Hole(_) => "Cutting a hole…",
        Command::Rename { .. } => "Renaming…",
    }
}

/// Says how many triangles a rebuild will give. The number is a guess, so it
/// is rounded.
pub fn rebuild_estimate(triangles: usize) -> String {
    let digits = triangles.max(1).ilog10();
    let step = 10_usize.pow(digits.saturating_sub(1));
    let rounded = (triangles + step / 2) / step * step;
    format!("Gives about {} triangles.", count(rounded))
}

/// Says how far a simpler surface is from the old one.
pub fn moved(length: &str) -> String {
    format!("The surface moves {length} at most.")
}

pub fn triangles_changed(old: usize, new: usize) -> String {
    format!("{} triangles before, {} after.", count(old), count(new))
}

/// Up to two digits after the point, and none that say nothing.
pub fn short_number(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    text.to_owned()
}

/// Asks what to use instead of a filament that will be removed.
pub fn replace_filament(number: usize) -> String {
    format!("Filament {number} is used on the model. Choose the one that takes its place:")
}

pub fn filament(number: usize, name: Option<&str>) -> String {
    match name {
        Some(name) => format!("{number}  {name}"),
        None => format!("Filament {number}"),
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

pub const FIT_ABOUT: &str = "Cuts a model that is too big for your printer into pieces that each fit, with flat cuts. You can move the cuts before cutting.";
pub const FIT_PRINTER: &str = "Printer";
pub const FIT_FORGET: &str = "Forget this printer";
pub const FIT_OWN: &str = "Add your own printer";
pub const FIT_OWN_NAME: &str = "Name";
pub const FIT_ACROSS: &str = "Across (X)";
pub const FIT_DEEP: &str = "Front to back (Y)";
pub const FIT_HIGH: &str = "Up (Z)";
pub const FIT_KEEP: &str = "Keep this printer";
pub const FIT_MARGIN: &str = "Margin";
pub const FIT_MARGIN_HINT: &str =
    "Taken off each size of the build space, so pieces don't go right to its edge.";
pub const FIT_CUTS: &str = "Cuts";
pub const FIT_NO_SPACE: &str =
    "The margin leaves no space on this printer. Choose a smaller margin.";
pub const FIT_MEASURING: &str = "Measuring the pieces…";
pub const FIT_FITS: &str = "The model fits on this printer as it is. Turn it on the plate if it doesn't fit the way it stands.";
pub const FIT_ALL_FIT: &str =
    "Every part fits on this printer, each on its own or with the parts it is grouped with.";
pub const FIT_TOO_BIG_UNCUT: &str =
    "The model is too big for this printer. Add a cut, or press Suggest cuts.";
pub const FIT_MOVE_HINT: &str = "Where the cut goes along this axis. Drag to move it.";
pub const FIT_REMOVE: &str = "Remove";
pub const FIT_REMOVE_HINT: &str = "Take this cut away";
pub const FIT_ADD: &str = "Add a cut across";
pub const FIT_SUGGEST: &str = "Suggest cuts";
pub const FIT_NUMBERS: &str = "Engrave matching numbers";
pub const FIT_NUMBERS_HINT: &str = "Both faces of each cut get the same number, 0.6 mm deep, so you know which pieces go together. The dot is at the bottom right.";
pub const FIT_CONNECTORS: &str = "Add connectors";
pub const FIT_CUT_BUTTON: &str = "Cut to fit";

pub const ARRANGE_ABOUT: &str = "Lays the shown parts out on the print plates of your printer, with as many plates as they need.";
pub const ARRANGE_GAP: &str = "Gap";
pub const ARRANGE_GAP_HINT: &str =
    "The space between parts, and between a part and the edge of its plate.";
pub const ARRANGE_BY_COLOR: &str = "Each filament on its own plates";
pub const ARRANGE_BY_COLOR_HINT: &str = "For a printer that prints one color at a time. Parts of one group that have different filaments go to different plates. Turn it off to pack all colors together.";
pub const ARRANGE_LAY_FLAT: &str = "Lay flat";
pub const ARRANGE_LAY_FLAT_HINT: &str = "Turns each part onto its largest flat face first. A part with no flat face it can rest on stays as it is.";
pub const ARRANGE_TO_FIT: &str = "Cut them to fit…";
pub const ARRANGE_BUTTON: &str = "Arrange";
pub const ARRANGE_BY_HAND: &str = "Drag a part to move it, onto another plate too. Drop it just past the last plate to start a new one. Click a part to turn it.";
pub const ARRANGE_KEEP: &str = "Keep parts I moved where they are";
pub const ARRANGE_KEEP_HINT: &str =
    "Arrange again lays out the other parts round the ones you moved by hand.";
pub const ARRANGE_TURN_LEFT: &str = "Turn left";
pub const ARRANGE_TURN_RIGHT: &str = "Turn right";
pub const ARRANGE_TURN_HINT: &str = "Turns it 15° round the vertical, seen from above.";

pub const EDIT_ABOUT: &str =
    "Adds text or a simple shape to the model, or cuts a hole into a flat face.";
pub const EDIT_ADDS_HOLE: &str = "Hole";
pub const EDIT_ROUND: &str = "Round";
pub const EDIT_SQUARE: &str = "Square";
pub const EDIT_HOLE_DIAMETER_HINT: &str = "How wide the round hole is.";
pub const EDIT_SIDE: &str = "Side";
pub const EDIT_SIDE_HINT: &str = "How long each side of the square hole is.";
pub const EDIT_HOW_DEEP: &str = "Goes";
pub const EDIT_THROUGH: &str = "All the way through";
pub const EDIT_TO_DEPTH: &str = "To a depth";
pub const EDIT_HOLE_DEPTH_HINT: &str = "How deep the hole goes into the face.";
pub const EDIT_HOLE_CLICK: &str = "Click a flat face to place the hole.";
pub const EDIT_HOLE_DRAG: &str = "Drag the hole to move it along the face, or click another face.";
pub const EDIT_ADD_HOLE: &str = "Cut hole";
pub const EDIT_ADDS_TEXT: &str = "Text";
pub const EDIT_ADDS_SHAPE: &str = "Shape";
pub const EDIT_SHAPE: &str = "Shape";
pub const EDIT_BOX: &str = "Box";
pub const EDIT_CYLINDER: &str = "Cylinder";
pub const EDIT_CONE: &str = "Cone";
pub const EDIT_SPHERE: &str = "Sphere";
pub const EDIT_WIDTH: &str = "Width";
pub const EDIT_WIDTH_HINT: &str = "How wide the box is, before it is turned.";
pub const EDIT_SHAPE_DEPTH: &str = "Depth";
pub const EDIT_SHAPE_DEPTH_HINT: &str =
    "How far the box goes from front to back, before it is turned.";
pub const EDIT_SHAPE_HEIGHT: &str = "Height";
pub const EDIT_SHAPE_HEIGHT_HINT: &str = "How far the shape stands up from the face or the plate. On a face it also goes 0.2 mm into it, so the slicer joins it to the model.";
pub const EDIT_DIAMETER: &str = "Diameter";
pub const EDIT_DIAMETER_HINT: &str = "How wide the round base is.";
pub const EDIT_SPHERE_HINT: &str =
    "How wide the ball is. On a face it goes 0.2 mm into it, so it stands 0.2 mm less than this.";
pub const EDIT_WHERE: &str = "Where";
pub const EDIT_ON_FACE: &str = "On a face";
pub const EDIT_ALONE: &str = "Alone on the plate";
pub const EDIT_SHAPE_TURN_HINT: &str =
    "Turns the shape round, anticlockwise seen from above the face.";
pub const EDIT_NO_FILAMENT: &str = "Not chosen";
pub const EDIT_SHAPE_CLICK: &str = "Click a flat face to stand the shape on it.";
pub const EDIT_SHAPE_DRAG: &str =
    "Drag the shape to move it along the face, or click another face.";
pub const EDIT_SHAPE_ALONE: &str =
    "The shape goes beside the model. Click a face to stand it there instead.";
pub const EDIT_ADD_SHAPE: &str = "Add shape";
pub const EDIT_SAMPLE: &str = "Hello";
pub const EDIT_TEXT: &str = "Text";
pub const EDIT_FONT: &str = "Font";
pub const EDIT_CHOOSE_FONT: &str = "Choose a font file…";
pub const EDIT_FONT_FILES: &str = "Fonts";
pub const EDIT_HEIGHT: &str = "Letter height";
pub const EDIT_HEIGHT_HINT: &str = "How tall capital letters are.";
pub const EDIT_KIND: &str = "Kind";
pub const EDIT_RAISED: &str = "Raised";
pub const EDIT_ENGRAVED: &str = "Engraved";
pub const EDIT_STANDS: &str = "Height";
pub const EDIT_STANDS_HINT: &str = "How far the letters stand up from the face. They also go 0.2 mm into it, so the slicer joins them to the model.";
pub const EDIT_DEPTH: &str = "Depth";
pub const EDIT_DEPTH_HINT: &str = "How deep the letters go into the face.";
pub const EDIT_TURN: &str = "Turn";
pub const EDIT_TURN_HINT: &str = "Turns the text on the face, anticlockwise seen from outside.";
pub const EDIT_FILAMENT: &str = "Filament";
pub const EDIT_SAME_FILAMENT: &str = "Same as the part";
pub const EDIT_CLICK: &str = "Click a flat face to place the text.";
pub const EDIT_DRAG: &str = "Drag the text to move it along the face, or click another face.";
pub const EDIT_ADD: &str = "Add text";

pub fn edit_not_a_font(name: &str) -> String {
    format!("{name} isn't a font that StowBench can read.")
}

pub fn edit_font_unreadable(name: &str, error: &std::io::Error) -> String {
    format!("{name} couldn't be read: {error}")
}

pub fn arrange_chosen(name: &str) -> String {
    format!("Chosen: {name}")
}

pub fn arrange_misplaced(count: usize) -> String {
    match count {
        1 => String::from("1 part overlaps another or hangs off its plate. It is outlined in red."),
        _ => format!(
            "{count} parts overlap another or hang off their plate. They are outlined in red."
        ),
    }
}

pub fn save_misplaced(count: usize) -> String {
    match count {
        1 => String::from(
            "1 part overlaps another or hangs off its plate, and would print that way. Arrange shows it in red.",
        ),
        _ => format!(
            "{count} parts overlap another or hang off their plate, and would print that way. Arrange shows them in red."
        ),
    }
}

pub fn arrange_too_big(count: usize) -> String {
    match count {
        1 => String::from(
            "1 part is too big for this printer, however it is turned, and stays where it is:",
        ),
        _ => format!(
            "{count} parts are too big for this printer, however they are turned, and stay where they are:"
        ),
    }
}

pub fn arrange_plates(count: usize) -> String {
    match count {
        1 => String::from("The parts are on 1 plate."),
        _ => format!("The parts are on {count} plates."),
    }
}

pub fn arrange_plate(number: usize) -> String {
    format!("Plate {number}")
}

pub fn fit_cut(number: usize, axis: &str) -> String {
    format!("Cut {number}, across {axis}")
}

pub fn fit_pieces(count: usize, too_big: usize) -> String {
    match too_big {
        0 => format!("{count} pieces. Every piece fits."),
        1 => format!("{count} pieces. 1 is too big:"),
        _ => format!("{count} pieces. {too_big} are too big:"),
    }
}

pub fn fit_too_big(number: usize, size: &str) -> String {
    format!("Piece {number} is {size}, too big for this printer.")
}

/// The peg that the fit tool uses, from the connectors tool.
pub fn fit_peg(peg: &Peg, unit: Unit) -> String {
    let shape = match peg.shape {
        PegShape::Round => "Round",
        PegShape::Triangle => "Triangle",
        PegShape::Rectangle => "Rectangle",
    };
    format!(
        "{shape} pegs, {} wide, in holes {} deep. Change them in Connectors. Faces without room get none.",
        unit.length(peg.width),
        unit.length(peg.depth)
    )
}

/// The size of the model on one line, such as "120 × 80 × 45 mm · 5,292
/// triangles".
pub fn model_size(width: &str, depth: &str, height: &str, unit: &str, triangles: usize) -> String {
    format!(
        "{width} × {depth} × {height} {unit} · {} triangles",
        count(triangles)
    )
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
