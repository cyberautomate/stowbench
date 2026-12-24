use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::model::{Model, Slicer};
use crate::open::{FileType, read};
use crate::{obj, stl, threemf};

/// What to save a copy as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// A 3MF for one slicer, or for any other program. Slicers disagree on how
    /// to store parts that belong together.
    ThreeMf(Option<Slicer>),
    Stl,
    Obj,
}

impl Format {
    pub fn file_type(self) -> FileType {
        match self {
            Self::ThreeMf(_) => FileType::ThreeMf,
            Self::Stl => FileType::Stl,
            Self::Obj => FileType::Obj,
        }
    }
}

/// Something a saved copy will not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loss {
    /// Everything becomes one shape, without part names.
    Parts,
    Colors,
    /// The file will not say that its sizes are in millimetres.
    Unit,
    /// Settings that a slicer stored in the original file.
    SlicerData,
}

impl fmt::Display for Loss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Parts => "Separate parts and their names. Everything becomes one shape.",
            Self::Colors => "Colors and the filament list.",
            Self::Unit => {
                "The unit. Sizes are saved in millimetres, which is what slicers expect, but the file won't say so."
            }
            Self::SlicerData => {
                "What your slicer added: print settings, plates, support blockers, and painted supports and seams."
            }
        })
    }
}

/// What a copy of `model` in this format will not have.
pub fn losses(model: &Model, format: Format) -> Vec<Loss> {
    let mut losses = Vec::new();
    if format == Format::Stl && model.parts.len() > 1 {
        losses.push(Loss::Parts);
    }
    if !model.palette.is_empty() {
        losses.push(Loss::Colors);
    }
    if matches!(format, Format::Stl | Format::Obj) {
        losses.push(Loss::Unit);
    }
    if model.slicer.is_some() {
        losses.push(Loss::SlicerData);
    }
    losses
}

/// Why a copy could not be saved.
///
/// The text form is written for the person using the app: it says what is
/// wrong and what to try next.
#[derive(Debug)]
pub enum SaveError {
    /// The disk or the folder did not accept the file.
    NotWritten(io::Error),
    /// There is already a file with this name.
    AlreadyThere,
    /// The copy was written, but opening it did not give the same model.
    NotTheSame,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotWritten(error) => match error.kind() {
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => write!(
                    f,
                    "The disk is full. Free some space, or save the copy somewhere else."
                ),
                io::ErrorKind::NotFound => write!(
                    f,
                    "The folder is not there. It may have been moved, or its drive may be disconnected."
                ),
                io::ErrorKind::ReadOnlyFilesystem => {
                    write!(
                        f,
                        "This drive can't be written to. Save the copy somewhere else."
                    )
                }
                io::ErrorKind::PermissionDenied => write!(
                    f,
                    "Windows did not allow StowBench to save here. The file may be open in another program, or the folder may be protected. Close the other program, or save the copy somewhere else."
                ),
                _ => write!(f, "The copy could not be written. ({error})"),
            },
            Self::AlreadyThere => write!(
                f,
                "There is already a file with this name. Save again and choose another name."
            ),
            Self::NotTheSame => write!(
                f,
                "StowBench checked the copy and found that it does not match the model, so it was not kept. Try another type of file."
            ),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotWritten(error) => Some(error),
            _ => None,
        }
    }
}

/// Saves a copy of the model.
///
/// The copy is written under a temporary name in the same folder, and opened
/// again to check it. Only then does it get its real name. If anything goes
/// wrong before that, a file that is already there stays as it was.
///
/// `may_replace` says that the person agreed to replace such a file.
pub fn save_copy(
    model: &Model,
    path: &Path,
    format: Format,
    may_replace: bool,
) -> Result<(), SaveError> {
    // If the name is a link, replace the file it leads to and keep the link.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    if !may_replace && path.exists() {
        return Err(SaveError::AlreadyThere);
    }
    let folder = path.parent().unwrap_or(Path::new(""));
    let (temporary, file) = Temporary::new(folder).map_err(SaveError::NotWritten)?;

    let mut file = BufWriter::with_capacity(1 << 20, file);
    match format {
        Format::Stl => stl::write(model, &mut file),
        Format::Obj => obj::write(model, &mut file),
        Format::ThreeMf(slicer) => threemf::write(model, slicer, &mut file),
    }
    .and_then(|()| file.into_inner().map_err(io::IntoInnerError::into_error))
    // Without this, a power cut could leave a file with the right name and
    // nothing in it.
    .and_then(|file| file.sync_all())
    .map_err(SaveError::NotWritten)?;

    let copy = read(&temporary.0, format.file_type()).map_err(|_| SaveError::NotTheSame)?;
    if !is_same_shape(model, &copy.model) {
        return Err(SaveError::NotTheSame);
    }
    drop(copy);
    if !may_replace && path.exists() {
        return Err(SaveError::AlreadyThere);
    }
    fs::rename(&temporary.0, &path).map_err(SaveError::NotWritten)
}

/// Every triangle where it sits in the model, part by part.
pub(crate) fn placed_triangles(model: &Model) -> impl Iterator<Item = [[f32; 3]; 3]> {
    model.parts.iter().flat_map(|part| part.placed_triangles())
}

fn is_same_shape(model: &Model, copy: &Model) -> bool {
    model.triangle_count() == copy.triangle_count()
        && placed_triangles(model).eq(placed_triangles(copy))
}

/// A file that is deleted when this is dropped, unless it was renamed.
struct Temporary(PathBuf);

impl Temporary {
    fn new(folder: &Path) -> io::Result<(Self, File)> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("stowbench-{}-{number}.tmp", std::process::id());
            let path = folder.join(name);
            match File::create_new(&path) {
                Ok(file) => return Ok((Self(path), file)),
                // Left behind by an earlier crash
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Makes a name safe to write in a file: on one line, without characters that
/// have no visible form.
pub(crate) fn plain_name(name: &str) -> String {
    let is_odd = |c: char| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}');
    name.replace(is_odd, " ").trim().to_owned()
}
