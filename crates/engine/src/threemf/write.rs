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

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{self, Seek, Write};
use std::sync::Arc;

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::{BAMBU_PARTS, PRUSA_PARTS};
use crate::model::{Mesh, Model, Part, Placement, Slicer};
use crate::save::plain_name;

const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>
"#;
const LINKS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>
"#;
const START: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:slic3rpe="http://schemas.slic3r.org/3mf/2017/06">
<metadata name="Application">StowBench</metadata>
"#;

/// Files with more triangles than this could pass the 4 GB that a plain zip
/// can hold.
const LARGE: usize = 20_000_000;

pub(crate) fn write(
    model: &Model,
    slicer: Option<Slicer>,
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
    let settings = write_model(model, slicer, &mut text)?;
    let mut archive = text.into_inner().map_err(io::IntoInnerError::into_error)?;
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
    }
    archive.finish()?;
    Ok(())
}

/// Writes the main file. Returns what to say about the parts in the slicer's
/// own file.
fn write_model(model: &Model, slicer: Option<Slicer>, file: &mut impl Write) -> io::Result<String> {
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

    file.write_all(START.as_bytes())?;
    if slicer == Some(Slicer::Prusa) {
        // Otherwise PrusaSlicer changes how copies are placed.
        writeln!(file, r#"<metadata name="slic3rpe:Version3mf">1</metadata>"#)?;
    }
    writeln!(file, "<resources>")?;
    let mut objects = Objects {
        file,
        last: 0,
        written: HashMap::new(),
    };
    let mut build = String::new();
    let mut settings = String::new();
    for (parts, name) in groups.iter().zip(&model.groups) {
        let (object, placement) = match parts[..] {
            [] => continue,
            [part] => {
                let name = name_of(part);
                let (object, is_new) = objects.shared(&part.mesh, &name)?;
                if is_new && slicer == Some(Slicer::Prusa) {
                    let pieces = [(name.clone(), part.mesh.triangles().len())];
                    settings += &prusa_settings(object, &name, &pieces);
                }
                (object, part.placement)
            }
            [first, ..] => {
                let name = name.as_deref().map_or_else(|| name_of(first), plain_name);
                let object = if slicer == Some(Slicer::Prusa) {
                    let object = objects.joined(&name, parts)?;
                    let pieces: Vec<_> = parts
                        .iter()
                        .map(|part| (name_of(part), part.mesh.triangles().len()))
                        .collect();
                    settings += &prusa_settings(object, &name, &pieces);
                    object
                } else {
                    let mut pieces = Vec::with_capacity(parts.len());
                    for part in parts {
                        let name = name_of(part);
                        let (object, _) = objects.shared(&part.mesh, &name)?;
                        pieces.push((object, name, part.placement));
                    }
                    let object = objects.group(&name, &pieces)?;
                    settings += &bambu_settings(object, &name, &pieces);
                    object
                };
                (object, Placement::IDENTITY)
            }
        };
        let transform = transform(&placement);
        let _ = writeln!(build, r#"<item objectid="{object}"{transform}/>"#);
    }
    write!(
        objects.file,
        "</resources>\n<build>\n{build}</build>\n</model>\n"
    )?;
    Ok(settings)
}

/// Pieces are given by name and number of triangles.
fn prusa_settings(object: u32, name: &str, pieces: &[(String, usize)]) -> String {
    let mut text = format!(
        "<object id=\"{object}\" instances_count=\"1\">\n<metadata type=\"object\" key=\"name\" value=\"{}\"/>\n",
        escaped(name)
    );
    let mut first = 0;
    for (name, count) in pieces {
        let _ = writeln!(
            text,
            r#"<volume firstid="{first}" lastid="{}"><metadata type="volume" key="name" value="{}"/><metadata type="volume" key="volume_type" value="ModelPart"/></volume>"#,
            first + count - 1,
            escaped(name)
        );
        first += count;
    }
    text + "</object>\n"
}

fn bambu_settings(object: u32, name: &str, pieces: &[(u32, String, Placement)]) -> String {
    let mut text = format!(
        "<object id=\"{object}\">\n<metadata key=\"name\" value=\"{}\"/>\n",
        escaped(name)
    );
    for (piece, name, _) in pieces {
        let _ = writeln!(
            text,
            r#"<part id="{piece}" subtype="normal_part"><metadata key="name" value="{}"/></part>"#,
            escaped(name)
        );
    }
    text + "</object>\n"
}

struct Objects<'a, W> {
    file: &'a mut W,
    /// The number of the last object.
    last: u32,
    /// The meshes that are in the file, by shape and name.
    written: HashMap<(*const Mesh, String), u32>,
}

impl<W: Write> Objects<'_, W> {
    fn start(&mut self, name: &str) -> io::Result<u32> {
        self.last += 1;
        let id = self.last;
        write!(self.file, r#"<object id="{id}" type="model""#)?;
        if !name.is_empty() {
            write!(self.file, r#" name="{}""#, escaped(name))?;
        }
        writeln!(self.file, ">")?;
        Ok(id)
    }

    /// Writes a mesh, unless it is there already with the same name. Returns
    /// its number, and whether it is new.
    fn shared(&mut self, mesh: &Arc<Mesh>, name: &str) -> io::Result<(u32, bool)> {
        let key = (Arc::as_ptr(mesh), name.to_owned());
        if let Some(&id) = self.written.get(&key) {
            return Ok((id, false));
        }
        let id = self.start(name)?;
        self.written.insert(key, id);
        let triangles = mesh.triangles().iter().copied();
        self.mesh(mesh.points().iter().copied(), triangles)?;
        Ok((id, true))
    }

    /// Writes parts as one mesh, each where it sits in the model.
    fn joined(&mut self, name: &str, parts: &[&Part]) -> io::Result<u32> {
        let id = self.start(name)?;
        let points = parts.iter().flat_map(|part| {
            let points = part.mesh.points().iter();
            points.map(|&point| part.placement.apply(point))
        });
        let mut next = 0_u64;
        let firsts: Vec<_> = parts
            .iter()
            .map(|part| {
                let first = next;
                next += part.mesh.points().len() as u64;
                first
            })
            .collect();
        if next > u64::from(u32::MAX) {
            return Err(io::Error::other("too many points in one group"));
        }
        let triangles = parts.iter().zip(firsts).flat_map(|(part, first)| {
            let triangles = part.facing_triangles();
            triangles.map(move |triangle| triangle.map(|index| index + first as u32))
        });
        self.mesh(points, triangles)?;
        Ok(id)
    }

    /// Writes the rest of an object that is a mesh.
    fn mesh(
        &mut self,
        points: impl Iterator<Item = [f32; 3]>,
        triangles: impl Iterator<Item = [u32; 3]>,
    ) -> io::Result<()> {
        writeln!(self.file, "<mesh><vertices>")?;
        for [x, y, z] in points {
            writeln!(self.file, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#)?;
        }
        writeln!(self.file, "</vertices><triangles>")?;
        for [a, b, c] in triangles {
            writeln!(self.file, r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#)?;
        }
        writeln!(self.file, "</triangles></mesh></object>")
    }

    fn group(&mut self, name: &str, pieces: &[(u32, String, Placement)]) -> io::Result<u32> {
        let id = self.start(name)?;
        writeln!(self.file, "<components>")?;
        for (object, _, placement) in pieces {
            let transform = transform(placement);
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
