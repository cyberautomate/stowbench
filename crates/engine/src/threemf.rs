//! Reads 3MF files.
//!
//! A 3MF is a zip archive of XML files. The main one lists objects, and a
//! build list that says which objects to print and where. An object is either
//! a mesh or a group of other objects, which may be in other files in the
//! archive. Slicers add their own files with names and settings.
//!
//! [`package`] unpacks the archive safely, [`xml`] reads the files in it, and
//! this module puts the parts together. See `docs/file-formats.md`.

mod package;
mod xml;

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::rc::Rc;
use std::sync::Arc;

use crate::model::{Mesh, Model, Part, Placement};
use crate::open::{Note, OpenError, Opened};
use package::Package;
use xml::{Contents, Object, Settings};

/// Repeated and nested objects let a tiny file describe an endless model, so
/// there has to be a limit somewhere.
const MOST_PARTS: usize = 10_000;
const MOST_STEPS: usize = 100_000;
const DEEPEST: usize = 32;

pub(crate) fn read(file: File) -> Result<Opened, OpenError> {
    let mut package = Package::open(file)?;
    let main = package.main_model()?;
    let mut settings = Settings::default();
    for name in [
        // Bambu Studio and OrcaSlicer
        "Metadata/model_settings.config",
        // PrusaSlicer
        "Metadata/Slic3r_PE_model.config",
    ] {
        if package.contains(name) {
            package.read(name, |text| xml::read_settings(text, &mut settings))?;
        }
    }

    let mut assembly = Assembly {
        package,
        settings,
        main: main.clone(),
        files: HashMap::new(),
        shapes: HashMap::new(),
        parts: Vec::new(),
        helpers: HashSet::new(),
        steps: 0,
    };
    let contents = assembly.file(&main)?;
    for item in &contents.build {
        let file = item.file.as_ref().unwrap_or(&main);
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
    Ok(Opened {
        model: Model {
            parts: assembly.parts,
        },
        notes,
    })
}

/// One printable shape from an object's mesh.
#[derive(Clone)]
struct Shape {
    name: Option<String>,
    mesh: Arc<Mesh>,
}

/// An object in one of the files in the archive.
type Address = (String, u32);

struct Assembly {
    package: Package,
    settings: Settings,
    main: String,
    files: HashMap<String, Rc<Contents>>,
    /// Shapes that are ready, so that repeated objects share them.
    shapes: HashMap<Address, Vec<Shape>>,
    parts: Vec<Part>,
    /// Shapes that are not printed, by object and position in it.
    helpers: HashSet<(Address, usize)>,
    steps: usize,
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
            let object_name = self
                .settings
                .objects
                .get(&top)
                .and_then(|settings| settings.name.clone());
            for shape in self.shapes(file, id, object)? {
                let name = shape
                    .name
                    .or_else(|| described.as_ref().and_then(|piece| piece.name.clone()))
                    .or_else(|| object.name.clone())
                    .or_else(|| object_name.clone());
                self.parts.push(Part {
                    name: name.unwrap_or_default(),
                    mesh: shape.mesh,
                    placement,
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

    fn shapes(&mut self, file: &str, id: u32, object: &Object) -> Result<Vec<Shape>, OpenError> {
        let address = (file.to_owned(), id);
        if let Some(shapes) = self.shapes.get(&address) {
            return Ok(shapes.clone());
        }
        let damaged = |error| match error {
            OpenError::TooLarge => error,
            _ => OpenError::DamagedPiece(file.to_owned()),
        };
        let mesh = |triangles: &[[u32; 3]]| {
            let corners = triangles
                .iter()
                .map(|triangle| triangle.map(|index| object.points[index as usize]));
            Mesh::from_file(corners).map(Arc::new)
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
                });
            }
        } else {
            shapes.push(Shape {
                name: settings.and_then(|settings| settings.name.clone()),
                mesh: mesh(&object.triangles).map_err(damaged)?,
            });
        }
        self.shapes.insert(address, shapes.clone());
        Ok(shapes)
    }
}
