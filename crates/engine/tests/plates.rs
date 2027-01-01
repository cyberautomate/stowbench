//! Saves arranged models and opens them again: each slicer gets the plates in
//! its own layout, StowBench gets back the same plates, and a file for each
//! plate holds only its parts.

mod common;

use std::fs;
use std::io::Read;

use common::box_triangles;
use stowbench_engine::{
    Arrange, Format, Loss, Model, Part, Plates, Slicer, arrange_model, group_plates, losses,
    open_file, plate_models, plate_path, save_copy, save_plates,
};

/// Boxes too big to share a 256 mm plate, one group each, so each gets a
/// plate of its own.
fn arranged(count: usize) -> Model {
    let mut model = common::model(&box_triangles([0.0; 3], [1.0; 3]));
    model.groups = vec![None; count];
    model.parts = (0..count)
        .map(|at| {
            let one = common::model(&box_triangles(
                [at as f32 * 300.0, 0.0, 0.0],
                [200.0, 180.0, 20.0],
            ));
            Part {
                name: format!("Box {at}"),
                group: at,
                ..one.parts[0].clone()
            }
        })
        .collect();
    let options = Arrange {
        space: [256.0; 3],
        gap: 5.0,
        by_color: false,
        lay_flat: false,
        keep_by_hand: false,
    };
    let parts: Vec<usize> = (0..count).collect();
    let (model, report) = arrange_model(&model, &parts, &options, &Default::default()).unwrap();
    assert_eq!(report.plates, count);
    model
}

/// Every triangle where it sits, part by part.
fn triangles(model: &Model) -> Vec<[[f32; 3]; 3]> {
    model
        .parts
        .iter()
        .flat_map(|part| {
            part.mesh
                .triangles()
                .iter()
                .map(|triangle| {
                    triangle.map(|point| part.placement.apply(part.mesh.points()[point as usize]))
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Saves, and returns the copy opened again and the text of one file in it.
fn save_and_open(model: &Model, format: Format, inside: &str) -> (Model, String) {
    let folder = common::folder();
    let path = folder.join("plates.3mf");
    save_copy(model, &path, format, false).unwrap();
    let copy = open_file(&path).unwrap().model;
    let mut archive = zip::ZipArchive::new(fs::File::open(&path).unwrap()).unwrap();
    let mut text = String::new();
    if let Ok(mut file) = archive.by_name(inside) {
        file.read_to_string(&mut text).unwrap();
    }
    fs::remove_dir_all(folder).unwrap();
    (copy, text)
}

/// The middle of each part seen from above, in the file, from its build list.
fn middles_in_file(model: &Model) -> Vec<[f32; 2]> {
    model
        .parts
        .iter()
        .map(|part| {
            let [x, y, _] = part.bounds().unwrap().center();
            [x, y]
        })
        .collect()
}

#[test]
fn bambu_studio_gets_its_plates_in_a_grid() {
    let model = arranged(3);
    let plates = model.plates.clone().unwrap();
    // Three plates make two columns: the third is below the first.
    assert_eq!(plates.bambu_origin(0), [0.0, 0.0]);
    assert_eq!(plates.bambu_origin(1), [256.0 * 1.2, 0.0]);
    assert_eq!(plates.bambu_origin(2), [0.0, -256.0 * 1.2]);

    let (copy, settings) = save_and_open(
        &model,
        Format::ThreeMf(Some(Slicer::Bambu)),
        "Metadata/model_settings.config",
    );
    assert_eq!(settings.matches("<plate>").count(), 3);
    assert_eq!(settings.matches("<model_instance>").count(), 3);
    assert!(settings.contains(r#"<metadata key="plater_id" value="3"/>"#));
    // StowBench moves them back into a row.
    assert_eq!(copy.plates, model.plates);
    assert_eq!(triangles(&copy), triangles(&model));
    assert_eq!(group_plates(&copy), vec![Some(0), Some(1), Some(2)]);
}

#[test]
fn the_bambu_file_itself_has_the_grid() {
    let model = arranged(3);
    let folder = common::folder();
    let path = folder.join("plates.3mf");
    save_copy(&model, &path, Format::ThreeMf(Some(Slicer::Bambu)), false).unwrap();
    // Without StowBench's own note, the file shows where a slicer puts them.
    let bytes = fs::read(&path).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut without = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let file = archive.by_index(index).unwrap();
        if file.name().unwrap() != "Metadata/StowBench_plates.config" {
            without.raw_copy_file(file).unwrap();
        }
    }
    let bytes = without.finish().unwrap().into_inner();
    fs::remove_dir_all(folder).unwrap();
    let raw = common::open_as("raw.3mf", bytes).unwrap().model;
    assert_eq!(raw.plates, None);
    let plates = model.plates.unwrap();
    for (plate, [x, y]) in middles_in_file(&raw).into_iter().enumerate() {
        let [left, front] = plates.bambu_origin(plate).map(|value| value as f32);
        assert!((left..left + 256.0).contains(&x), "plate {plate}: x {x}");
        assert!((front..front + 256.0).contains(&y), "plate {plate}: y {y}");
    }
}

#[test]
fn prusaslicer_gets_the_plates_in_a_row() {
    let model = arranged(3);
    let (copy, _) = save_and_open(&model, Format::ThreeMf(Some(Slicer::Prusa)), "");
    assert_eq!(copy.plates, model.plates);
    assert_eq!(triangles(&copy), triangles(&model));
    let (copy, _) = save_and_open(&model, Format::ThreeMf(None), "");
    assert_eq!(copy.plates, model.plates);
}

#[test]
fn says_what_a_format_loses_of_the_plates() {
    let model = arranged(2);
    assert!(!losses(&model, Format::ThreeMf(Some(Slicer::Bambu))).contains(&Loss::Plates));
    assert!(!losses(&model, Format::ThreeMf(Some(Slicer::Prusa))).contains(&Loss::Plates));
    assert!(losses(&model, Format::Stl).contains(&Loss::Plates));
    assert!(losses(&model, Format::ThreeMf(None)).contains(&Loss::Plates));
    let mut ten = model.clone();
    ten.plates = Some(Plates {
        count: 10,
        ..model.plates.clone().unwrap()
    });
    assert!(losses(&ten, Format::ThreeMf(Some(Slicer::Prusa))).contains(&Loss::PlatesPastNine));
}

#[test]
fn one_file_for_each_plate_has_only_its_parts() {
    let model = arranged(3);
    let plates = plate_models(&model);
    assert_eq!(plates.len(), 3);
    for (index, plate) in plates.iter().enumerate() {
        assert_eq!(plate.parts.len(), 1);
        assert_eq!(plate.parts[0].name, format!("Box {index}"));
        // On the first plate.
        assert_eq!(group_plates(plate), vec![Some(0)]);
    }

    let folder = common::folder();
    let path = folder.join("Dragon.stl");
    let saved = save_plates(&model, &path, Format::Stl, false, &Default::default()).unwrap();
    assert_eq!(
        saved,
        (1..=3)
            .map(|plate| plate_path(&path, plate))
            .collect::<Vec<_>>()
    );
    assert!(folder.join("Dragon plate 2.stl").exists());
    let second = open_file(&saved[1]).unwrap().model;
    assert_eq!(second.triangle_count(), 12);
    // Nothing is replaced unless the person agreed.
    assert!(save_plates(&model, &path, Format::Stl, false, &Default::default()).is_err());
    fs::remove_dir_all(folder).unwrap();
}
