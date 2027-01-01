//! Reads the XML files inside a 3MF.

use std::collections::HashMap;
use std::io::{BufRead, Read};
use std::str::FromStr;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::model::{Placement, Printer};
use crate::paint::{Filament, FilamentNumber, MOST_FILAMENTS, Spot};

/// The file is not what it should be. The caller knows which file it is.
#[derive(Debug)]
pub struct Damaged;

/// What one model file in the archive holds.
pub struct Contents {
    pub objects: HashMap<u32, Object>,
    pub build: Vec<Placed>,
    pub millimetres_per_unit: f64,
    pub needs_unknown_feature: bool,
    /// Lists of colors that are not tied to a slicer.
    pub color_lists: HashMap<u32, ColorList>,
    pub has_unreadable_colors: bool,
}

pub struct ColorList {
    /// True if the entries are materials. Two materials can have the same
    /// color, and are still different.
    pub is_materials: bool,
    pub entries: Vec<Filament>,
}

#[derive(Default)]
pub struct Object {
    pub name: Option<String>,
    /// True if the object only guides the slicer, and is not printed.
    pub is_helper: bool,
    pub points: Vec<[f32; 3]>,
    /// Every number is a position in `points`.
    pub triangles: Vec<[u32; 3]>,
    /// Paint from a slicer, for the triangles that have any.
    pub paint: Vec<(usize, Spot)>,
    /// Colors that are not tied to a slicer, for the triangles that have any.
    pub colors: Vec<(usize, ColorAt)>,
    /// The color of the triangles that have none of their own.
    pub color: Option<ColorAt>,
    pub components: Vec<Placed>,
}

/// A place in one of the lists of colors.
#[derive(Clone, Copy, PartialEq)]
pub struct ColorAt {
    pub list: u32,
    pub index: usize,
    /// True if the three corners have different colors.
    pub is_blend: bool,
}

/// An object that is used somewhere.
pub struct Placed {
    /// The file the object is in, if it is not this one.
    pub file: Option<String>,
    pub object: u32,
    pub placement: Placement,
}

/// Names and roles from the settings files that slicers add.
#[derive(Default)]
pub struct Settings {
    pub objects: HashMap<u32, ObjectSettings>,
}

#[derive(Default)]
pub struct ObjectSettings {
    pub name: Option<String>,
    pub filament: Option<FilamentNumber>,
    /// Pieces that are objects themselves, by number.
    pub pieces: HashMap<u32, Piece>,
    /// Pieces that are a range of the object's triangles.
    pub ranges: Vec<Range>,
}

#[derive(Clone, Default)]
pub struct Piece {
    pub name: Option<String>,
    pub filament: Option<FilamentNumber>,
    pub is_helper: bool,
}

pub struct Range {
    pub first: usize,
    /// The last triangle in the piece, not the one after it.
    pub last: usize,
    pub piece: Piece,
}

/// Extensions to 3MF that either do not change the shape, or are understood.
const KNOWN_FEATURES: [&str; 5] = [
    // Parts in separate files
    "http://schemas.microsoft.com/3dmanufacturing/production/2015/06",
    // Colors and materials
    "http://schemas.microsoft.com/3dmanufacturing/material/2015/02",
    // Layers that are already sliced, beside the normal shape
    "http://schemas.microsoft.com/3dmanufacturing/slice/2015/07",
    // Named groups of triangles
    "http://schemas.microsoft.com/3dmanufacturing/trianglesets/2021/07",
    "http://schemas.bambulab.com/package/2021",
];

/// Reads a `.model` file.
pub fn read_model(text: &mut dyn BufRead) -> Result<Contents, Damaged> {
    let mut contents = Contents {
        objects: HashMap::new(),
        build: Vec::new(),
        millimetres_per_unit: 1.0,
        needs_unknown_feature: false,
        color_lists: HashMap::new(),
        has_unreadable_colors: false,
    };
    let mut color_list: Option<(u32, ColorList)> = None;
    // Extensions reuse words such as "vertex", with a different prefix.
    let mut prefix: Option<String> = None;
    let mut object: Option<(u32, Object)> = None;
    let mut finished = false;

    each_tag(text, |tag, kind| {
        let is_core =
            |tag: &BytesStart| tag.name().prefix().map(|p| p.as_ref().to_owned()) == prefix;
        if kind == Tag::End {
            match tag.local_name().as_ref() {
                "object" if is_core(tag) => {
                    if let Some((id, object)) = object.take() {
                        contents.objects.insert(id, checked(object)?);
                    }
                }
                "basematerials" | "colorgroup" => {
                    if let Some((id, list)) = color_list.take() {
                        contents.color_lists.insert(id, list);
                    }
                }
                "model" => finished = true,
                _ => {}
            }
            return Ok(());
        }
        match tag.local_name().as_ref() {
            "model" => {
                prefix = tag.name().prefix().map(|p| p.as_ref().to_owned());
                contents.millimetres_per_unit = match text_of(tag, "unit")?.as_deref() {
                    None | Some("millimeter") => 1.0,
                    Some("micron") => 0.001,
                    Some("centimeter") => 10.0,
                    Some("meter") => 1000.0,
                    Some("inch") => 25.4,
                    Some("foot") => 304.8,
                    Some(_) => return Err(Damaged),
                };
                contents.needs_unknown_feature = needs_unknown_feature(tag)?;
                finished = kind == Tag::Empty;
            }
            // Lists of colors, in the standard and in its materials extension
            name @ ("basematerials" | "colorgroup") if kind == Tag::Start => {
                let list = ColorList {
                    is_materials: name == "basematerials",
                    entries: Vec::new(),
                };
                color_list = number(tag, "id")?.map(|id| (id, list));
            }
            name @ ("base" | "color") => {
                if let Some((_, list)) = &mut color_list {
                    let color = text_of(tag, if name == "base" { "displaycolor" } else { name })?;
                    let color = color.as_deref().and_then(read_color);
                    contents.has_unreadable_colors |= color.is_none();
                    list.entries.push(Filament {
                        name: text_of(tag, "name")?,
                        profile: None,
                        color: color.unwrap_or(UNKNOWN_COLOR),
                    });
                }
            }
            _ if !is_core(tag) => {}
            "object" => {
                let new = Object {
                    name: text_of(tag, "name")?.filter(|name| !name.trim().is_empty()),
                    is_helper: matches!(
                        text_of(tag, "type")?.as_deref(),
                        Some("support" | "other")
                    ),
                    color: match (number(tag, "pid")?, number(tag, "pindex")?) {
                        (Some(list), index) => Some(ColorAt {
                            list,
                            index: index.unwrap_or(0),
                            is_blend: false,
                        }),
                        _ => None,
                    },
                    ..Object::default()
                };
                let id = number(tag, "id")?.ok_or(Damaged)?;
                if kind == Tag::Empty {
                    contents.objects.insert(id, new);
                } else {
                    object = Some((id, new));
                }
            }
            "vertex" => {
                if let Some((_, object)) = &mut object {
                    let [x, y, z] = numbers(tag, ["x", "y", "z"])?;
                    object.points.push([x, y, z]);
                }
            }
            "triangle" => {
                if let Some((_, object)) = &mut object {
                    let index = object.triangles.len();
                    let triangle = triangle(tag, object.color)?;
                    object.triangles.push(triangle.corners);
                    match triangle.paint {
                        Some(Some(spot)) => object.paint.push((index, spot)),
                        Some(None) => contents.has_unreadable_colors = true,
                        None => {}
                    }
                    if let Some(color) = triangle.color {
                        object.colors.push((index, color));
                    }
                }
            }
            "component" => {
                if let Some((_, object)) = &mut object {
                    object.components.push(placed(tag)?);
                }
            }
            "item" => contents.build.push(placed(tag)?),
            _ => {}
        }
        Ok(())
    })?;
    if finished { Ok(contents) } else { Err(Damaged) }
}

/// Reads the file that says which model file is the main one.
pub fn read_main_model(text: &mut dyn BufRead) -> Result<Option<String>, Damaged> {
    let mut main = None;
    each_tag(text, |tag, kind| {
        if kind != Tag::End
            && tag.local_name().as_ref() == "Relationship"
            && text_of(tag, "Type")?.is_some_and(|kind| kind.ends_with("/3dmodel"))
        {
            main = text_of(tag, "Target")?;
        }
        Ok(())
    })?;
    Ok(main)
}

/// Reads the settings that Bambu Studio, OrcaSlicer and PrusaSlicer add.
///
/// They use the same layout. Bambu Studio and OrcaSlicer call the pieces of an
/// object `part`, and PrusaSlicer calls them `volume`.
pub fn read_settings(text: &mut dyn BufRead, settings: &mut Settings) -> Result<(), Damaged> {
    enum Open {
        Nothing,
        Piece(u32, Piece),
        Range(Range),
    }
    let mut object: Option<(u32, ObjectSettings)> = None;
    let mut open = Open::Nothing;

    each_tag(text, |tag, kind| {
        let name = tag.local_name();
        match (name.as_ref(), kind) {
            ("object", Tag::Start) => {
                object = number(tag, "id")?.map(|id| (id, ObjectSettings::default()));
            }
            ("object", Tag::End) => {
                if let Some((id, object)) = object.take() {
                    settings.objects.insert(id, object);
                }
            }
            ("part", Tag::Start) => {
                let role = text_of(tag, "subtype")?;
                let piece = Piece {
                    name: None,
                    filament: None,
                    is_helper: role.is_some_and(|role| role != "normal_part"),
                };
                open = match number(tag, "id")? {
                    Some(id) => Open::Piece(id, piece),
                    None => Open::Nothing,
                };
            }
            ("volume", Tag::Start) => {
                open = match (number(tag, "firstid")?, number(tag, "lastid")?) {
                    (Some(first), Some(last)) => Open::Range(Range {
                        first,
                        last,
                        piece: Piece::default(),
                    }),
                    _ => Open::Nothing,
                };
            }
            ("part" | "volume", Tag::End) => {
                let done = std::mem::replace(&mut open, Open::Nothing);
                if let Some((_, object)) = &mut object {
                    match done {
                        Open::Nothing => {}
                        Open::Piece(id, piece) => {
                            object.pieces.insert(id, piece);
                        }
                        Open::Range(range) => object.ranges.push(range),
                    }
                }
            }
            ("metadata", Tag::Start | Tag::Empty) => {
                let (Some(key), Some(value)) = (text_of(tag, "key")?, text_of(tag, "value")?)
                else {
                    return Ok(());
                };
                let piece = match &mut open {
                    Open::Nothing => None,
                    Open::Piece(_, piece) => Some(piece),
                    Open::Range(range) => Some(&mut range.piece),
                };
                match (key.as_str(), piece, &mut object) {
                    ("name", Some(piece), _) => piece.name = Some(value),
                    ("name", None, Some((_, object))) => object.name = Some(value),
                    // Slicers call a filament an extruder. Zero means that
                    // the piece uses the one its object has.
                    ("extruder", Some(piece), _) => piece.filament = value.parse().ok(),
                    ("extruder", None, Some((_, object))) => object.filament = value.parse().ok(),
                    ("volume_type", Some(piece), _) => piece.is_helper = value != "ModelPart",
                    // How older versions of PrusaSlicer mark a helper
                    ("modifier", Some(piece), _) if value == "1" => piece.is_helper = true,
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    })
}

/// The part of a slicer's settings that StowBench uses.
#[derive(Default)]
pub struct Project {
    pub filaments: Vec<Filament>,
    pub printer: Option<Printer>,
}

/// Reads the settings of Bambu Studio or OrcaSlicer.
pub fn read_bambu_project(text: &mut dyn BufRead) -> Result<Project, Damaged> {
    let settings: serde_json::Value =
        serde_json::from_str(&small_file(text)?).map_err(|_| Damaged)?;
    let list = |key: &str| -> Vec<String> {
        let values = settings.get(key).and_then(|values| values.as_array());
        let values = values.into_iter().flatten();
        values
            .map(|value| value.as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let text = |key: &str| settings.get(key)?.as_str().filter(|text| !text.is_empty());
    let names = list("filament_settings_id");
    let mut filaments = filaments(&list("filament_colour"), &names)?;

    // People can make their own profiles, based on one that comes with the
    // slicer. Those are the only ones that work without all their settings.
    // This list has the print settings, each filament, and the printer.
    let bases = list("inherits_group");
    let base = |index: usize| bases.get(index).filter(|name| !name.is_empty()).cloned();
    let ids = list("filament_ids");
    for (index, filament) in filaments.iter_mut().enumerate() {
        // A profile that someone made from nothing
        let is_own = ids.get(index).is_some_and(|id| id.starts_with('P'));
        let name = names.get(index).filter(|name| !name.is_empty() && !is_own);
        filament.profile = base(index + 1).or_else(|| name.cloned());
    }
    let printer = base(names.len() + 1).or_else(|| text("printer_settings_id").map(str::to_owned));
    let process = base(0).or_else(|| text("print_settings_id").map(str::to_owned));
    Ok(Project {
        filaments,
        printer: printer.zip(process).map(|(name, process)| Printer {
            name,
            process,
            plate: text("curr_bed_type").map(str::to_owned),
        }),
    })
}

/// Reads the settings of PrusaSlicer. Each line is a semicolon, a name, an
/// equals sign and a value.
pub fn read_prusa_project(text: &mut dyn BufRead) -> Result<Project, Damaged> {
    let text = small_file(text)?;
    let list = |key: &str| -> Vec<String> {
        let line = text.lines().find_map(|line| {
            let (name, value) = line.trim_start_matches(';').split_once('=')?;
            (name.trim() == key).then(|| value.trim())
        });
        line.map_or(Vec::new(), |values| {
            let values = values.split(';');
            values
                .map(|value| value.trim().trim_matches('"').to_owned())
                .collect()
        })
    };
    let mut colors = list("filament_colour");
    // The color of an extruder, if there is one, is used instead.
    let extruders = list("extruder_colour");
    colors.resize(colors.len().max(extruders.len()), String::new());
    for (color, extruder) in colors.iter_mut().zip(extruders) {
        if !extruder.is_empty() {
            *color = extruder;
        }
    }
    if colors.iter().all(String::is_empty) {
        return Ok(Project::default());
    }
    Ok(Project {
        filaments: filaments(&colors, &list("filament_settings_id"))?,
        printer: None,
    })
}

/// Settings are small. This keeps a harmful file from using much memory.
pub(crate) fn small_file(text: &mut dyn BufRead) -> Result<String, Damaged> {
    const MOST: u64 = 16 * 1024 * 1024;
    let mut contents = String::new();
    let length = text
        .take(MOST)
        .read_to_string(&mut contents)
        .map_err(|_| Damaged)?;
    if (length as u64) < MOST {
        Ok(contents)
    } else {
        Err(Damaged)
    }
}

fn filaments(colors: &[String], names: &[String]) -> Result<Vec<Filament>, Damaged> {
    if colors.len() > MOST_FILAMENTS.into() {
        return Err(Damaged);
    }
    let filaments = colors.iter().enumerate().map(|(index, color)| Filament {
        name: names.get(index).and_then(|name| name_of_profile(name)),
        profile: None,
        color: read_color(color).unwrap_or(UNKNOWN_COLOR),
    });
    Ok(filaments.collect())
}

/// The short name of a filament. The full name can end in the printer it is
/// for.
pub fn name_of_profile(profile: &str) -> Option<String> {
    let name = profile.split('@').next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Shown for a filament whose color is not known.
pub const UNKNOWN_COLOR: [u8; 3] = [0xB0; 3];

/// Reads a color such as `#26A69A`. Two more digits say how clear it is, which
/// is not used.
fn read_color(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().strip_prefix('#')?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let [_, red, green, blue] = u32::from_str_radix(&digits[..6], 16).ok()?.to_be_bytes();
    Some([red, green, blue])
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tag {
    Start,
    End,
    /// Starts and ends in one tag.
    Empty,
}

fn each_tag(
    text: &mut dyn BufRead,
    mut action: impl FnMut(&BytesStart, Tag) -> Result<(), Damaged>,
) -> Result<(), Damaged> {
    let mut reader = Reader::from_reader(text);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match reader.read_event_into(&mut buffer).map_err(|_| Damaged)? {
            Event::Start(tag) => action(&tag, Tag::Start)?,
            Event::Empty(tag) => action(&tag, Tag::Empty)?,
            Event::End(tag) => action(&BytesStart::new(tag.name().as_ref()), Tag::End)?,
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// Checks that every triangle uses points that exist.
fn checked(object: Object) -> Result<Object, Damaged> {
    let count = object.points.len();
    let all_exist = object
        .triangles
        .as_flattened()
        .iter()
        .all(|&index| (index as usize) < count);
    if all_exist { Ok(object) } else { Err(Damaged) }
}

fn needs_unknown_feature(model: &BytesStart) -> Result<bool, Damaged> {
    let Some(required) = text_of(model, "requiredextensions")? else {
        return Ok(false);
    };
    for prefix in required.split_ascii_whitespace() {
        let mut address = None;
        for attribute in model.attributes().with_checks(false) {
            let attribute = attribute.map_err(|_| Damaged)?;
            if attribute.key.as_ref().strip_prefix("xmlns:") == Some(prefix) {
                address = Some(attribute.value);
            }
        }
        let is_known =
            address.is_some_and(|address| KNOWN_FEATURES.iter().any(|known| **known == *address));
        if !is_known {
            return Ok(true);
        }
    }
    Ok(false)
}

fn placed(tag: &BytesStart) -> Result<Placed, Damaged> {
    let placement = match text_of(tag, "transform")? {
        None => Placement::IDENTITY,
        Some(text) => {
            let mut values = [0.0_f64; 12];
            let mut words = text.split_ascii_whitespace();
            for value in &mut values {
                *value = words.next().ok_or(Damaged)?.parse().map_err(|_| Damaged)?;
            }
            if words.next().is_some() || !values.iter().all(|value| value.is_finite()) {
                return Err(Damaged);
            }
            // The file lists what x, y and z are each multiplied by, and then
            // the distance. A placement has one row for each result instead.
            Placement(std::array::from_fn(|row| {
                std::array::from_fn(|column| values[column * 3 + row])
            }))
        }
    };
    Ok(Placed {
        file: text_of(tag, "path")?.map(|path| path.trim_start_matches('/').to_owned()),
        object: number(tag, "objectid")?.ok_or(Damaged)?,
        placement,
    })
}

/// The value of an attribute, whatever its prefix.
fn text_of(tag: &BytesStart, name: &str) -> Result<Option<String>, Damaged> {
    for attribute in tag.attributes().with_checks(false) {
        let attribute = attribute.map_err(|_| Damaged)?;
        if attribute.key.local_name().as_ref() == name {
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_| Damaged)?;
            return Ok(Some(value.into_owned()));
        }
    }
    Ok(None)
}

fn number<T: FromStr>(tag: &BytesStart, name: &str) -> Result<Option<T>, Damaged> {
    text_of(tag, name)?
        .map(|text| text.trim().parse().map_err(|_| Damaged))
        .transpose()
}

struct Triangle {
    corners: [u32; 3],
    /// The inner value is `None` if there is paint that can't be read.
    paint: Option<Option<Spot>>,
    color: Option<ColorAt>,
}

/// Reads a triangle. `inherited` is the color of the object it is in.
fn triangle(tag: &BytesStart, inherited: Option<ColorAt>) -> Result<Triangle, Damaged> {
    let mut paint = None;
    let mut list = None;
    let mut entries = [None; 3];
    for attribute in tag.attributes().with_checks(false) {
        let attribute = attribute.map_err(|_| Damaged)?;
        let value = &attribute.value;
        let place = match attribute.key.local_name().as_ref() {
            // Bambu Studio and OrcaSlicer, then PrusaSlicer
            "paint_color" | "mmu_segmentation" => {
                if !value.is_empty() {
                    paint = Some(Spot::from_slicer(value));
                }
                continue;
            }
            "pid" => {
                list = Some(value.trim().parse().map_err(|_| Damaged)?);
                continue;
            }
            "p1" => 0,
            "p2" => 1,
            "p3" => 2,
            _ => continue,
        };
        entries[place] = Some(value.trim().parse::<usize>().map_err(|_| Damaged)?);
    }
    let [first, second, third] = entries;
    let color = match (list.or(inherited.map(|color| color.list)), first) {
        (Some(list), Some(index)) => Some(ColorAt {
            list,
            index,
            is_blend: [second, third]
                .iter()
                .flatten()
                .any(|&other| other != index),
        }),
        _ => None,
    };
    Ok(Triangle {
        corners: numbers(tag, ["v1", "v2", "v3"])?,
        paint,
        color,
    })
}

/// Three numbers that must all be there. Files hold millions of these, so this
/// looks at each attribute once and copies nothing.
fn numbers<T: FromStr + Copy>(tag: &BytesStart, names: [&str; 3]) -> Result<[T; 3], Damaged> {
    let mut found = [None; 3];
    for attribute in tag.attributes().with_checks(false) {
        let attribute = attribute.map_err(|_| Damaged)?;
        if let Some(at) = names
            .iter()
            .position(|&name| name == attribute.key.as_ref())
        {
            found[at] = Some(attribute.value.trim().parse().map_err(|_| Damaged)?);
        }
    }
    match found {
        [Some(a), Some(b), Some(c)] => Ok([a, b, c]),
        _ => Err(Damaged),
    }
}
