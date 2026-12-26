use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::model::{Model, Part, Placement, Slicer};
use crate::open::{FileType, OpenError, read};
use crate::paint::{FilamentNumber, Spot};
use crate::progress::{Progress, Watched};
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
    /// The names of the filaments. Their colors are kept.
    FilamentNames,
    /// Triangles are painted in one color each.
    FinePaint,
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
            Self::FilamentNames => "The names of the filaments. Their colors are kept.",
            Self::FinePaint => {
                "Smooth edges between painted colors. Without a slicer's own form, each triangle can only have one color."
            }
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
    if matches!(format, Format::Stl | Format::Obj) {
        if !model.palette.is_empty() {
            losses.push(Loss::Colors);
        }
        losses.push(Loss::Unit);
    }
    let keeps_names = match format {
        Format::ThreeMf(Some(Slicer::Prusa)) => {
            model.palette.iter().all(|filament| filament.name.is_none())
        }
        Format::ThreeMf(Some(Slicer::Bambu)) => threemf::keeps_names_for_bambu(model),
        _ => true,
    };
    if !keeps_names {
        losses.push(Loss::FilamentNames);
    }
    let has_divided = |part: &Part| part.paint.as_ref().is_some_and(|p| p.has_divided());
    if format == Format::ThreeMf(None) && model.parts.iter().any(has_divided) {
        losses.push(Loss::FinePaint);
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
    /// The person asked to stop.
    Cancelled,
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
                io::ErrorKind::OutOfMemory => write!(
                    f,
                    "There is not enough free memory to save this model. Close some other programs and try again."
                ),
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
            Self::Cancelled => write!(f, "Saving was cancelled."),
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
    save_copy_with(model, path, format, may_replace, &Progress::default())
}

/// Does the same as [`save_copy`], but says how far it is and can be cancelled.
/// Nothing is left behind if it is.
pub fn save_copy_with(
    model: &Model,
    path: &Path,
    format: Format,
    may_replace: bool,
    progress: &Progress,
) -> Result<(), SaveError> {
    let result = save(model, path, format, may_replace, progress);
    match result {
        // Stopping halfway can look like a problem with the disk.
        Err(_) if progress.is_cancelled() => Err(SaveError::Cancelled),
        result => result,
    }
}

/// About how long the file will be.
fn expected_length(model: &Model, format: Format) -> usize {
    let for_each_triangle = match format {
        Format::Stl => 50,
        Format::Obj => 40,
        // Packed
        Format::ThreeMf(_) => 14,
    };
    model.triangle_count() * for_each_triangle
}

fn save(
    model: &Model,
    path: &Path,
    format: Format,
    may_replace: bool,
    progress: &Progress,
) -> Result<(), SaveError> {
    // If the name is a link, replace the file it leads to and keep the link.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    if !may_replace && path.exists() {
        return Err(SaveError::AlreadyThere);
    }
    let model = &without_skew(on_the_bed(model, format), format);
    let folder = path.parent().unwrap_or(Path::new(""));
    let (temporary, file) = Temporary::new(folder).map_err(SaveError::NotWritten)?;

    let file = Watched::new(
        file,
        progress.part(0.0, 0.6),
        expected_length(model, format),
    );
    let mut file = BufWriter::with_capacity(1 << 20, file);
    match format {
        Format::Stl => stl::write(model, &mut file),
        Format::Obj => obj::write(model, &mut file),
        Format::ThreeMf(slicer) => threemf::write(model, slicer, &mut file),
    }
    .and_then(|()| file.into_inner().map_err(io::IntoInnerError::into_error))
    // Without this, a power cut could leave a file with the right name and
    // nothing in it.
    .and_then(|file| file.into_inner().sync_all())
    .map_err(SaveError::NotWritten)?;

    let copy = read(&temporary.0, format.file_type(), &progress.part(0.6, 0.95));
    let copy = copy.map_err(|error| match error {
        OpenError::Unreadable(error) => SaveError::NotWritten(error),
        _ => SaveError::NotTheSame,
    })?;
    if !is_same_shape(model, &copy.model) || !has_same_colors(model, &copy.model, format) {
        return Err(SaveError::NotTheSame);
    }
    drop(copy);
    // The last chance to stop. After this, the copy is there.
    progress.at(1, 1).map_err(|_| SaveError::Cancelled)?;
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

/// Slicers show a model with colors exactly where the file says, and don't
/// move it to the middle of the bed. So this does that, unless the model comes
/// from the same slicer and has its place already.
fn on_the_bed(model: &Model, format: Format) -> Model {
    let mut model = model.clone();
    let middle = match format {
        Format::ThreeMf(Some(Slicer::Bambu)) if model.printer.is_none() => 128.0,
        Format::ThreeMf(Some(Slicer::Prusa)) if model.slicer != Some(Slicer::Prusa) => 100.0,
        _ => return model,
    };
    if model.palette.is_empty() {
        return model;
    }
    if let Some(bounds) = model.bounds() {
        let [x, y, _] = bounds.center();
        let shift = Placement::shift([middle - x, middle - y, -bounds.min[2]]);
        for part in &mut model.parts {
            part.placement = part.placement.then(&shift);
        }
    }
    model
}

/// Slicers place a part by turning it and scaling it along its own axes. They
/// may lose anything else, so this moves the points of the mesh instead.
fn without_skew(mut model: Model, format: Format) -> Model {
    if !matches!(format, Format::ThreeMf(_)) {
        return model;
    }
    for part in &mut model.parts {
        let old = part.placement;
        if !old.is_skewed() {
            continue;
        }
        // The triangles of a mirrored part face the wrong way until it is
        // placed, so it has to stay mirrored.
        let mut placement = Placement::IDENTITY;
        if old.is_mirrored() {
            placement.0[0][0] = -1.0;
        }
        // A mirror image of a mirror image is what it was.
        let to = old.then(&placement);
        part.mesh = Arc::new(part.mesh.moved(|point| to.apply(point)));
        part.placement = placement;
    }
    model
}

fn has_same_colors(model: &Model, copy: &Model, format: Format) -> bool {
    let Format::ThreeMf(slicer) = format else {
        return true;
    };
    if model.palette.is_empty() {
        return true;
    }
    let color = |model: &Model, filament: Option<FilamentNumber>| {
        // Slicers use the first filament for anything that has none.
        let filament = filament.or(slicer.and(Some(FilamentNumber::MIN)))?;
        Some(model.palette.get(usize::from(filament.get()) - 1)?.color)
    };
    if slicer.is_some() {
        // The numbers have to be the same too.
        let colors = |model: &Model| -> Vec<_> { model.palette.iter().map(|f| f.color).collect() };
        if colors(model) != colors(copy) {
            return false;
        }
    }
    model.parts.iter().zip(&copy.parts).all(|(part, other)| {
        let spot = |part: &Part, index| match &part.paint {
            Some(paint) => paint.spot(index),
            None => Spot::Whole(None),
        };
        // Joining a mirrored part to others turns its triangles around.
        let is_turned = part.placement.is_mirrored() != other.placement.is_mirrored();
        color(model, part.filament) == color(copy, other.filament)
            && (0..part.mesh.triangles().len()).all(|index| {
                let (mut spot, other) = (spot(part, index), spot(other, index));
                if slicer.is_none() {
                    return color(model, spot.main_filament())
                        == color(copy, other.main_filament());
                }
                if is_turned {
                    spot = spot.turned_around();
                }
                spot == other
            })
    })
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
