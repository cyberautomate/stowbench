//! Writes a report on this computer if StowBench has a fault. It is never sent
//! anywhere, and nothing from the open model goes into it.

use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::text;

/// What is known about the graphics card, once the window is open.
static GRAPHICS: OnceLock<String> = OnceLock::new();
/// The last report, until the person is told about it.
static LATEST: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The folder for reports. It may not exist yet.
fn folder() -> Option<PathBuf> {
    Some(eframe::storage_dir(text::APP_NAME)?.join("crash-reports"))
}

/// From now on, every fault in the program is written to a report.
pub fn install() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |fault| {
        usual(fault);
        let place = fault.location().map_or_else(String::new, |place| {
            format!("{}:{}", without_folders(place.file()), place.line())
        });
        let thread = std::thread::current();
        let report = report(&place, message(fault, &place), thread.name());
        let saved = folder().and_then(|folder| save(&folder, &report));
        *LATEST.lock().unwrap_or_else(PoisonError::into_inner) = saved;
    }));
}

pub fn note_graphics(description: String) {
    let _ = GRAPHICS.set(description);
}

/// The report of a fault that the person was not told about yet.
pub fn take_latest() -> Option<PathBuf> {
    LATEST.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// The message of the fault, if it can't have anything from a model in it.
fn message(fault: &PanicHookInfo, place: &str) -> Option<String> {
    // This kind is written in the source code, word for word.
    if let Some(message) = fault.payload().downcast_ref::<&'static str>() {
        return Some((*message).to_owned());
    }
    // Others are put together while the app runs, and may have a file name or
    // a part name in them. The graphics library never gets to see those.
    let is_graphics = place.starts_with("wgpu") || place.starts_with("naga");
    let message = fault.payload().downcast_ref::<String>()?;
    is_graphics.then(|| message.clone())
}

/// Leaves out where the source code was when the app was built. That can
/// include the name of the person who built it.
fn without_folders(file: &str) -> String {
    let file = file.replace('\\', "/");
    let library = file
        .split_once("/registry/src/")
        .and_then(|(_, rest)| rest.split_once('/'));
    if let Some((_, library)) = library {
        return library.to_owned();
    }
    match file.rfind("crates/") {
        Some(at) => file[at..].to_owned(),
        None => file,
    }
}

fn report(place: &str, message: Option<String>, thread: Option<&str>) -> String {
    let mut report = String::from(text::CRASH_REPORT_INTRO);
    let mut line = |name: &str, value: &str| {
        let _ = writeln!(report, "{name}: {value}");
    };
    line("Version", env!("CARGO_PKG_VERSION"));
    line("Time", &time_now());
    line(
        "System",
        &format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    );
    line(
        "Graphics",
        GRAPHICS.get().map_or("not started yet", String::as_str),
    );
    line("Task", thread.unwrap_or("in the background"));
    line("Place in the source code", place);
    let left_out = "left out, because it may have a name from your files in it";
    line("Message", message.as_deref().unwrap_or(left_out));
    report
}

/// Returns `None` if the report can't be written.
fn save(folder: &Path, report: &str) -> Option<PathBuf> {
    fs::create_dir_all(folder).ok()?;
    let path = folder.join(format!("crash-{}.txt", seconds_now()));
    // Two faults in the same second share a file.
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()?;
    file.write_all(report.replace('\n', "\r\n").as_bytes())
        .ok()?;
    Some(path)
}

fn seconds_now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

fn time_now() -> String {
    date(seconds_now())
}

/// Writes the seconds since 1970 as a date and time.
fn date(seconds: u64) -> String {
    let is_leap =
        |year: u64| year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    let mut days = seconds / 86400;
    let mut year = 1970;
    while days >= 365 + u64::from(is_leap(year)) {
        days -= 365 + u64::from(is_leap(year));
        year += 1;
    }
    let february = 28 + u64::from(is_leap(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    let (hour, minute) = (seconds / 3600 % 24, seconds / 60 % 60);
    format!(
        "{year}-{month:02}-{:02} {hour:02}:{minute:02} UTC",
        days + 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_right() {
        assert_eq!(date(0), "1970-01-01 00:00 UTC");
        assert_eq!(date(951_825_540), "2000-02-29 11:59 UTC");
        assert_eq!(date(1_798_761_599), "2026-12-31 23:59 UTC");
    }

    #[test]
    fn folders_of_the_builder_are_left_out() {
        let library =
            r"C:\Users\ann\.cargo\registry\src\index.crates.io-1949\wgpu-30.0.2\src\lib.rs";
        assert_eq!(without_folders(library), "wgpu-30.0.2/src/lib.rs");
        assert_eq!(
            without_folders(r"C:\Users\ann\stowbench\crates\app\src\app.rs"),
            "crates/app/src/app.rs"
        );
        assert_eq!(
            without_folders(r"crates\app\src\app.rs"),
            "crates/app/src/app.rs"
        );
    }
}
