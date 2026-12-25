//! Saves copies the way the app does, and opens them again.

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use common::package::{model, open};
use stowbench_engine::{
    FileType, Format, Loss, Model, OpenError, Progress, SaveError, Slicer, losses, open_file,
    open_file_with, save_copy, save_copy_with,
};

const FOR_ANY: [Format; 3] = [
    Format::ThreeMf(None),
    Format::ThreeMf(Some(Slicer::Bambu)),
    Format::ThreeMf(Some(Slicer::Prusa)),
];

/// Saves a model, opens the copy, and checks that nothing else was left in
/// the folder.
fn save_and_open(model: &Model, format: Format) -> Model {
    let folder = common::folder();
    let path = folder.join(format!("copy.{}", format.file_type().extension()));
    save_copy(model, &path, format, false).unwrap();
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    let copy = open_file(&path).unwrap().model;
    fs::remove_dir_all(folder).unwrap();
    copy
}

/// Every triangle where it sits in the model.
fn triangles(model: &Model) -> Vec<[[f32; 3]; 3]> {
    let mut all = Vec::new();
    for part in &model.parts {
        for triangle in part.mesh.triangles() {
            let mut corners =
                triangle.map(|index| part.placement.apply(part.mesh.points()[index as usize]));
            if part.placement.is_mirrored() {
                corners.swap(1, 2);
            }
            all.push(corners);
        }
    }
    all
}

fn names(model: &Model) -> Vec<&str> {
    model.parts.iter().map(|part| part.name.as_str()).collect()
}

/// A tent, so that every direction is different.
const TENT: &str = r#"<mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="3" y="0" z="0"/><vertex x="0" y="2" z="0"/><vertex x="0.1" y="0.3" z="1.7"/></vertices>
    <triangles><triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/><triangle v1="1" v2="2" v3="3"/><triangle v1="2" v2="0" v3="3"/></triangles></mesh>"#;

/// Three groups: one part, two parts that sit on each other, and a mirrored
/// and turned copy of the first one.
fn three_groups() -> Model {
    let objects = format!(
        r#"<object id="1" name="feet &amp; &lt;legs&gt; &quot;x&quot;">{TENT}</object><object id="2" name="hat # 1\">{TENT}</object>
        <object id="3" name="person"><components><component objectid="1"/><component objectid="2" transform="1 0 0 0 1 0 0 0 1 0.1 0.2 5.3"/></components></object>"#
    );
    let build = r#"<item objectid="1"/><item objectid="3" transform="1 0 0 0 1 0 0 0 1 10 0 0"/>
        <item objectid="1" transform="-0.6 0.8 0 0.8 0.6 0 0 0 1.5 0.123456789 -40 0"/>"#;
    let main = model("", &objects, build);
    open(&[("3D/3dmodel.model", &main)]).unwrap().model
}

#[test]
fn a_3mf_copy_has_the_same_parts_in_the_same_places() {
    let original = three_groups();
    assert_eq!(original.groups[1].as_deref(), Some("person"));
    for format in FOR_ANY {
        let copy = save_and_open(&original, format);
        assert_eq!(triangles(&copy), triangles(&original));
        assert_eq!(copy.groups, original.groups);
        assert_eq!(
            names(&copy),
            [
                "feet & <legs> \"x\"",
                "feet & <legs> \"x\" (2)",
                "hat # 1\\",
                "feet & <legs> \"x\" (3)"
            ]
        );
        for (part, original) in copy.parts.iter().zip(&original.parts) {
            assert_eq!(part.group, original.group);
        }
    }
    // Where parts are not joined, even their placements stay the same.
    let copy = save_and_open(&original, Format::ThreeMf(None));
    assert_eq!(copy, original);
}

#[test]
fn copies_of_a_part_are_stored_once() {
    let original = open_file(&common::sample_path("prusaslicer-copies.3mf")).unwrap();
    for format in FOR_ANY {
        let copy = save_and_open(&original.model, format);
        let [first, second, third] = &copy.parts[..] else {
            panic!("{} parts", copy.parts.len());
        };
        assert!(Arc::ptr_eq(&first.mesh, &second.mesh));
        assert!(Arc::ptr_eq(&first.mesh, &third.mesh));
    }
}

#[test]
fn copies_of_real_projects_match() {
    for name in ["prusaslicer-copies.3mf", "prusaslicer-two-objects.3mf"] {
        let original = open_file(&common::sample_path(name)).unwrap().model;
        for format in FOR_ANY.into_iter().chain([Format::Stl, Format::Obj]) {
            let copy = save_and_open(&original, format);
            assert_eq!(triangles(&copy), triangles(&original), "{name}");
            assert_eq!(copy.bounds(), original.bounds());
            if format != Format::Stl {
                assert_eq!(names(&copy), names(&original));
            }
        }
    }
}

#[test]
fn an_obj_copy_has_the_same_shape_and_names() {
    let original = three_groups();
    let copy = save_and_open(&original, Format::Obj);
    assert_eq!(triangles(&copy), triangles(&original));
    // A backslash at the end of a line has a meaning in OBJ files.
    assert_eq!(copy.parts[2].name, "hat # 1/");
    assert_eq!(names(&copy)[..2], names(&original)[..2]);
}

#[test]
fn an_stl_copy_has_the_same_shape_and_directions() {
    let original = three_groups();
    let folder = common::folder();
    let path = folder.join("copy.stl");
    save_copy(&original, &path, Format::Stl, false).unwrap();
    let bytes = fs::read(&path).unwrap();
    let copy = open_file(&path).unwrap().model;
    fs::remove_dir_all(folder).unwrap();

    assert_eq!(copy.parts.len(), 1);
    assert_eq!(triangles(&copy), triangles(&original));
    assert_eq!(bytes.len(), 84 + 50 * 16);
    // The floor of the first tent faces down.
    let direction: Vec<f32> = bytes[84..96]
        .chunks(4)
        .map(|value| f32::from_le_bytes(value.try_into().unwrap()))
        .collect();
    assert_eq!(direction, [0.0, 0.0, -1.0]);
}

#[test]
fn odd_names_do_not_break_a_file() {
    let mut original = three_groups();
    original.parts[0].name = "two\nlines\u{0}\tand \u{ffff}more".to_owned();
    original.parts[1].name = " ".to_owned();
    original.parts[2].name = "ünïcödé 模型 😀".to_owned();
    for format in FOR_ANY.into_iter().chain([Format::Obj]) {
        let copy = save_and_open(&original, format);
        assert_eq!(copy.parts[0].name, "two lines  and  more");
        assert_eq!(copy.parts[2].name, "ünïcödé 模型 😀");
        assert_eq!(copy.parts.len(), 4);
    }
}

#[test]
fn lists_what_will_be_lost() {
    let plain = three_groups();
    assert_eq!(losses(&plain, Format::ThreeMf(None)), []);
    assert_eq!(losses(&plain, Format::Obj), [Loss::Unit]);
    assert_eq!(losses(&plain, Format::Stl), [Loss::Parts, Loss::Unit]);

    let main = model(
        "",
        &format!(r#"<object id="1">{TENT}</object>"#),
        r#"<item objectid="1"/>"#,
    );
    let project = open(&[
        ("3D/3dmodel.model", &main),
        (
            "Metadata/project_settings.config",
            r##"{"filament_colour": ["#FF0000"]}"##,
        ),
    ])
    .unwrap()
    .model;
    assert_eq!(losses(&project, Format::ThreeMf(None)), [Loss::SlicerData]);
    assert_eq!(
        losses(&project, Format::Stl),
        [Loss::Colors, Loss::Unit, Loss::SlicerData]
    );
}

#[test]
fn replaces_a_file_only_when_told_to() {
    let folder = common::folder();
    let path = folder.join("mine.stl");
    fs::write(&path, "precious").unwrap();
    let model = three_groups();

    let refused = save_copy(&model, &path, Format::Stl, false);
    assert!(matches!(refused, Err(SaveError::AlreadyThere)));
    assert_eq!(fs::read(&path).unwrap(), b"precious");

    save_copy(&model, &path, Format::Stl, true).unwrap();
    assert_eq!(open_file(&path).unwrap().model.triangle_count(), 16);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_failed_save_leaves_nothing_behind() {
    let model = three_groups();
    let folder = common::folder();

    let missing = folder.join("not here").join("copy.stl");
    let result = save_copy(&model, &missing, Format::Stl, false);
    assert!(
        matches!(result, Err(SaveError::NotWritten(_))),
        "{result:?}"
    );

    // A folder can't be replaced by a file, so this fails at the last step.
    let taken = folder.join("taken.stl");
    fs::create_dir(&taken).unwrap();
    fs::write(taken.join("precious"), "").unwrap();
    let result = save_copy(&model, &taken, Format::Stl, true);
    assert!(
        matches!(result, Err(SaveError::NotWritten(_))),
        "{result:?}"
    );
    assert!(taken.join("precious").exists());

    // More parts than a 3MF can be opened with
    let mut crowd = model.clone();
    crowd.parts = vec![model.parts[0].clone(); 10_001];
    let path = folder.join("crowd.3mf");
    fs::write(&path, "precious").unwrap();
    let result = save_copy(&crowd, &path, Format::ThreeMf(None), true);
    assert!(matches!(result, Err(SaveError::NotTheSame)), "{result:?}");
    assert_eq!(fs::read(&path).unwrap(), b"precious");

    let left: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| !["taken.stl", "crowd.3mf"].contains(&name.to_str().unwrap()))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn knows_types_by_the_end_of_the_name() {
    assert_eq!(FileType::of(Path::new("a.b.STL")), Some(FileType::Stl));
    assert_eq!(FileType::of(Path::new("a.3mf")), Some(FileType::ThreeMf));
    assert_eq!(FileType::of(Path::new("a.step")), None);
    assert_eq!(FileType::of(Path::new("stl")), None);
}

#[test]
fn a_cancelled_copy_leaves_nothing_behind() {
    let ring = Model::ring(50_000);
    for format in FOR_ANY.into_iter().chain([Format::Stl, Format::Obj]) {
        let folder = common::folder();
        let path = folder.join(format!("copy.{}", format.file_type().extension()));
        fs::write(&path, "precious").unwrap();
        let progress = Progress::default();
        progress.cancel();
        let result = save_copy_with(&ring, &path, format, true, &progress);
        assert!(matches!(result, Err(SaveError::Cancelled)), "{result:?}");
        assert_eq!(fs::read(&path).unwrap(), b"precious");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

        // And one that is not cancelled gets to the end.
        let progress = Progress::default();
        save_copy_with(&ring, &path, format, true, &progress).unwrap();
        assert!(progress.share() > 0.9, "{}", progress.share());

        let progress = Progress::default();
        open_file_with(&path, &progress).unwrap();
        assert!(progress.share() > 0.9, "{}", progress.share());
        progress.cancel();
        let result = open_file_with(&path, &progress);
        assert!(matches!(result, Err(OpenError::Cancelled)), "{result:?}");
        fs::remove_dir_all(folder).unwrap();
    }
}
