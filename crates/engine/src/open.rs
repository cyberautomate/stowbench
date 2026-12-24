use std::fmt;
use std::io;
use std::path::Path;

use crate::model::{Model, Part};
use crate::stl;

/// Why a file could not be opened.
///
/// The text form is written for the person using the app: it says what is
/// wrong and what to try next.
#[derive(Debug)]
pub enum OpenError {
    /// The file could not be read from the disk.
    Unreadable(io::Error),
    /// The file name does not end in a type StowBench can open.
    UnsupportedType,
    /// The file has nothing in it.
    Empty,
    /// The file ends before all of its triangles.
    CutShort { expected: usize, found: usize },
    /// A text file stops before it says it is finished.
    Unfinished,
    /// The file is named as an STL but does not look like one inside.
    NotStl,
    /// A line in a text STL does not make sense.
    BadLine { line: usize },
    /// A corner has a position that is not a normal number.
    BadPosition { triangle: usize },
    /// The file is valid but has no triangles.
    NoTriangles,
    /// There are more triangles than StowBench can hold.
    TooLarge,
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(error) => match error.kind() {
                io::ErrorKind::NotFound => {
                    write!(
                        f,
                        "The file is not there. It may have been moved or renamed."
                    )
                }
                io::ErrorKind::PermissionDenied => write!(
                    f,
                    "Windows did not allow StowBench to read this file. Check that you have permission to open it."
                ),
                io::ErrorKind::OutOfMemory => write!(
                    f,
                    "There is not enough free memory to open this file. Close some other programs and try again."
                ),
                _ => write!(f, "The file could not be read. ({error})"),
            },
            Self::UnsupportedType => write!(
                f,
                "StowBench can't open this type of file yet. For now it opens STL files."
            ),
            Self::Empty => write!(
                f,
                "The file is empty. Try downloading or exporting it again."
            ),
            Self::CutShort { expected, found } => write!(
                f,
                "The file is incomplete. It should have {expected} triangles, but only {found} are there. Try downloading or exporting it again."
            ),
            Self::Unfinished => write!(
                f,
                "The file is incomplete. It stops before the end of the model. Try downloading or exporting it again."
            ),
            Self::NotStl => write!(
                f,
                "The name ends in .stl, but the contents are not an STL model. Try downloading or exporting it again."
            ),
            Self::BadLine { line } => write!(
                f,
                "The file is damaged. Line {line} is not what an STL file should have there. Try downloading or exporting it again."
            ),
            Self::BadPosition { triangle } => write!(
                f,
                "The file is damaged. Triangle {triangle} has a corner whose position is not a usable number. Try exporting it again."
            ),
            Self::NoTriangles => write!(
                f,
                "The file has no shape in it. Check that something was selected when it was exported."
            ),
            Self::TooLarge => write!(f, "The model has too many triangles for StowBench to open."),
        }
    }
}

impl std::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unreadable(error) => Some(error),
            _ => None,
        }
    }
}

/// Opens a model file. The type is chosen by the end of the file name.
pub fn open_file(path: &Path) -> Result<Model, OpenError> {
    let is_stl = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("stl"));
    if !is_stl {
        return Err(OpenError::UnsupportedType);
    }

    let bytes = std::fs::read(path).map_err(OpenError::Unreadable)?;
    let mesh = stl::read(&bytes)?;
    let name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Model {
        parts: vec![Part { name, mesh }],
    })
}
