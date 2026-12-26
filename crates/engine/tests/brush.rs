//! Paints with a brush, and checks which part of the surface has the color.

mod common;

use std::f64::consts::PI;

use common::{box_triangles, folder, model};
use stowbench_engine::{
    Command, Dab, Filament, FilamentNumber, Format, Model, PaletteChange, Progress, Slicer,
    Surfaces, open_file, save_copy,
};

type Point = [f64; 3];

/// A box that is white and can be painted with red.
fn white_box(size: [f32; 3]) -> Model {
    colored(&model(&box_triangles([0.0; 3], size)))
}

fn colored(model: &Model) -> Model {
    let filament = |color| Filament {
        name: None,
        profile: None,
        color,
    };
    let add = PaletteChange::Add(vec![filament([255; 3]), filament([255, 0, 0])]);
    Command::Palette(add).run(model).unwrap()
}

/// The dabs of a stroke that is drawn from straight above.
fn stroke(model: &Model, radius: f64, filament: u16, path: &[[f64; 2]]) -> Vec<Dab> {
    let surfaces = Surfaces::new(model, &Progress::default()).unwrap();
    let mut from = None;
    let hits = path.iter().map(|&[x, y]| {
        let down = [0.0, 0.0, -1.0];
        let hit = surfaces.first_hit(model, [x, y, 1000.0], down, &[]);
        let hit = hit.unwrap();
        Dab {
            from: from.replace(hit.point).unwrap_or(hit.point),
            hit,
            eye: [x, y, 1000.0],
            radius,
            filament: FilamentNumber::new(filament).unwrap(),
        }
    });
    hits.collect()
}

/// Every piece of the first part that has the second filament, or that has
/// not.
fn pieces(model: &Model, is_red: bool) -> Vec<[Point; 3]> {
    let part = &model.parts[0];
    let mut found = Vec::new();
    for (index, triangle) in part.mesh.triangles().iter().enumerate() {
        let corners = triangle.map(|corner| part.mesh.points()[corner as usize]);
        let mut add = |corners: [[f32; 3]; 3], filament: Option<FilamentNumber>| {
            if (filament.or(part.filament) == FilamentNumber::new(2)) == is_red {
                found.push(corners.map(|corner| part.placement.apply(corner).map(f64::from)));
            }
        };
        match &part.paint {
            Some(paint) => paint.pieces(index, corners, add),
            None => add(corners, None),
        }
    }
    found
}

fn area(pieces: &[[Point; 3]]) -> f64 {
    let one = |[a, b, c]: &[Point; 3]| {
        let [u, v]: [Point; 2] =
            [b, c].map(|point| std::array::from_fn(|axis| point[axis] - a[axis]));
        let across = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        across.iter().map(|value| value * value).sum::<f64>().sqrt() / 2.0
    };
    pieces.iter().map(one).sum()
}

#[test]
fn a_stroke_on_a_flat_side_has_a_smooth_edge() {
    let old = white_box([40.0, 40.0, 10.0]);
    let radius = 3.0;
    let dabs = stroke(&old, radius, 2, &[[10.0, 12.0], [18.0, 20.0], [30.0, 25.0]]);
    let new = Command::Brush(dabs).run(&old).unwrap();
    assert_eq!(new.triangle_count(), 12);

    // How far a spot is from the way that the middle of the brush went
    let far = |[x, y, _]: Point| {
        let lines = [[10.0, 12.0, 18.0, 20.0], [18.0, 20.0, 30.0, 25.0]];
        let far = lines.map(|[ax, ay, bx, by]: [f64; 4]| {
            let (u, v) = (bx - ax, by - ay);
            let share = (((x - ax) * u + (y - ay) * v) / (u * u + v * v)).clamp(0.0, 1.0);
            (x - ax - u * share).hypot(y - ay - v * share)
        });
        far[0].min(far[1])
    };
    let red = pieces(&new, true);
    for corner in red.as_flattened() {
        assert_eq!(corner[2], 10.0);
        assert!(far(*corner) < radius + 0.3, "{corner:?}");
    }
    for corner in pieces(&new, false).as_flattened() {
        assert!(
            corner[2] < 10.0 || far(*corner) > radius - 0.3,
            "{corner:?}"
        );
    }
    let length = 8.0_f64.hypot(8.0) + 12.0_f64.hypot(5.0);
    let expected = 2.0 * radius * length + PI * radius * radius;
    assert!((area(&red) / expected - 1.0).abs() < 0.02);
    assert!((area(&red) + area(&pieces(&new, false)) - 4800.0).abs() < 0.01);
}

#[test]
fn paint_does_not_go_through_a_thin_wall() {
    // Much thinner than the brush, in the middle and at its edge.
    let old = white_box([30.0, 30.0, 0.5]);
    for spot in [[15.0, 15.0], [29.9, 15.0]] {
        let dabs = stroke(&old, 4.0, 2, &[spot]);
        let new = Command::Brush(dabs).run(&old).unwrap();
        let red = pieces(&new, true);
        let expected = 16.0 * PI * if spot[0] == 15.0 { 1.0 } else { 0.508 };
        assert!((area(&red) / expected - 1.0).abs() < 0.03, "{}", area(&red));
        assert!(red.as_flattened().iter().all(|corner| corner[2] == 0.5));
    }
}

#[test]
fn nothing_is_painted_from_behind() {
    // Without its top, the inside of the bottom can be seen.
    let mut triangles = box_triangles([0.0; 3], [40.0, 40.0, 10.0]);
    triangles.retain(|corners| corners.iter().any(|corner| corner[2] < 5.0));
    let old = colored(&model(&triangles));
    let mut dabs = stroke(&old, 3.0, 2, &[[10.0, 12.0], [30.0, 25.0]]);
    assert!(dabs.iter().all(|dab| !dab.hit.is_front));
    let surfaces = Surfaces::new(&old, &Progress::default()).unwrap();
    let mut new = old.clone();
    for dab in &dabs {
        assert!(!surfaces.paint(&mut new, dab));
    }
    assert_eq!(new, old);

    // From below, it is the front.
    let up = [0.0, 0.0, 1.0];
    let hit = surfaces.first_hit(&old, [10.0, 12.0, -50.0], up, &[]);
    dabs[0].hit = hit.unwrap();
    dabs[0].eye = [10.0, 12.0, -50.0];
    assert!(dabs[0].hit.is_front);
    assert!(surfaces.paint(&mut new, &dabs[0]));
}

#[test]
fn a_brush_stays_on_the_piece_it_touches() {
    // A box inside another one, just below the top.
    let mut triangles = box_triangles([0.0; 3], [20.0; 3]);
    triangles.extend(box_triangles([5.0, 5.0, 5.0], [10.0, 10.0, 14.8]));
    let old = colored(&model(&triangles));
    let dabs = stroke(&old, 2.0, 2, &[[10.0, 10.0]]);
    let red = pieces(&Command::Brush(dabs).run(&old).unwrap(), true);
    assert!(red.as_flattened().iter().all(|corner| corner[2] == 20.0));
}

#[test]
fn painting_back_leaves_nothing_behind() {
    let old = white_box([40.0, 40.0, 10.0]);
    let path = [[10.0, 12.0], [18.0, 20.0]];
    let red = Command::Brush(stroke(&old, 2.0, 2, &path));
    let red = red.run(&old).unwrap();
    // The same again changes nothing.
    let again = stroke(&old, 1.5, 2, &path);
    let mut same = red.clone();
    let surfaces = Surfaces::new(&red, &Progress::default()).unwrap();
    assert!(surfaces.is_for(&same));
    assert!(again.iter().all(|dab| !surfaces.paint(&mut same, dab)));

    let white = Command::Brush(stroke(&old, 4.0, 1, &path));
    let white = white.run(&red).unwrap();
    let paint = white.parts[0].paint.as_ref().unwrap();
    assert!((0..12).all(|index| !paint.is_divided(index) && paint.whole(index).is_none()));
}

#[test]
fn a_brush_works_on_a_stretched_and_mirrored_part() {
    let mut old = white_box([20.0, 20.0, 5.0]);
    old.parts[0].placement.0[0] = [-2.0, 0.0, 0.0, 40.0];
    let dabs = stroke(&old, 3.0, 2, &[[20.0, 10.0]]);
    let red = pieces(&Command::Brush(dabs).run(&old).unwrap(), true);
    assert!((area(&red) / (9.0 * PI) - 1.0).abs() < 0.02);
    assert!(red.as_flattened().iter().all(|corner| corner[2] == 5.0));
}

#[test]
fn prepared_surfaces_give_the_same_first_hit() {
    let model = colored(&Model::ring(20_000));
    let surfaces = Surfaces::new(&model, &Progress::default()).unwrap();
    let mut hits = 0;
    for step in 0..200 {
        let turn = f64::from(step) * 0.7;
        let start = [turn.cos() * 100.0, turn.sin() * 90.0, 60.0];
        let to = [f64::from(step % 13) * 5.0, 20.0, 1.0];
        let direction = std::array::from_fn(|axis| to[axis] - start[axis]);
        let expected = model.first_hit(start, direction, &[]);
        let found = surfaces.first_hit(&model, start, direction, &[]);
        assert_eq!(found.map(|hit| hit.target), expected);
        hits += usize::from(found.is_some());
    }
    assert!(hits > 100, "{hits}");
}

#[test]
fn a_brush_stroke_is_saved_exactly() {
    let old = white_box([40.0, 40.0, 10.0]);
    let dabs = stroke(&old, 2.0, 2, &[[10.0, 12.0], [18.0, 20.0]]);
    let new = Command::Brush(dabs).run(&old).unwrap();
    let folder = folder();
    let path = folder.join("painted.3mf");
    for slicer in [Slicer::Bambu, Slicer::Prusa] {
        // Saving compares every piece of the copy with the model.
        save_copy(&new, &path, Format::ThreeMf(Some(slicer)), true).unwrap();
        let copy = open_file(&path).unwrap().model;
        let sizes = [&new, &copy].map(|model| pieces(model, true).len());
        assert!(sizes[0] > 100 && sizes[0] == sizes[1]);
    }
    std::fs::remove_dir_all(folder).unwrap();
}
