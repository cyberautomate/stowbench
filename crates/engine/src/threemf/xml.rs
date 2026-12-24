//! Reads the XML files inside a 3MF.

use std::collections::HashMap;
use std::io::BufRead;
use std::str::FromStr;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::model::Placement;

/// The file is not what it should be. The caller knows which file it is.
#[derive(Debug)]
pub struct Damaged;

/// What one model file in the archive holds.
pub struct Contents {
    pub objects: HashMap<u32, Object>,
    pub build: Vec<Placed>,
    pub millimetres_per_unit: f64,
    pub needs_unknown_feature: bool,
}

#[derive(Default)]
pub struct Object {
    pub name: Option<String>,
    /// True if the object only guides the slicer, and is not printed.
    pub is_helper: bool,
    pub points: Vec<[f32; 3]>,
    /// Every number is a position in `points`.
    pub triangles: Vec<[u32; 3]>,
    pub components: Vec<Placed>,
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
    /// Pieces that are objects themselves, by number.
    pub pieces: HashMap<u32, Piece>,
    /// Pieces that are a range of the object's triangles.
    pub ranges: Vec<Range>,
}

#[derive(Clone, Default)]
pub struct Piece {
    pub name: Option<String>,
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
    };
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
            _ if !is_core(tag) => {}
            "object" => {
                let new = Object {
                    name: text_of(tag, "name")?.filter(|name| !name.trim().is_empty()),
                    is_helper: matches!(
                        text_of(tag, "type")?.as_deref(),
                        Some("support" | "other")
                    ),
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
                    object.triangles.push(numbers(tag, ["v1", "v2", "v3"])?);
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
