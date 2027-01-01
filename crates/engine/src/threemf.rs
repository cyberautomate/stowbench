//! Reads and writes 3MF files.
//!
//! A 3MF is a zip archive of XML files. The main one lists objects, and a
//! build list that says which objects to print and where. An object is either
//! a mesh or a group of other objects, which may be in other files in the
//! archive. Slicers add their own files with names and settings.
//!
//! [`package`] unpacks the archive safely, [`xml`] reads the files in it, and
//! this module puts the parts together. See `docs/file-formats.md`.

mod package;
mod write;
mod xml;

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufRead;
use std::rc::Rc;
use std::sync::Arc;

use crate::model::{Mesh, Model, Part, Placement, Slicer};
use crate::open::{Note, OpenError, Opened};
use crate::paint::{Filament, FilamentNumber, MOST_FILAMENTS, Paint, Spot};
use crate::plates::{self, PLATES_FILE};
use crate::progress::Progress;
use package::Package;
pub(crate) use write::{PlatesInFile, keeps_names_for_bambu, write};
use xml::{ColorAt, Contents, Damaged, Object, Project, Settings};

/// Where slicers describe the pieces of each object.
const BAMBU_PARTS: &str = "Metadata/model_settings.config";
const PRUSA_PARTS: &str = "Metadata/Slic3r_PE_model.config";

/// Where slicers keep the filaments and all other settings.
const BAMBU_PROJECT: &str = "Metadata/project_settings.config";
const PRUSA_PROJECT: &str = "Metadata/Slic3r_PE.config";

/// Repeated and nested objects let a tiny file describe an endless model, so
/// there has to be a limit somewhere.
const MOST_PARTS: usize = 10_000;
const MOST_STEPS: usize = 100_000;
const DEEPEST: usize = 32;

pub(crate) fn read(file: File, progress: &Progress) -> Result<Opened, OpenError> {
    let mut package = Package::open(file, progress.part(0.0, 0.8))?;
    let main = package.main_model()?;
    let mut settings = Settings::default();
    let mut slicer = None;
    for (name, owner) in [(BAMBU_PARTS, Slicer::Bambu), (PRUSA_PARTS, Slicer::Prusa)] {
        if package.contains(name) {
            slicer = Some(owner);
            package.read(name, |text| xml::read_settings(text, &mut settings))?;
        }
    }

    let mut colors = Colors::default();
    let mut printer = None;
    type Reader = fn(&mut dyn BufRead) -> Result<Project, Damaged>;
    for (name, reader, owner) in [
        (
            BAMBU_PROJECT,
            xml::read_bambu_project as Reader,
            Slicer::Bambu,
        ),
        (PRUSA_PROJECT, xml::read_prusa_project, Slicer::Prusa),
    ] {
        if !package.contains(name) {
            continue;
        }
        slicer = slicer.or(Some(owner));
        if colors.palette.is_empty() {
            match package.read(name, reader) {
                Ok(project) => {
                    colors.palette = project.filaments;
                    printer = project.printer;
                }
                // The shape is worth opening even without its colors.
                Err(OpenError::DamagedPiece(_)) => colors.are_unreadable = true,
                Err(error) => return Err(error),
            }
        }
    }
    colors.is_from_slicer = !colors.palette.is_empty();

    let mut assembly = Assembly {
        colors,
        package,
        settings,
        main: main.clone(),
        files: HashMap::new(),
        shapes: HashMap::new(),
        parts: Vec::new(),
        groups: Vec::new(),
        helpers: HashSet::new(),
        steps: 0,
        joining: progress.part(0.8, 1.0),
    };
    let contents = assembly.file(&main)?;
    for item in &contents.build {
        let file = item.file.as_ref().unwrap_or(&main);
        let name = assembly.name_of(file, item.object)?;
        assembly.groups.push(name);
        assembly.add(file, item.object, item.object, item.placement, 0)?;
    }

    let to_millimetres = Placement::scale(contents.millimetres_per_unit);
    for part in &mut assembly.parts {
        if contents.millimetres_per_unit != 1.0 {
            part.placement = part.placement.then(&to_millimetres);
        }
        let is_usable = part.bounds().is_none_or(|bounds| {
            bounds
                .min
                .iter()
                .chain(&bounds.max)
                .all(|value| value.is_finite())
        });
        if !is_usable {
            return Err(OpenError::DamagedPiece(main));
        }
    }

    let mut notes = Vec::new();
    if !assembly.helpers.is_empty() {
        notes.push(Note::HelpersLeftOut(assembly.helpers.len()));
    }
    if assembly
        .files
        .values()
        .any(|file| file.needs_unknown_feature)
    {
        notes.push(Note::UnknownFeature);
    }
    let mut colors = assembly.colors;
    // A slicer can use a filament that is missing from the list.
    let highest = assembly
        .parts
        .iter()
        .flat_map(|part| [part.filament, part.paint.as_ref().and_then(|p| p.highest())])
        .flatten()
        .max()
        .map_or(0, |number| usize::from(number.get()));
    if highest == 1 && colors.palette.is_empty() {
        // Everything has the same filament, and nothing says what it is.
        for part in &mut assembly.parts {
            part.filament = None;
            part.paint = None;
        }
    } else if highest > colors.palette.len() {
        colors.are_unreadable = true;
        let unknown = Filament {
            name: None,
            profile: None,
            color: xml::UNKNOWN_COLOR,
        };
        colors.palette.resize(highest, unknown);
    }
    let files = assembly.files.values();
    if colors.are_unreadable || files.into_iter().any(|file| file.has_unreadable_colors) {
        notes.push(Note::ColorsUnreadable);
    }
    if colors.are_simplified {
        notes.push(Note::ColorsSimplified);
    }
    let mut model = Model {
        parts: assembly.parts,
        palette: colors.palette,
        groups: assembly.groups,
        slicer,
        printer,
        plates: None,
    };
    // Plates that StowBench saved. A file that can't be read is opened
    // without them.
    if assembly.package.contains(PLATES_FILE)
        && let Ok(Some((plates, layout))) = assembly.package.read(PLATES_FILE, |text| {
            Ok(plates::from_text(&xml::small_file(text)?))
        })
    {
        // Back from the slicer's layout to StowBench's.
        let of_groups: Vec<_> = plates::group_middles(&model)
            .into_iter()
            .map(|middle| plates.plate_in(layout, middle?))
            .collect();
        let back: Vec<_> = plates::shifts(&plates, &of_groups, layout)
            .into_iter()
            .map(|[x, y]| [-x, -y])
            .collect();
        plates::shifted(&mut model, &back);
        model.plates = Some(plates);
    }
    Ok(Opened { model, notes })
}

/// One printable shape from an object's mesh.
#[derive(Clone)]
struct Shape {
    name: Option<String>,
    mesh: Arc<Mesh>,
    filament: Option<FilamentNumber>,
    paint: Option<Arc<Paint>>,
}

/// The palette, while it is being put together.
#[derive(Default)]
struct Colors {
    palette: Vec<Filament>,
    /// True if a slicer listed the filaments. Colors from elsewhere are then
    /// not used, because slicers ignore them too.
    is_from_slicer: bool,
    known: HashMap<ColorKey, FilamentNumber>,
    are_unreadable: bool,
    are_simplified: bool,
}

#[derive(PartialEq, Eq, Hash)]
enum ColorKey {
    /// An entry in a list of materials, by file, list and position.
    Material(String, u32, usize),
    /// Lists of plain colors can repeat the same one many times.
    Plain([u8; 3]),
}

impl Colors {
    /// Finds a color in the palette, or adds it.
    fn number(&mut self, file: &str, contents: &Contents, at: ColorAt) -> Option<FilamentNumber> {
        self.are_simplified |= at.is_blend;
        let entry = contents
            .color_lists
            .get(&at.list)
            .and_then(|list| Some((list.is_materials, list.entries.get(at.index)?)));
        let Some((is_material, filament)) = entry else {
            // A picture, a mixture, or a list that is not there
            self.are_unreadable = true;
            return None;
        };
        let key = if is_material {
            ColorKey::Material(file.to_owned(), at.list, at.index)
        } else {
            ColorKey::Plain(filament.color)
        };
        if let Some(&number) = self.known.get(&key) {
            return Some(number);
        }
        let number = if self.palette.len() < MOST_FILAMENTS.into() {
            self.palette.push(filament.clone());
            self.palette.len()
        } else {
            self.are_simplified = true;
            let distance = |other: &Filament| -> u32 {
                let pairs = other.color.iter().zip(filament.color);
                pairs.map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum()
            };
            let nearest = (0..self.palette.len()).min_by_key(|&i| distance(&self.palette[i]))?;
            nearest + 1
        };
        let number = FilamentNumber::new(number as u16)?;
        self.known.insert(key, number);
        Some(number)
    }
}

/// An object in one of the files in the archive.
type Address = (String, u32);

struct Assembly {
    colors: Colors,
    package: Package,
    settings: Settings,
    main: String,
    files: HashMap<String, Rc<Contents>>,
    /// Shapes that are ready, so that repeated objects share them.
    shapes: HashMap<Address, Vec<Shape>>,
    parts: Vec<Part>,
    /// One for each item in the build list.
    groups: Vec<Option<String>>,
    /// Shapes that are not printed, by object and position in it.
    helpers: HashSet<(Address, usize)>,
    steps: usize,
    joining: Progress,
}

impl Assembly {
    fn file(&mut self, name: &str) -> Result<Rc<Contents>, OpenError> {
        if let Some(contents) = self.files.get(name) {
            return Ok(Rc::clone(contents));
        }
        let contents = Rc::new(self.package.read(name, xml::read_model)?);
        self.files.insert(name.to_owned(), Rc::clone(&contents));
        Ok(contents)
    }

    /// The name of an object in the build list. Slicers keep their own names.
    fn name_of(&mut self, file: &str, id: u32) -> Result<Option<String>, OpenError> {
        let contents = self.file(file)?;
        let settings = self.settings.objects.get(&id);
        Ok(settings
            .and_then(|settings| settings.name.clone())
            .or_else(|| contents.objects.get(&id)?.name.clone()))
    }

    /// Adds an object, and everything inside it, to the list of parts.
    ///
    /// `top` is the object in the build list that this one belongs to.
    fn add(
        &mut self,
        file: &str,
        id: u32,
        top: u32,
        placement: Placement,
        depth: usize,
    ) -> Result<(), OpenError> {
        self.steps += 1;
        if self.steps > MOST_STEPS || self.parts.len() >= MOST_PARTS {
            return Err(OpenError::TooLarge);
        }
        let contents = self.file(file)?;
        let object = contents
            .objects
            .get(&id)
            .ok_or_else(|| OpenError::DamagedPiece(file.to_owned()))?;
        // An object that contains itself would never end.
        if depth > DEEPEST {
            return Err(OpenError::DamagedPiece(file.to_owned()));
        }

        // Bambu Studio describes the pieces of an object by their own numbers.
        let described = self
            .settings
            .objects
            .get(&top)
            .and_then(|settings| settings.pieces.get(&id))
            .cloned();
        if object.is_helper || described.as_ref().is_some_and(|piece| piece.is_helper) {
            self.helpers.insert(((file.to_owned(), id), 0));
            return Ok(());
        }

        if !object.triangles.is_empty() {
            let object_filament = self
                .settings
                .objects
                .get(&top)
                .and_then(|settings| settings.filament);
            // Slicers use the first filament for anything that has none.
            let first = self.colors.is_from_slicer.then_some(FilamentNumber::MIN);
            let group = self.groups.len() - 1;
            let group_name = self.groups[group].clone();
            for shape in self.shapes(file, id, &contents, object)? {
                let name = shape
                    .name
                    .or_else(|| described.as_ref().and_then(|piece| piece.name.clone()))
                    .or_else(|| object.name.clone())
                    .or_else(|| group_name.clone());
                self.parts.push(Part {
                    name: name.unwrap_or_default(),
                    mesh: shape.mesh,
                    placement,
                    group,
                    filament: described
                        .as_ref()
                        .and_then(|piece| piece.filament)
                        .or(shape.filament)
                        .or(object_filament)
                        .or(first),
                    paint: shape.paint,
                });
            }
        }
        for component in &object.components {
            let inner = component.placement.then(&placement);
            let file = component.file.as_deref().unwrap_or(file);
            self.add(file, component.object, top, inner, depth + 1)?;
        }
        Ok(())
    }

    fn shapes(
        &mut self,
        file: &str,
        id: u32,
        contents: &Contents,
        object: &Object,
    ) -> Result<Vec<Shape>, OpenError> {
        let address = (file.to_owned(), id);
        if let Some(shapes) = self.shapes.get(&address) {
            return Ok(shapes.clone());
        }
        let damaged = |error| match error {
            OpenError::TooLarge => error,
            _ => OpenError::DamagedPiece(file.to_owned()),
        };
        let joining = self.joining.clone();
        let mesh = |triangles: &[[u32; 3]]| {
            let corners = triangles
                .iter()
                .map(|triangle| triangle.map(|index| object.points[index as usize]));
            Mesh::from_file(corners, &joining).map(Arc::new)
        };

        let (color, paint) = self.paint(file, contents, object);
        let paint_on = |range: std::ops::Range<usize>| {
            let paint = paint.as_ref()?.part_of(range);
            (!paint.is_bare()).then(|| Arc::new(paint))
        };

        // PrusaSlicer joins the pieces of an object into one mesh, and
        // describes them by which triangles they use.
        let mut shapes = Vec::new();
        let settings = (file == self.main)
            .then(|| self.settings.objects.get(&id))
            .flatten();
        let ranges = settings.map_or(&[][..], |settings| &settings.ranges);
        let mut next = 0;
        let ranges_fit = ranges.iter().all(|range| {
            let fits = range.first == next && range.last >= range.first;
            next = range.last.saturating_add(1);
            fits
        }) && next == object.triangles.len();
        if ranges_fit {
            for (index, range) in ranges.iter().enumerate() {
                if range.piece.is_helper {
                    self.helpers.insert((address.clone(), index));
                    continue;
                }
                let object_name = settings.and_then(|settings| settings.name.clone());
                shapes.push(Shape {
                    name: match ranges.len() {
                        1 => object_name.or_else(|| range.piece.name.clone()),
                        _ => range.piece.name.clone(),
                    },
                    mesh: mesh(&object.triangles[range.first..=range.last]).map_err(damaged)?,
                    filament: range.piece.filament.or(color),
                    paint: paint_on(range.first..range.last + 1),
                });
            }
        } else {
            shapes.push(Shape {
                name: settings.and_then(|settings| settings.name.clone()),
                mesh: mesh(&object.triangles).map_err(damaged)?,
                filament: color,
                paint: paint_on(0..object.triangles.len()),
            });
        }
        self.shapes.insert(address, shapes.clone());
        Ok(shapes)
    }
    /// The color of a whole object, and the paint on it.
    fn paint(
        &mut self,
        file: &str,
        contents: &Contents,
        object: &Object,
    ) -> (Option<FilamentNumber>, Option<Paint>) {
        let uses_plain_colors = !self.colors.is_from_slicer && object.paint.is_empty();
        let colors = if uses_plain_colors {
            &object.colors[..]
        } else {
            &[]
        };
        let color = object
            .color
            .filter(|_| uses_plain_colors)
            .and_then(|at| self.colors.number(file, contents, at));
        if object.paint.is_empty() && colors.is_empty() {
            return (color, None);
        }
        let mut paint = Paint::bare(object.triangles.len());
        for (triangle, spot) in &object.paint {
            paint.set(*triangle, spot.clone());
        }
        for &(triangle, at) in colors {
            let number = self.colors.number(file, contents, at);
            paint.set(triangle, Spot::Whole(number));
        }
        (color, Some(paint))
    }
}
