use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;

use crate::model::{Model, Part, Placement};
use crate::progress::{Progress, Watched, expect_memory};
use crate::{obj, stl, threemf};

/// A type of file that StowBench can open and save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileType {
    ThreeMf,
    Stl,
    Obj,
}

impl FileType {
    pub const ALL: [Self; 3] = [Self::ThreeMf, Self::Stl, Self::Obj];

    /// What the file name ends in, after the dot.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::ThreeMf => "3mf",
            Self::Stl => "stl",
            Self::Obj => "obj",
        }
    }

    /// Looks only at the name of the file.
    pub fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        Self::ALL
            .into_iter()
            .find(|kind| kind.extension().eq_ignore_ascii_case(extension))
    }
}

/// The ends of the file names that StowBench can open.
pub const OPENS: [&str; 3] = [
    FileType::Stl.extension(),
    FileType::Obj.extension(),
    FileType::ThreeMf.extension(),
];

/// A model, and what is worth knowing about how it was opened.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub model: Model,
    pub notes: Vec<Note>,
}

/// Something about an opened file that the person should know.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// The type of file does not record a unit, so millimetres were assumed.
    NoUnit,
    /// Shapes that only guide the slicer, and are not printed, were left out.
    HelpersLeftOut(usize),
    /// The file says it needs a feature that StowBench does not know.
    UnknownFeature,
    /// Some color information is damaged, or of a kind StowBench can't read.
    ColorsUnreadable,
    /// The file has colors that blend, or more of them than filaments.
    ColorsSimplified,
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoUnit => write!(
                f,
                "This type of file doesn't record a unit, so sizes are read as millimetres."
            ),
            Self::HelpersLeftOut(1) => write!(
                f,
                "1 shape that only guides the slicer, such as a support blocker, is not shown."
            ),
            Self::HelpersLeftOut(count) => write!(
                f,
                "{count} shapes that only guide the slicer, such as support blockers, are not shown."
            ),
            Self::UnknownFeature => write!(
                f,
                "This file uses a feature that StowBench doesn't know. The model may be incomplete."
            ),
            Self::ColorsUnreadable => write!(
                f,
                "Some of the colors in this file can't be read, so parts of the model may show the wrong color."
            ),
            Self::ColorsSimplified => write!(
                f,
                "The colors in this file blend into each other. StowBench shows one color for each triangle."
            ),
        }
    }
}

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
    /// The contents do not match the type in the file name.
    WrongType,
    /// A line in a text file does not make sense.
    BadLine { line: usize },
    /// A corner has a position that is not a normal number.
    BadPosition { triangle: usize },
    /// The file is valid but has no triangles.
    NoTriangles,
    /// All of its shapes use a feature StowBench does not know.
    OnlyUnknownFeatures,
    /// There are more triangles or parts than StowBench can hold.
    TooLarge,
    /// A 3MF is damaged. Holds the name of the piece inside it that is wrong.
    DamagedPiece(String),
    /// A 3MF refers to a piece that is not in it.
    MissingPiece(String),
    /// A 3MF is locked with a password.
    Locked,
    /// A 3MF would unpack to an unreasonable size.
    Suspicious,
    /// The person asked to stop.
    Cancelled,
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
                "StowBench can't open this type of file. It opens STL, OBJ and 3MF files."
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
            Self::WrongType => write!(
                f,
                "The contents don't match the type in the file name. Try downloading or exporting it again."
            ),
            Self::BadLine { line } => write!(
                f,
                "The file is damaged. Line {line} is not what this type of file should have there. Try downloading or exporting it again."
            ),
            Self::BadPosition { triangle } => write!(
                f,
                "The file is damaged. Triangle {triangle} has a corner whose position is not a usable number. Try exporting it again."
            ),
            Self::NoTriangles => write!(
                f,
                "The file has no shape in it. Check that something was selected when it was exported."
            ),
            Self::OnlyUnknownFeatures => write!(
                f,
                "The model is made with a 3MF feature that StowBench doesn't know. Try exporting it as an STL file."
            ),
            Self::TooLarge => write!(f, "The model is too large for StowBench to open."),
            Self::DamagedPiece(name) => write!(
                f,
                "The file is damaged. The piece called {name} inside it can't be read. Try downloading or exporting it again."
            ),
            Self::MissingPiece(name) => write!(
                f,
                "The file is incomplete. The piece called {name} should be inside it, but is not there. Try downloading or exporting it again."
            ),
            Self::Locked => write!(
                f,
                "The file is locked with a password. Save a copy without a password, and open that."
            ),
            Self::Suspicious => write!(
                f,
                "The file would unpack to an unreasonable size. It may be damaged, or made to cause harm, so StowBench stopped."
            ),
            Self::Cancelled => write!(f, "Opening was cancelled."),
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
pub fn open_file(path: &Path) -> Result<Opened, OpenError> {
    open_file_with(path, &Progress::default())
}

/// Does the same as [`open_file`], but says how far it is and can be cancelled.
pub fn open_file_with(path: &Path, progress: &Progress) -> Result<Opened, OpenError> {
    let file_type = FileType::of(path).ok_or(OpenError::UnsupportedType)?;
    let mut opened = read(path, file_type, progress)?;
    let name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    name_parts(&mut opened.model.parts, &name);
    Ok(opened)
}

/// Reads a file, whatever its name ends in. Some parts may have no name.
pub(crate) fn read(
    path: &Path,
    file_type: FileType,
    progress: &Progress,
) -> Result<Opened, OpenError> {
    let result = read_any(path, file_type, progress);
    // Stopping in the middle of a file can look like damage.
    progress.at(0, 1)?;
    result
}

/// Reads the whole file into memory.
fn read_bytes(path: &Path, progress: &Progress) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    let length = usize::try_from(file.metadata()?.len()).unwrap_or(usize::MAX);
    // The model needs about twice as much as the file, and is put together
    // while the file is still in memory.
    expect_memory(length.saturating_mul(3))?;
    let mut bytes = Vec::with_capacity(length);
    Watched::new(file, progress.clone(), length).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn read_any(path: &Path, file_type: FileType, progress: &Progress) -> Result<Opened, OpenError> {
    let whole = || read_bytes(path, &progress.part(0.0, 0.2)).map_err(OpenError::Unreadable);
    let rest = progress.part(0.2, 1.0);
    let opened = match file_type {
        FileType::Stl => {
            let part = Part {
                name: String::new(),
                mesh: Arc::new(stl::read(&whole()?, &rest)?),
                placement: Placement::IDENTITY,
                group: 0,
                filament: None,
                paint: None,
            };
            Opened {
                model: Model {
                    parts: vec![part],
                    palette: Vec::new(),
                    groups: vec![None],
                    slicer: None,
                    printer: None,
                    plates: None,
                },
                notes: vec![Note::NoUnit],
            }
        }
        FileType::Obj => Opened {
            model: obj::read(&whole()?, &rest)?,
            notes: vec![Note::NoUnit],
        },
        FileType::ThreeMf => {
            let file = File::open(path).map_err(OpenError::Unreadable)?;
            threemf::read(file, progress)?
        }
    };
    if opened.model.triangle_count() == 0 {
        return Err(if opened.notes.contains(&Note::UnknownFeature) {
            OpenError::OnlyUnknownFeatures
        } else {
            OpenError::NoTriangles
        });
    }
    Ok(opened)
}

/// Gives every part a name of its own. Parts without one are named after the
/// file, and repeated names are numbered.
fn name_parts(parts: &mut [Part], file_name: &str) {
    let mut used = std::collections::HashMap::<String, usize>::new();
    let mut taken: std::collections::HashSet<String> =
        parts.iter().map(|part| part.name.clone()).collect();
    for part in parts {
        if part.name.trim().is_empty() {
            part.name = file_name.to_owned();
        }
        let base = part.name.clone();
        let count = used.entry(base.clone()).or_insert(0);
        *count += 1;
        while *count > 1 {
            let numbered = format!("{base} ({count})");
            if taken.insert(numbered.clone()) {
                part.name = numbered;
                break;
            }
            *count += 1;
        }
    }
}
