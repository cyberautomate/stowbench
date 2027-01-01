//! Writes 3MF files.
//!
//! Each group of parts becomes one object to print, and a shape that is used
//! in several places is stored once.
//!
//! The standard way to store a group is as an object made of components. Bambu
//! Studio and OrcaSlicer understand that, but take the names of the parts from
//! a file of their own. PrusaSlicer turns components into separate objects,
//! and drops each one onto the bed. So for PrusaSlicer the parts are joined
//! into one mesh, with a file that says which triangles belong to which part.
//!
//! Slicers also have their own ways to store colors. See
//! `docs/file-formats.md`.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{self, Seek, Write};
use std::sync::Arc;

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::xml::name_of_profile;
use super::{BAMBU_PARTS, BAMBU_PROJECT, PRUSA_PARTS, PRUSA_PROJECT};
use crate::model::{Mesh, Model, Part, Placement, Plates, Printer, Slicer};
use crate::paint::{Filament, FilamentNumber, Paint};
use crate::plates::{self, Layout, PLATES_FILE};
use crate::save::plain_name;

const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>
"#;
const LINKS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>
"#;
const START: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:slic3rpe="http://schemas.slic3r.org/3mf/2017/06">
"#;
/// Bambu Studio and OrcaSlicer leave out the filament colors of a file unless
/// it says that Bambu Studio made it. With this version, neither of them says
/// that the file is too old or too new.
const AS_BAMBU: &str = r#"<!-- Saved by StowBench, in the form that Bambu Studio 2 uses. -->
<metadata name="Application">BambuStudio-02.00.00.00</metadata>
"#;
const AS_ITSELF: &str = r#"<metadata name="Application">StowBench</metadata>
"#;

/// The number of the list of colors, in a file that is not for one slicer.
const COLORS: u32 = 1;

/// Files with more triangles than this could pass the 4 GB that a plain zip
/// can hold.
const LARGE: usize = 20_000_000;

/// The print plates of a model, as they go into a file.
pub(crate) struct PlatesInFile {
    pub plates: Plates,
    /// The plate of each group, if it is on one.
    pub of_groups: Vec<Option<usize>>,
    /// How the plates are laid out in the file. Groups are moved from
    /// StowBench's layout to this one as they are written.
    pub layout: Layout,
}

pub(crate) fn write(
    model: &Model,
    slicer: Option<Slicer>,
    plates: Option<&PlatesInFile>,
    file: &mut (impl Write + Seek),
) -> io::Result<()> {
    let options = SimpleFileOptions::default()
        // Higher levels take much longer and hardly make the file smaller.
        .compression_level(Some(3))
        .large_file(model.triangle_count() > LARGE);
    let mut archive = ZipWriter::new(file);
    archive.start_file("[Content_Types].xml", options)?;
    archive.write_all(TYPES.as_bytes())?;
    archive.start_file("_rels/.rels", options)?;
    archive.write_all(LINKS.as_bytes())?;
    archive.start_file("3D/3dmodel.model", options)?;
    let mut text = io::BufWriter::with_capacity(1 << 16, archive);
    let settings = write_model(model, slicer, plates, &mut text)?;
    let mut archive = text.into_inner().map_err(io::IntoInnerError::into_error)?;
    if let Some(plates) = plates {
        archive.start_file(PLATES_FILE, options)?;
        archive.write_all(plates::to_text(&plates.plates, plates.layout).as_bytes())?;
    }
    if let Some(slicer) = slicer {
        let name = match slicer {
            Slicer::Bambu => BAMBU_PARTS,
            Slicer::Prusa => PRUSA_PARTS,
        };
        archive.start_file(name, options)?;
        write!(
            archive,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n{settings}</config>\n"
        )?;
        if !model.palette.is_empty() {
            let (name, project) = match slicer {
                Slicer::Bambu => (BAMBU_PROJECT, bambu_project(model)),
                Slicer::Prusa => (PRUSA_PROJECT, prusa_project(&model.palette)),
            };
            archive.start_file(name, options)?;
            archive.write_all(project.as_bytes())?;
        }
    }
    archive.finish()?;
    Ok(())
}

/// Writes the main file. Returns what to say about the parts in the slicer's
/// own file.
fn write_model(
    model: &Model,
    slicer: Option<Slicer>,
    plates: Option<&PlatesInFile>,
    file: &mut impl Write,
) -> io::Result<String> {
    let shifts = plates.map_or_else(Vec::new, |plates| {
        plates::shifts(&plates.plates, &plates.of_groups, plates.layout)
    });
    // For Bambu Studio and OrcaSlicer: the object and its copy number of each
    // group, by plate.
    let mut on_plates: Vec<Vec<(u32, usize)>> =
        vec![Vec::new(); plates.map_or(0, |plates| plates.plates.count)];
    let mut copies: HashMap<u32, usize> = HashMap::new();
    let mut groups = vec![Vec::new(); model.groups.len()];
    for part in &model.parts {
        groups[part.group].push(part);
    }
    let names: HashSet<_> = model
        .parts
        .iter()
        .map(|part| (Arc::as_ptr(&part.mesh), part.name.as_str()))
        .collect();
    // Copies of a part were numbered when the file was opened. Without the
    // number they are the same object again, and can be stored once.
    let name_of = |part: &Part| -> String {
        let original = part.name.rsplit_once(" (").and_then(|(name, number)| {
            number.strip_suffix(')')?.parse::<usize>().ok()?;
            names
                .contains(&(Arc::as_ptr(&part.mesh), name))
                .then_some(name)
        });
        plain_name(original.unwrap_or(&part.name))
    };

    let has_colors = !model.palette.is_empty();
    file.write_all(START.as_bytes())?;
    let maker = if has_colors && slicer == Some(Slicer::Bambu) {
        AS_BAMBU
    } else {
        AS_ITSELF
    };
    file.write_all(maker.as_bytes())?;
    if slicer == Some(Slicer::Prusa) {
        // Otherwise PrusaSlicer changes how copies are placed.
        writeln!(file, r#"<metadata name="slic3rpe:Version3mf">1</metadata>"#)?;
    }
    writeln!(file, "<resources>")?;
    let lists_colors = has_colors && slicer.is_none();
    if lists_colors {
        write_colors(&model.palette, file)?;
    }
    let mut objects = Objects {
        file,
        slicer,
        last: if lists_colors { COLORS } else { 0 },
        written: HashMap::new(),
    };
    let mut build = String::new();
    let mut settings = String::new();
    for (group, (parts, name)) in groups.iter().zip(&model.groups).enumerate() {
        let (object, placement) = match parts[..] {
            [] => continue,
            [part] => {
                let name = name_of(part);
                let (object, is_new) = objects.shared(part, &name)?;
                if is_new {
                    settings += &match slicer {
                        Some(Slicer::Bambu) => {
                            bambu_settings(object, &name, &[(object, name.clone(), part)])
                        }
                        Some(Slicer::Prusa) => {
                            prusa_settings(object, &name, &[(name.clone(), part)])
                        }
                        None => String::new(),
                    };
                }
                (object, part.placement)
            }
            [first, ..] => {
                let name = name.as_deref().map_or_else(|| name_of(first), plain_name);
                let object = if slicer == Some(Slicer::Prusa) {
                    let object = objects.joined(&name, parts)?;
                    let pieces: Vec<_> = parts.iter().map(|&part| (name_of(part), part)).collect();
                    settings += &prusa_settings(object, &name, &pieces);
                    object
                } else {
                    let mut pieces = Vec::with_capacity(parts.len());
                    for &part in parts {
                        let name = name_of(part);
                        let (object, _) = objects.shared(part, &name)?;
                        pieces.push((object, name, part));
                    }
                    let object = objects.group(&name, &pieces)?;
                    settings += &bambu_settings(object, &name, &pieces);
                    object
                };
                (object, Placement::IDENTITY)
            }
        };
        let placement = match shifts.get(group) {
            Some(&[x, y]) if x != 0.0 || y != 0.0 => {
                placement.then(&Placement::shift([x as f32, y as f32, 0.0]))
            }
            _ => placement,
        };
        let transform = transform(&placement);
        let _ = writeln!(build, r#"<item objectid="{object}"{transform}/>"#);
        let copy = copies.entry(object).or_default();
        let plate = plates.and_then(|plates| plates.of_groups.get(group).copied().flatten());
        if let Some(list) = plate.and_then(|plate| on_plates.get_mut(plate)) {
            list.push((object, *copy));
        }
        *copy += 1;
    }
    if slicer == Some(Slicer::Bambu) {
        settings += &bambu_plates(&on_plates);
    }
    write!(
        objects.file,
        "</resources>\n<build>\n{build}</build>\n</model>\n"
    )?;
    Ok(settings)
}

fn prusa_settings(object: u32, name: &str, pieces: &[(String, &Part)]) -> String {
    let mut text = format!(
        "<object id=\"{object}\" instances_count=\"1\">\n<metadata type=\"object\" key=\"name\" value=\"{}\"/>\n",
        escaped(name)
    );
    let mut first = 0;
    for (name, part) in pieces {
        let count = part.mesh.triangles().len();
        let filament = filament_setting(r#"type="volume" "#, part);
        let _ = writeln!(
            text,
            r#"<volume firstid="{first}" lastid="{}"><metadata type="volume" key="name" value="{}"/><metadata type="volume" key="volume_type" value="ModelPart"/>{filament}</volume>"#,
            first + count - 1,
            escaped(name)
        );
        first += count;
    }
    text + "</object>\n"
}

/// The filament of a part, in a slicer's list of parts.
fn filament_setting(kind: &str, part: &Part) -> String {
    part.filament.map_or(String::new(), |number| {
        format!(r#"<metadata {kind}key="extruder" value="{number}"/>"#)
    })
}

fn bambu_settings(object: u32, name: &str, pieces: &[(u32, String, &Part)]) -> String {
    let mut text = format!(
        "<object id=\"{object}\">\n<metadata key=\"name\" value=\"{}\"/>\n",
        escaped(name)
    );
    for (piece, name, part) in pieces {
        let filament = filament_setting("", part);
        let _ = writeln!(
            text,
            r#"<part id="{piece}" subtype="normal_part"><metadata key="name" value="{}"/>{filament}</part>"#,
            escaped(name)
        );
    }
    text + "</object>\n"
}

/// The plates for Bambu Studio and OrcaSlicer, each with what is on it. They
/// use the list to know how many plates there are. Which plate a part is on
/// follows from where it sits.
fn bambu_plates(on_plates: &[Vec<(u32, usize)>]) -> String {
    let mut text = String::new();
    let mut identity = 0;
    for (plate, objects) in on_plates.iter().enumerate() {
        let _ = writeln!(
            text,
            "<plate>\n<metadata key=\"plater_id\" value=\"{}\"/>\n<metadata key=\"plater_name\" value=\"\"/>\n<metadata key=\"locked\" value=\"false\"/>",
            plate + 1
        );
        for (object, copy) in objects {
            identity += 1;
            let _ = writeln!(
                text,
                "<model_instance>\n<metadata key=\"object_id\" value=\"{object}\"/>\n<metadata key=\"instance_id\" value=\"{copy}\"/>\n<metadata key=\"identify_id\" value=\"{identity}\"/>\n</model_instance>"
            );
        }
        text += "</plate>\n";
    }
    text
}

/// Lists the filaments in the standard way.
fn write_colors(palette: &[Filament], file: &mut impl Write) -> io::Result<()> {
    writeln!(file, r#"<basematerials id="{COLORS}">"#)?;
    for (index, filament) in palette.iter().enumerate() {
        let name = filament.name.as_deref().map(plain_name);
        let name = name.unwrap_or_else(|| format!("Filament {}", index + 1));
        let (name, color) = (escaped(&name), hex(filament.color));
        writeln!(file, r#"<base name="{name}" displaycolor="{color}"/>"#)?;
    }
    writeln!(file, "</basematerials>")
}

/// The full name of the profile that Bambu Studio and OrcaSlicer will use for
/// each filament.
fn bambu_profiles(model: &Model) -> Vec<&str> {
    let palette = model.palette.iter();
    let any_profile = match &model.printer {
        Some(_) => palette
            .clone()
            .find_map(|filament| filament.profile.as_deref()),
        None => Some("Bambu PLA Basic @BBL P1S 0.4 nozzle"),
    };
    palette
        .map(|filament| {
            let own = filament.profile.as_deref();
            let own = own.filter(|_| model.printer.is_some());
            own.or(any_profile).unwrap_or_default()
        })
        .collect()
}

/// True if a file for Bambu Studio and OrcaSlicer has the same filament names.
/// They only know the names of profiles.
pub fn keeps_names_for_bambu(model: &Model) -> bool {
    let profiles = bambu_profiles(model);
    let mut filaments = model.palette.iter().zip(profiles);
    filaments.all(|(filament, profile)| {
        filament.name.is_none() || filament.name == name_of_profile(profile)
    })
}

/// The settings that make Bambu Studio and OrcaSlicer show the right colors.
///
/// Both need to know a printer and its filaments. They look up everything
/// that is not in the file by the names in it.
fn bambu_project(model: &Model) -> String {
    let palette = &model.palette;
    let default_printer = Printer {
        name: "Bambu Lab P1S 0.4 nozzle".to_owned(),
        process: "0.20mm Standard @BBL X1C".to_owned(),
        plate: None,
    };
    let printer = model.printer.as_ref().unwrap_or(&default_printer);
    let profiles = bambu_profiles(model);
    let colors: Vec<_> = palette.iter().map(|filament| hex(filament.color)).collect();
    let count = palette.len();
    let numbers: Vec<_> = (1..=count).map(|number| number.to_string()).collect();
    let mut project = serde_json::json!({
        "from": "project",
        "name": "project_settings",
        "version": "02.00.00.00",
        "printer_settings_id": printer.name,
        "print_settings_id": printer.process,
        "filament_settings_id": profiles,
        "filament_colour": colors,
        // Every setting is what the names above say it is.
        "different_settings_to_system": vec![""; count + 2],
        // The slicers count the filaments by these lists.
        "filament_diameter": vec!["1.75"; count],
        "filament_self_index": numbers,
        "filament_extruder_variant": vec!["Direct Drive Standard"; count],
    });
    if let Some(plate) = &printer.plate {
        project["curr_bed_type"] = plate.as_str().into();
    }
    format!("{project:#}\n")
}

/// The settings that make PrusaSlicer show the right colors: a printer that
/// can change between this many filaments.
fn prusa_project(palette: &[Filament]) -> String {
    let colors: Vec<_> = palette.iter().map(|filament| hex(filament.color)).collect();
    let colors = colors.join(";");
    let nozzles = vec!["0.4"; palette.len()].join(",");
    let diameters = vec!["1.75"; palette.len()].join(",");
    format!(
        "; generated by StowBench\n\n; extruder_colour = {colors}\n; filament_colour = {colors}\n; filament_diameter = {diameters}\n; nozzle_diameter = {nozzles}\n; single_extruder_multi_material = 1\n"
    )
}

fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02X}{green:02X}{blue:02X}")
}

struct Objects<'a, W> {
    file: &'a mut W,
    /// The number of the last object.
    last: u32,
    slicer: Option<Slicer>,
    /// The meshes that are in the file.
    written: HashMap<Known, u32>,
}

/// What makes an object different from others: its shape, its paint, its
/// filament and its name.
type Known = (
    *const Mesh,
    Option<*const Paint>,
    Option<FilamentNumber>,
    String,
);

impl<W: Write> Objects<'_, W> {
    /// Starts an object. `filament` is only needed if no slicer lists it.
    fn start(&mut self, name: &str, filament: Option<FilamentNumber>) -> io::Result<u32> {
        self.last += 1;
        let id = self.last;
        write!(self.file, r#"<object id="{id}" type="model""#)?;
        if !name.is_empty() {
            write!(self.file, r#" name="{}""#, escaped(name))?;
        }
        if let (None, Some(number)) = (self.slicer, filament) {
            let index = number.get() - 1;
            write!(self.file, r#" pid="{COLORS}" pindex="{index}""#)?;
        }
        writeln!(self.file, ">")?;
        Ok(id)
    }

    /// Writes the mesh of a part, unless it is there already with the same
    /// name and colors. Returns its number, and whether it is new.
    fn shared(&mut self, part: &Part, name: &str) -> io::Result<(u32, bool)> {
        let key = (
            Arc::as_ptr(&part.mesh),
            part.paint.as_ref().map(Arc::as_ptr),
            part.filament,
            name.to_owned(),
        );
        if let Some(&id) = self.written.get(&key) {
            return Ok((id, false));
        }
        let id = self.start(name, part.filament)?;
        self.written.insert(key, id);
        writeln!(self.file, "<mesh><vertices>")?;
        for &point in part.mesh.points() {
            self.point(point)?;
        }
        writeln!(self.file, "</vertices><triangles>")?;
        for (index, &triangle) in part.mesh.triangles().iter().enumerate() {
            self.triangle(triangle, part, index, false)?;
        }
        writeln!(self.file, "</triangles></mesh></object>")?;
        Ok((id, true))
    }

    /// Writes parts as one mesh, each where it sits in the model.
    fn joined(&mut self, name: &str, parts: &[&Part]) -> io::Result<u32> {
        let points: usize = parts.iter().map(|part| part.mesh.points().len()).sum();
        if u32::try_from(points).is_err() {
            return Err(io::Error::other("too many points in one group"));
        }
        let id = self.start(name, None)?;
        writeln!(self.file, "<mesh><vertices>")?;
        for part in parts {
            for &point in part.mesh.points() {
                self.point(part.placement.apply(point))?;
            }
        }
        writeln!(self.file, "</vertices><triangles>")?;
        let mut first = 0;
        for part in parts {
            let is_mirrored = part.placement.is_mirrored();
            for (index, triangle) in part.facing_triangles().enumerate() {
                let triangle = triangle.map(|point| point + first);
                self.triangle(triangle, part, index, is_mirrored)?;
            }
            first += part.mesh.points().len() as u32;
        }
        writeln!(self.file, "</triangles></mesh></object>")?;
        Ok(id)
    }

    fn point(&mut self, [x, y, z]: [f32; 3]) -> io::Result<()> {
        writeln!(self.file, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#)
    }

    /// Writes a triangle and its paint. `index` is its place in the part, and
    /// `is_turned` says that its corners go the other way around there.
    fn triangle(
        &mut self,
        [a, b, c]: [u32; 3],
        part: &Part,
        index: usize,
        is_turned: bool,
    ) -> io::Result<()> {
        write!(self.file, r#"<triangle v1="{a}" v2="{b}" v3="{c}""#)?;
        if let Some(paint) = &part.paint {
            let mut spot = paint.spot(index);
            if is_turned {
                spot = spot.turned_around();
            }
            match self.slicer {
                Some(slicer) => {
                    let name = match slicer {
                        Slicer::Bambu => "paint_color",
                        Slicer::Prusa => "slic3rpe:mmu_segmentation",
                    };
                    if let Some(text) = spot.to_slicer() {
                        write!(self.file, r#" {name}="{text}""#)?;
                    }
                }
                None => {
                    if let Some(number) = spot.main_filament() {
                        let index = number.get() - 1;
                        write!(self.file, r#" pid="{COLORS}" p1="{index}""#)?;
                    }
                }
            }
        }
        writeln!(self.file, "/>")
    }

    fn group(&mut self, name: &str, pieces: &[(u32, String, &Part)]) -> io::Result<u32> {
        let id = self.start(name, None)?;
        writeln!(self.file, "<components>")?;
        for (object, _, part) in pieces {
            let transform = transform(&part.placement);
            writeln!(self.file, r#"<component objectid="{object}"{transform}/>"#)?;
        }
        writeln!(self.file, "</components></object>")?;
        Ok(id)
    }
}

/// The attribute that places an object, or nothing if it stays where it is.
fn transform(placement: &Placement) -> String {
    if *placement == Placement::IDENTITY {
        return String::new();
    }
    // See `placed` in `xml.rs`, which does the opposite.
    let values = (0..4).flat_map(|column| placement.0.map(|row| row[column].to_string()));
    let values: Vec<_> = values.collect();
    format!(r#" transform="{}""#, values.join(" "))
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
