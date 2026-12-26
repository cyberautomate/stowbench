//! Changes the palette and fills areas, and checks where each color ends up.

mod common;

use std::sync::Arc;

use common::{box_triangles, folder, model, sample_path};
use stowbench_engine::{
    Command, Filament, FilamentNumber, FillArea, Format, Loss, Model, PaletteChange, Slicer,
    Target, losses, open_file, save_copy,
};

fn number(value: u16) -> FilamentNumber {
    FilamentNumber::new(value).unwrap()
}

fn filament(name: &str, color: [u8; 3]) -> Filament {
    Filament {
        name: Some(name.to_owned()),
        profile: None,
        color,
    }
}

fn change(model: &Model, change: PaletteChange) -> Model {
    Command::Palette(change).run(model).unwrap()
}

fn fill(model: &Model, target: Target, filament: u16, area: FillArea) -> Model {
    let filament = number(filament);
    let fill = Command::Fill {
        target,
        filament,
        area,
    };
    fill.run(model).unwrap()
}

/// The surface that each filament covers in the whole model, in the order of
/// the palette. The first number is for spots without one.
fn areas(model: &Model) -> Vec<f64> {
    let mut areas = vec![0.0; model.palette.len() + 1];
    for part in &model.parts {
        for (index, triangle) in part.mesh.triangles().iter().enumerate() {
            let corners = triangle.map(|corner| part.mesh.points()[corner as usize]);
            let mut add = |corners: [[f32; 3]; 3], filament: Option<FilamentNumber>| {
                let [a, b, c] = corners.map(|corner| part.placement.apply(corner).map(f64::from));
                let ab: [f64; 3] = std::array::from_fn(|axis| b[axis] - a[axis]);
                let ac: [f64; 3] = std::array::from_fn(|axis| c[axis] - a[axis]);
                let across = [
                    ab[1] * ac[2] - ab[2] * ac[1],
                    ab[2] * ac[0] - ab[0] * ac[2],
                    ab[0] * ac[1] - ab[1] * ac[0],
                ];
                let area = across.iter().map(|value| value * value).sum::<f64>().sqrt() / 2.0;
                let filament = filament.or(part.filament);
                areas[filament.map_or(0, |number| usize::from(number.get()))] += area;
            };
            match &part.paint {
                Some(paint) => paint.pieces(index, corners, add),
                None => add(corners, None),
            }
        }
    }
    areas.iter().map(|area| area.round()).collect()
}

/// Looks straight down at a spot.
fn above(model: &Model, x: f64, y: f64) -> Option<Target> {
    model.first_hit([x, y, 1000.0], [0.0, 0.0, -1.0], &[])
}

/// Two loose boxes in one part, painted in white and red.
fn two_boxes() -> Model {
    let mut triangles = box_triangles([0.0; 3], [10.0; 3]);
    triangles.extend(box_triangles([20.0, 0.0, 0.0], [10.0, 10.0, 20.0]));
    let filaments = vec![
        filament("White", [255; 3]),
        filament("Red", [255, 0, 0]),
        filament("Blue", [0, 0, 255]),
    ];
    let plain = model(&triangles);
    assert_eq!(areas(&plain), [1600.0]);
    change(&plain, PaletteChange::Add(filaments))
}

#[test]
fn a_plain_model_gets_the_first_filament() {
    assert_eq!(areas(&two_boxes()), [0.0, 1600.0, 0.0, 0.0]);
}

#[test]
fn a_fill_stops_where_the_shape_or_the_color_ends() {
    let old = two_boxes();
    let target = above(&old, 5.0, 4.0).unwrap();
    let new = fill(&old, target, 2, FillArea::Connected);
    assert_eq!(areas(&new), [0.0, 1000.0, 600.0, 0.0]);
    assert!(Arc::ptr_eq(&new.parts[0].mesh, &old.parts[0].mesh));
    // Doing it again changes nothing at all.
    let again = fill(&new, target, 2, FillArea::Connected);
    let paint = |model: &Model| model.parts[0].paint.clone().unwrap();
    assert!(Arc::ptr_eq(&paint(&new), &paint(&again)));

    let all = fill(&new, target, 3, FillArea::Part);
    assert_eq!(areas(&all), [0.0, 0.0, 0.0, 1600.0]);
    assert!(all.parts[0].paint.is_none());
}

#[test]
fn a_fill_changes_a_brush_stroke_and_nothing_else() {
    let old = open_file(&sample_path("prusaslicer-painted.3mf")).unwrap();
    let old = old.model;
    let before = areas(&old);
    let bounds = old.bounds().unwrap();
    // Try many spots. Each fill moves some surface to the new filament.
    let red = PaletteChange::Add(vec![filament("New", [1, 2, 3])]);
    let old = change(&old, red);
    let new = old.palette.len() as u16;
    let mut sizes = Vec::new();
    for step in 0..40 {
        let at = |axis: usize, step: u32| {
            f64::from(bounds.min[axis] + bounds.size()[axis] * (step as f32 + 0.5) / 7.0)
        };
        let Some(target) = above(&old, at(0, step % 7), at(1, step / 7)) else {
            continue;
        };
        let after = areas(&fill(&old, target, new, FillArea::Connected));
        let changed: Vec<_> = before.iter().zip(&after).filter(|(a, b)| a != b).collect();
        assert_eq!(changed.len(), 1, "{before:?} {after:?}");
        sizes.push(after[usize::from(new)]);
    }
    sizes.sort_by(f64::total_cmp);
    sizes.dedup();
    assert!(sizes.len() > 1, "{sizes:?}");
}

#[test]
fn a_line_hits_the_nearest_visible_part_where_it_sits() {
    let mut model = two_boxes();
    let mut second = model.parts[0].clone();
    // Twice as high and mirrored
    second.placement.0[2] = [0.0, 0.0, 2.0, 5.0];
    second.placement.0[0] = [-1.0, 0.0, 0.0, 30.0];
    model.parts.push(second);
    let hit = |visible: &[bool]| {
        let target = model.first_hit([5.0, 4.0, 1000.0], [0.0, 0.0, -1.0], visible);
        let target = target.unwrap();
        let part = &model.parts[target.part];
        let corners = part.mesh.triangles()[target.triangle];
        let [a, b, c] =
            corners.map(|corner| part.placement.apply(part.mesh.points()[corner as usize]));
        let [x, y] = target.along;
        let spot: [f32; 3] = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * x + (c[k] - a[k]) * y);
        (target.part, spot.map(f32::round))
    };
    assert_eq!(hit(&[true, true]), (1, [5.0, 4.0, 45.0]));
    assert_eq!(hit(&[true, false]), (0, [5.0, 4.0, 10.0]));
    assert_eq!(above(&model, 15.0, 4.0), None);
}

#[test]
fn removing_a_filament_moves_the_others_up() {
    let old = two_boxes();
    let target = above(&old, 5.0, 4.0).unwrap();
    let painted = fill(&old, target, 3, FillArea::Connected);
    assert!(painted.uses(number(1)) && !painted.uses(number(2)) && painted.uses(number(3)));
    let names = |model: &Model| -> Vec<_> {
        let palette = model.palette.iter();
        palette.map(|f| f.name.clone().unwrap()).collect()
    };

    let remove = |number, replacement| PaletteChange::Remove {
        number,
        replacement,
    };
    let unused = change(&painted, remove(number(2), None));
    assert_eq!(names(&unused), ["White", "Blue"]);
    assert_eq!(areas(&unused), [0.0, 1000.0, 600.0]);
    let replaced = change(&painted, remove(number(1), Some(number(2))));
    assert_eq!(names(&replaced), ["Red", "Blue"]);
    assert_eq!(areas(&replaced), [0.0, 1000.0, 600.0]);

    // Without any filaments it is a plain model again.
    let mut plain = replaced;
    for _ in 0..2 {
        plain = change(&plain, remove(number(1), None));
    }
    assert_eq!(areas(&plain), [1600.0]);
    assert!(plain.palette.is_empty() && plain.parts[0].paint.is_none());
}

#[test]
fn a_painted_stl_can_be_saved_with_its_colors() {
    let old = two_boxes();
    let target = above(&old, 5.0, 4.0).unwrap();
    let painted = fill(&old, target, 2, FillArea::Connected);
    let folder = folder();
    let path = folder.join("painted.3mf");
    for slicer in [None, Some(Slicer::Bambu), Some(Slicer::Prusa)] {
        save_copy(&painted, &path, Format::ThreeMf(slicer), true).unwrap();
        let copy = open_file(&path).unwrap().model;
        // A file for other programs only lists the colors that are used.
        let areas = areas(&copy);
        assert_eq!(areas[..3], [0.0, 1000.0, 600.0], "{slicer:?}");
        assert_eq!(copy.palette[1].color, [255, 0, 0]);
    }
    std::fs::remove_dir_all(folder).unwrap();

    // Bambu Studio only knows the names of its own filaments.
    let bambu = Format::ThreeMf(Some(Slicer::Bambu));
    assert!(losses(&painted, bambu).contains(&Loss::FilamentNames));
    let mut plain = painted;
    for filament in &mut plain.palette {
        filament.name = None;
    }
    assert!(!losses(&plain, bambu).contains(&Loss::FilamentNames));
}
