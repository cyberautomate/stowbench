//! Opens 3MF files the way the app does, and checks what a person would see.

mod common;

use std::io::{Cursor, Write};
use std::path::Path;
use std::sync::Arc;

use stowbench_engine::{Bounds, Note, OpenError, Opened, open_file};
use zip::write::SimpleFileOptions;

const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const PRODUCTION: &str = "http://schemas.microsoft.com/3dmanufacturing/production/2015/06";

fn archive(files: &[(&str, &str)]) -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        archive
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        archive.write_all(text.as_bytes()).unwrap();
    }
    archive.finish().unwrap().into_inner()
}

fn open(files: &[(&str, &str)]) -> Result<Opened, OpenError> {
    common::open_as("thing.3mf", archive(files))
}

/// A cube with one corner at zero.
fn cube(size: f32) -> String {
    let mut text = "<mesh><vertices>".to_owned();
    let triangles = common::box_triangles([0.0; 3], [size; 3]);
    for [x, y, z] in triangles.as_flattened() {
        text += &format!(r#"<vertex x="{x}" y="{y}" z="{z}"/>"#);
    }
    text += "</vertices><triangles>";
    for i in (0..36).step_by(3) {
        text += &format!(
            r#"<triangle v1="{i}" v2="{}" v3="{}" paint_color="4"/>"#,
            i + 1,
            i + 2
        );
    }
    text + "</triangles></mesh>"
}

fn model(attributes: &str, objects: &str, build: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="{CORE}" xmlns:p="{PRODUCTION}" {attributes}>
<metadata name="Title">a &amp; b</metadata>
<resources>{objects}</resources><build>{build}</build></model>"#
    )
}

/// A model with one cube, and its main file.
fn one_cube(build: &str) -> String {
    model(
        "",
        &format!(r#"<object id="1">{}</object>"#, cube(10.0)),
        build,
    )
}

fn names(opened: &Opened) -> Vec<&str> {
    let parts = opened.model.parts.iter();
    parts.map(|part| part.name.as_str()).collect()
}

fn part_bounds(opened: &Opened) -> Vec<Bounds> {
    let parts = opened.model.parts.iter();
    parts.map(|part| part.bounds().unwrap()).collect()
}

fn assert_close(found: [f32; 3], expected: [f32; 3]) {
    let is_close = found
        .iter()
        .zip(expected)
        .all(|(a, b)| (a - b).abs() < 1e-3);
    assert!(is_close, "{found:?} is not {expected:?}");
}

fn sample(name: &str) -> Opened {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
    open_file(&folder.join(name)).unwrap()
}

#[test]
fn opens_a_prusaslicer_project_with_two_objects() {
    let opened = sample("prusaslicer-two-objects.3mf");
    assert_eq!(names(&opened), ["cube.stl", "small.stl"]);
    assert!(opened.notes.is_empty());
    let bounds = part_bounds(&opened);
    assert_close(bounds[0].size(), [20.0, 30.0, 40.0]);
    assert_close(bounds[1].size(), [5.0, 5.0, 5.0]);
}

#[test]
fn opens_a_prusaslicer_project_with_copies() {
    let opened = sample("prusaslicer-copies.3mf");
    assert_eq!(names(&opened), ["cube.stl", "cube.stl (2)", "cube.stl (3)"]);
    let parts = &opened.model.parts;
    assert!(Arc::ptr_eq(&parts[0].mesh, &parts[2].mesh));

    let (sin, cos) = 30.0_f32.to_radians().sin_cos();
    let turned = [20.0 * cos + 30.0 * sin, 20.0 * sin + 30.0 * cos, 40.0];
    let bounds = part_bounds(&opened);
    for bounds in &bounds {
        assert_close(bounds.size(), turned);
    }
    // The places in the file's build list.
    assert_close(bounds[0].center(), [103.0, 103.0, 20.0]);
    assert_close(bounds[1].center(), [77.0, 103.0, 20.0]);
    assert_close(bounds[2].center(), [77.0, 67.0, 20.0]);
}

/// Laid out like a project saved by Bambu Studio or OrcaSlicer: the shapes are
/// in a second file, and the names in a third.
fn bambu_layout() -> Vec<(&'static str, String)> {
    let main = model(
        r#"requiredextensions="p""#,
        r#"<object id="4" type="model"><components>
            <component p:path="/3D/Objects/object_1.model" objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
            <component p:path="/3D/Objects/object_1.model" objectid="2" transform="1 0 0 0 1 0 0 0 1 3 3 10"/>
            <component p:path="/3D/Objects/object_1.model" objectid="3" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
        </components></object>"#,
        r#"<item objectid="4" transform="1 0 0 0 1 0 0 0 1 128 100 0" printable="1"/>"#,
    );
    let shapes = model(
        r#"requiredextensions="p""#,
        &format!(
            r#"<object id="1" type="model">{}</object><object id="2" type="model">{}</object><object id="3" type="model">{0}</object>"#,
            cube(10.0),
            cube(4.0)
        ),
        "",
    );
    let relationships = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
        <Relationship Target="/Metadata/plate_1.png" Id="rel-2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail"/>
        <Relationship Target="/3D/3dmodel.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
    </Relationships>"#;
    let settings = r#"<config><object id="4"><metadata key="name" value="tower"/><metadata key="extruder" value="1"/>
        <part id="1" subtype="normal_part"><metadata key="name" value="base"/><metadata key="matrix" value="1 0 0 0"/></part>
        <part id="2" subtype="normal_part"><metadata key="name" value="top &amp; lid"/></part>
        <part id="3" subtype="support_blocker"><metadata key="name" value="blocker"/></part>
    </object><plate><metadata key="plater_id" value="1"/></plate></config>"#;
    vec![
        ("_rels/.rels", relationships.to_owned()),
        ("3D/3dmodel.model", main),
        ("3D/Objects/object_1.model", shapes),
        ("Metadata/model_settings.config", settings.to_owned()),
    ]
}

fn borrowed<'a>(files: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    files
        .iter()
        .map(|(name, text)| (*name, text.as_str()))
        .collect()
}

#[test]
fn opens_parts_kept_in_other_files() {
    let opened = open(&borrowed(&bambu_layout())).unwrap();
    assert_eq!(names(&opened), ["base", "top & lid"]);
    assert_eq!(opened.notes, [Note::HelpersLeftOut(1)]);
    let bounds = part_bounds(&opened);
    assert_eq!(bounds[0].min, [128.0, 100.0, 0.0]);
    assert_eq!(bounds[1].min, [131.0, 103.0, 10.0]);
    assert_eq!(bounds[1].size(), [4.0, 4.0, 4.0]);
}

#[test]
fn separates_the_pieces_of_a_prusaslicer_object() {
    // One mesh holds a cube twice. The second one is a helper.
    let build = r#"<item objectid="1"/>"#;
    let twelve = cube(10.0);
    let triangles = twelve.split("<triangles>").nth(1).unwrap();
    let doubled = twelve.replace("</triangles></mesh>", triangles);
    let main = model("", &format!(r#"<object id="1">{doubled}</object>"#), build);
    let settings = |second: &str| {
        format!(
            r#"<config><object id="1"><metadata type="object" key="name" value="thing"/>
            <volume firstid="0" lastid="11"><metadata type="volume" key="name" value="body"/><metadata type="volume" key="volume_type" value="ModelPart"/></volume>
            <volume firstid="12" lastid="23"><metadata type="volume" key="name" value="second"/>{second}</volume>
            </object></config>"#
        )
    };
    let open_with = |second: &str| {
        let settings = settings(second);
        open(&[
            ("3D/3dmodel.model", &main),
            ("Metadata/Slic3r_PE_model.config", &settings),
        ])
        .unwrap()
    };

    let both = open_with("");
    assert_eq!(names(&both), ["body", "second"]);
    for helper in [
        r#"<metadata type="volume" key="volume_type" value="ParameterModifier"/>"#,
        r#"<metadata type="volume" key="modifier" value="1"/>"#,
    ] {
        let one = open_with(helper);
        assert_eq!(names(&one), ["body"]);
        assert_eq!(one.model.triangle_count(), 12);
        assert_eq!(one.notes, [Note::HelpersLeftOut(1)]);
    }
}

#[test]
fn turns_moves_and_scales_in_the_right_order() {
    // Turned a quarter about Z, then moved 100 along X.
    let inner = r#"<object id="2"><components><component objectid="1" transform="0 1 0 -1 0 0 0 0 1 100 0 0"/></components></object>"#;
    // Made twice as large, then moved 7 along Y.
    let build = r#"<item objectid="2" transform="2 0 0 0 2 0 0 0 2 0 7 0"/>"#;
    let objects = format!(r#"<object id="1">{}</object>{inner}"#, cube(10.0));
    let opened = open(&[("3D/3dmodel.model", &model("", &objects, build))]).unwrap();
    let bounds = part_bounds(&opened)[0];
    assert_eq!(bounds.min, [180.0, 7.0, 0.0]);
    assert_eq!(bounds.max, [200.0, 27.0, 20.0]);
    assert!(!opened.model.parts[0].placement.is_mirrored());

    let mirror = r#"<item objectid="1" transform="-1 0 0 0 1 0 0 0 1 0 0 0"/>"#;
    let opened = open(&[("3D/3dmodel.model", &one_cube(mirror))]).unwrap();
    assert!(opened.model.parts[0].placement.is_mirrored());
}

#[test]
fn shows_the_right_size_whatever_the_unit() {
    let main = one_cube(r#"<item objectid="1" transform="1 0 0 0 1 0 0 0 1 1 0 0"/>"#);
    for (unit, millimetres) in [
        ("micron", 0.001),
        ("millimeter", 1.0),
        ("centimeter", 10.0),
        ("inch", 25.4),
        ("foot", 304.8),
        ("meter", 1000.0),
    ] {
        let main = main.replace("millimeter", unit);
        let bounds = open(&[("3D/3dmodel.model", &main)]).unwrap();
        let bounds = bounds.model.bounds().unwrap();
        assert_close(bounds.size(), [10.0 * millimetres; 3]);
        assert_close(bounds.min, [millimetres, 0.0, 0.0]);
    }
    let furlongs = main.replace("millimeter", "furlong");
    assert!(matches!(
        open(&[("3D/3dmodel.model", &furlongs)]),
        Err(OpenError::DamagedPiece(_))
    ));
}

#[test]
fn opens_files_that_put_a_prefix_on_every_word() {
    let main = one_cube(r#"<item objectid="1"/>"#).replace("xmlns=", "xmlns:m=");
    let (first, rest) = main.split_once('\n').unwrap();
    let rest = rest.replace('<', "<m:").replace("<m:/", "</m:");
    // The same word with another prefix means something else.
    let rest = rest.replace(
        "<m:vertices>",
        r#"<m:vertices><p:vertex x="999" y="0" z="0"/>"#,
    );
    let opened = open(&[("3D/3dmodel.model", &format!("{first}\n{rest}"))]).unwrap();
    assert_eq!(opened.model.bounds().unwrap().size(), [10.0; 3]);
}

#[test]
fn mentions_features_it_does_not_know() {
    let main = one_cube(r#"<item objectid="1"/>"#);
    let lattice = main.replace(
        "xmlns:p=",
        r#"requiredextensions="b" xmlns:b="http://schemas.microsoft.com/3dmanufacturing/beamlattice/2017/02" xmlns:p="#,
    );
    let opened = open(&[("3D/3dmodel.model", &lattice)]).unwrap();
    assert_eq!(opened.notes, [Note::UnknownFeature]);

    let nothing_else = lattice.replace(r#"<item objectid="1"/>"#, "");
    assert!(matches!(
        open(&[("3D/3dmodel.model", &nothing_else)]),
        Err(OpenError::OnlyUnknownFeatures)
    ));
}

#[test]
fn explains_what_is_wrong() {
    let good = one_cube(r#"<item objectid="1"/>"#);
    let bytes = archive(&[("3D/3dmodel.model", &good)]);
    let cut = common::open_as("a.3mf", &bytes[..bytes.len() / 2]);
    assert!(matches!(cut, Err(OpenError::Unfinished)), "{cut:?}");
    assert!(matches!(
        common::open_as("a.3mf", ""),
        Err(OpenError::Empty)
    ));
    assert!(matches!(
        common::open_as("a.3mf", "solid thing"),
        Err(OpenError::WrongType)
    ));
    assert!(matches!(
        open(&[("readme.txt", "hello")]),
        Err(OpenError::MissingPiece(_))
    ));
    assert!(matches!(
        open(&[("3D/3dmodel.model", &one_cube(""))]),
        Err(OpenError::NoTriangles)
    ));

    let mut files = bambu_layout();
    files.remove(2);
    match open(&borrowed(&files)) {
        Err(OpenError::MissingPiece(name)) => assert_eq!(name, "3D/Objects/object_1.model"),
        other => panic!("{other:?}"),
    }

    for bad in [
        // Stops half way
        good[..good.len() / 2].to_owned(),
        good.replace("</model>", ""),
        // Refers to things that do not exist
        good.replace(r#"objectid="1""#, r#"objectid="9""#),
        good.replacen(r#"v1="0""#, r#"v1="36""#, 1),
        // Not numbers
        good.replacen(r#"x="0""#, r#"x="zero""#, 1),
        good.replacen(r#"x="0""#, "", 1),
        good.replacen(r#"x="0""#, r#"x="NaN""#, 1),
        good.replace("<item", r#"<item transform="1 0 0""#),
        // Too far away to be a real position
        good.replace("<item", r#"<item transform="1 0 0 0 1 0 0 0 1 1e300 0 0""#),
    ] {
        let result = open(&[("3D/3dmodel.model", &bad)]);
        assert!(
            matches!(result, Err(OpenError::DamagedPiece(_))),
            "{result:?}"
        );
    }
}

#[test]
fn stops_at_files_made_to_fill_the_computer() {
    // Spaces shrink to almost nothing in a zip.
    let spaces = " ".repeat(120 * 1024 * 1024);
    let main = one_cube(r#"<item objectid="1"/>"#).replace("<build>", &format!("<build>{spaces}"));
    let bytes = archive(&[("3D/3dmodel.model", &main)]);
    assert!(bytes.len() < 1024 * 1024);
    let result = common::open_as("bomb.3mf", bytes);
    assert!(matches!(result, Err(OpenError::Suspicious)), "{result:?}");
}

#[test]
fn stops_at_objects_that_multiply_or_contain_themselves() {
    let looped = r#"<object id="1"><components><component objectid="2"/></components></object>
        <object id="2"><components><component objectid="1"/></components></object>"#;
    let main = model("", looped, r#"<item objectid="1"/>"#);
    assert!(matches!(
        open(&[("3D/3dmodel.model", &main)]),
        Err(OpenError::DamagedPiece(_))
    ));

    // Ten levels, each holding ten of the one below: ten billion cubes.
    let mut objects = format!(r#"<object id="0">{}</object>"#, cube(1.0));
    for level in 1..=10 {
        let ten = format!(r#"<component objectid="{}"/>"#, level - 1).repeat(10);
        objects += &format!(r#"<object id="{level}"><components>{ten}</components></object>"#);
    }
    let main = model("", &objects, r#"<item objectid="10"/>"#);
    assert!(matches!(
        open(&[("3D/3dmodel.model", &main)]),
        Err(OpenError::TooLarge)
    ));
}

#[test]
fn survives_random_damage() {
    // Damage to the archive, and damage to the text inside a good archive.
    let files = bambu_layout();
    let whole = archive(&borrowed(&files));
    common::survives_random_damage("damaged.3mf", &[whole], 1500);

    let plain = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let main = one_cube(r#"<item objectid="1"/>"#);
    for step in (0..main.len()).step_by(37) {
        let mut text = main.clone().into_bytes();
        text[step] = b"<>\"& x"[step % 6];
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        archive.start_file("3D/3dmodel.model", plain).unwrap();
        archive.write_all(&text).unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        if let Err(error) = common::open_as("damaged.3mf", bytes) {
            assert!(!error.to_string().is_empty());
        }
    }
}
