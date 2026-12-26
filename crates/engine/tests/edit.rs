//! Changes models the way the app does, and undoes the changes.

mod common;

use std::sync::Arc;

use common::package::{model, open};
use stowbench_engine::{Command, EditError, Format, History, Model, Slicer, open_file, save_copy};

const TENT: &str = r#"<mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="3" y="0" z="0"/><vertex x="0" y="2" z="0"/><vertex x="0.1" y="0.3" z="1.5"/></vertices>
    <triangles><triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/><triangle v1="1" v2="2" v3="3" paint_color="8"/><triangle v1="2" v2="0" v3="3"/></triangles></mesh>"#;

/// A tent, one that is turned, and one that is turned and mirrored. The last
/// two belong together.
fn tents() -> Model {
    let objects = format!(
        r#"<object id="1" name="tent">{TENT}</object><object id="2"><components>
        <component objectid="1" transform="0.8 0.6 0 -0.6 0.8 0 0 0 1 10 0 0"/>
        <component objectid="1" transform="-0.8 0.6 0 0.6 0.8 0 0 0 1 20 0 0"/></components></object>"#
    );
    let main = model("", &objects, r#"<item objectid="1"/><item objectid="2"/>"#);
    let filaments = r##"{"filament_colour": ["#FF0000", "#00FF00"]}"##;
    open(&[
        ("3D/3dmodel.model", &main),
        ("Metadata/project_settings.config", filaments),
    ])
    .unwrap()
    .model
}

fn size(model: &Model) -> [f32; 3] {
    model.bounds().unwrap().size()
}

fn is_close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
}

#[test]
fn resizing_scales_the_whole_model_about_the_middle_of_its_bottom() {
    let original = tents();
    let before = original.bounds().unwrap();
    let after = Command::Resize([2.0, 0.5, 3.0]).run(&original).unwrap();
    let [x, y, z] = before.size();
    assert!(is_close(size(&after), [x * 2.0, y * 0.5, z * 3.0]));
    let bounds = after.bounds().unwrap();
    assert!((bounds.min[2] - before.min[2]).abs() < 1e-5);
    let (center, old) = (bounds.center(), before.center());
    assert!(is_close([center[0], center[1], 0.0], [old[0], old[1], 0.0]));
    // Nothing else changes, and the meshes are not copied.
    assert_eq!(after.palette, original.palette);
    for (part, old) in after.parts.iter().zip(&original.parts) {
        assert!(Arc::ptr_eq(&part.mesh, &old.mesh));
        assert_eq!(part.paint, old.paint);
    }
}

#[test]
fn an_exact_size_is_exact() {
    let original = tents();
    let factor = 80.0 / f64::from(size(&original)[2]);
    let after = Command::Resize([factor; 3]).run(&original).unwrap();
    assert_eq!(size(&after)[2], 80.0);
}

#[test]
fn refuses_sizes_that_make_no_sense() {
    let mut history = History::new(tents());
    for (factor, reason) in [
        (0.0, EditError::NotAboveZero),
        (-1.0, EditError::NotAboveZero),
        (f64::NAN, EditError::NotAboveZero),
        (f64::INFINITY, EditError::NotAboveZero),
        (1e9, EditError::TooLarge),
        (1e-9, EditError::TooSmall),
    ] {
        let refused = history.apply(Command::Resize([1.0, factor, 1.0]));
        assert_eq!(refused, Err(reason), "{factor}");
        assert!(!reason.to_string().is_empty());
    }
    assert_eq!(**history.model(), tents());
    assert_eq!(history.can_undo(), None);
}

#[test]
fn a_flat_model_can_be_resized() {
    let flat = r#"<object id="1"><mesh><vertices><vertex x="0" y="0" z="1"/><vertex x="3" y="0" z="1"/><vertex x="0" y="2" z="1"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>"#;
    let main = model("", flat, r#"<item objectid="1"/>"#);
    let flat = open(&[("3D/3dmodel.model", &main)]).unwrap().model;
    let after = Command::Resize([0.5; 3]).run(&flat).unwrap();
    assert_eq!(size(&after), [1.5, 1.0, 0.0]);
}

#[test]
fn undo_and_redo_go_back_and_forth() {
    let original = tents();
    let mut history = History::new(original.clone());
    assert!(!history.undo() && !history.redo());

    let (double, half) = (Command::Resize([2.0; 3]), Command::Resize([0.5; 3]));
    history.apply(double.clone()).unwrap();
    let doubled = Arc::clone(history.model());
    history.apply(Command::Resize([1.0, 1.0, 5.0])).unwrap();
    assert!(history.undo());
    assert!(Arc::ptr_eq(history.model(), &doubled));
    assert!(history.undo());
    assert_eq!(**history.model(), original);
    assert_eq!(
        (history.can_undo(), history.can_redo()),
        (None, Some(&double))
    );

    assert!(history.redo());
    assert!(Arc::ptr_eq(history.model(), &doubled));
    // A new change takes the place of what was undone.
    history.apply(half).unwrap();
    assert_eq!(history.can_redo(), None);
    assert!(history.undo() && history.undo());
    assert_eq!(**history.model(), original);
}

#[test]
fn turned_parts_can_be_stretched_and_saved() {
    let stretched = Command::Resize([1.0, 3.0, 1.0]).run(&tents()).unwrap();
    let folder = common::folder();
    for slicer in [None, Some(Slicer::Bambu), Some(Slicer::Prusa)] {
        let path = folder.join("copy.3mf");
        // Saving compares every triangle and its color.
        save_copy(&stretched, &path, Format::ThreeMf(slicer), true).unwrap();
        let copy = open_file(&path).unwrap().model;
        assert!(is_close(size(&copy), size(&stretched)));
        // What is left is what a slicer can do: no axis leans toward another.
        for part in &copy.parts {
            let rows = part.placement.0;
            for (a, b) in [(0, 1), (0, 2), (1, 2)] {
                let lean: f64 = rows.iter().map(|row| row[a] * row[b]).sum();
                assert!(lean.abs() < 1e-6, "{rows:?}");
            }
            assert_eq!(part.paint.as_ref().unwrap().whole()[2].unwrap().get(), 2);
        }
    }
    std::fs::remove_dir_all(folder).unwrap();
}
