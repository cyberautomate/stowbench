//! Paints up to sharp edges, and between two heights.

mod common;

use common::paint::{Point, area, pieces, white_box};
use common::{box_triangles, folder, model};
use stowbench_engine::{
    Band, Command, FilamentNumber, FillArea, Format, Model, Progress, Slicer, Surfaces, Target,
    fill_area, open_file, save_copy,
};

fn second() -> FilamentNumber {
    FilamentNumber::new(2).unwrap()
}

/// The spot that a line straight down from above meets.
fn from_above(model: &Model, [x, y]: [f64; 2]) -> Target {
    model
        .first_hit([x, y, 1000.0], [0.0, 0.0, -1.0], &[])
        .unwrap()
}

fn edge_fill(model: &Model, spot: [f64; 2], degrees: u8) -> Model {
    let fill = Command::Fill {
        target: from_above(model, spot),
        filament: second(),
        area: FillArea::Edges { degrees },
    };
    fill.run(model).unwrap()
}

#[test]
fn an_edge_fill_stops_at_sharp_edges() {
    let old = white_box([40.0, 30.0, 10.0]);
    let new = edge_fill(&old, [10.0, 10.0], 30);
    let red = pieces(&new, true);
    assert_eq!(red.len(), 2);
    assert!(red.as_flattened().iter().all(|corner| corner[2] == 10.0));
    // With a wide enough angle, it goes round the corners.
    let new = edge_fill(&old, [10.0, 10.0], 90);
    assert_eq!(new.parts[0].filament, Some(second()));
    assert!(new.parts[0].paint.is_none());
}

#[test]
fn an_edge_fill_bends_as_far_as_its_angle() {
    // A roof with two sides at 20 degrees, on a box
    let mut triangles = box_triangles([0.0; 3], [20.0, 20.0, 10.0]);
    triangles.retain(|corners| corners.iter().any(|corner| corner[2] < 10.0));
    let rise = (20_f32.to_radians().tan() * 10.0) + 10.0;
    let (a, b, c, d) = (
        [0.0, 0.0, 10.0],
        [20.0, 0.0, 10.0],
        [20.0, 20.0, 10.0],
        [0.0, 20.0, 10.0],
    );
    let (top_front, top_back) = ([10.0, 0.0, rise], [10.0, 20.0, rise]);
    triangles.extend([
        [a, top_front, top_back],
        [a, top_back, d],
        [top_front, b, c],
        [top_front, c, top_back],
        [a, b, top_front],
        [c, d, top_back],
    ]);
    let old = common::paint::colored(&model(&triangles));
    let count = |model: &Model| pieces(model, true).len();
    assert_eq!(count(&edge_fill(&old, [5.0, 10.0], 39)), 2);
    assert_eq!(count(&edge_fill(&old, [5.0, 10.0], 41)), 4);
}

#[test]
fn an_edge_fill_crosses_a_flipped_face_and_covers_old_paint() {
    let mut triangles = box_triangles([0.0; 3], [40.0, 30.0, 10.0]);
    let top = triangles
        .iter()
        .position(|corners| corners.iter().all(|corner| corner[2] == 10.0))
        .unwrap();
    triangles[top].swap(1, 2);
    let old = common::paint::colored(&model(&triangles));
    let band = Band {
        from: 9.0,
        to: 20.0,
        filament: FilamentNumber::new(1).unwrap(),
    };
    // Divided paint on the sides, which the fill doesn't reach
    let old = Command::Band(Band { from: 5.0, ..band }).run(&old).unwrap();
    let old = edge_fill(&old, [10.0, 10.0], 30);
    let red = pieces(&old, true);
    assert_eq!(red.len(), 2);
    assert!((area(&red) - 1200.0).abs() < 1e-6);
}

#[test]
fn prepared_surfaces_give_the_same_fill() {
    let model = common::paint::colored(&Model::ring(20_000));
    let surfaces = Surfaces::new(&model, &Progress::default()).unwrap();
    for (spot, degrees) in [([30.0, 3.0], 10), ([10.0, -30.0], 25), ([0.0, 35.0], 60)] {
        let target = from_above(&model, spot);
        let area = surfaces.edge_area(&model, target, degrees).unwrap();
        let fast = fill_area(&model, target.part, &area, second());
        assert_eq!(fast, edge_fill(&model, spot, degrees));
        assert!(pieces(&fast, true).len() > 1);
    }
}

/// The height of the middle of a piece
fn middle(corners: &[Point; 3]) -> f64 {
    corners.iter().map(|corner| corner[2]).sum::<f64>() / 3.0
}

#[test]
fn a_band_has_clean_edges_on_large_triangles() {
    let old = white_box([40.0, 30.0, 10.0]);
    let band = Band {
        from: 2.5,
        to: 6.0,
        filament: second(),
    };
    let new = Command::Band(band).run(&old).unwrap();
    let red = pieces(&new, true);
    // Each side is two triangles, and the band divides them finely.
    assert!(red.len() > 100);
    let expected = 3.5 * 140.0;
    assert!((area(&red) / expected - 1.0).abs() < 0.01, "{}", area(&red));
    for piece in &red {
        assert!((2.45..=6.05).contains(&middle(piece)), "{piece:?}");
    }
    for piece in &pieces(&new, false) {
        assert!(!(2.55..=5.95).contains(&middle(piece)), "{piece:?}");
    }
    // Upside down is the same.
    let turned = Band {
        from: 6.0,
        to: 2.5,
        ..band
    };
    assert_eq!(Command::Band(turned).run(&old).unwrap(), new);
}

#[test]
fn a_band_around_everything_covers_the_parts() {
    let old = white_box([40.0, 30.0, 10.0]);
    let band = Band {
        from: -1.0,
        to: 11.0,
        filament: second(),
    };
    let new = Command::Band(band).run(&old).unwrap();
    assert_eq!(new.parts[0].filament, Some(second()));
    assert!(new.parts[0].paint.is_none());
    // Nothing changes where it has that filament already.
    assert_eq!(Command::Band(band).run(&new).unwrap(), new);
    let above = Band {
        from: 20.0,
        to: 30.0,
        ..band
    };
    assert_eq!(Command::Band(above).run(&old).unwrap(), old);
}

#[test]
fn a_band_is_saved_exactly() {
    let old = white_box([40.0, 30.0, 10.0]);
    let band = Band {
        from: 2.5,
        to: 6.0,
        filament: second(),
    };
    let new = Command::Band(band).run(&old).unwrap();
    let folder = folder();
    let path = folder.join("band.3mf");
    for slicer in [Slicer::Bambu, Slicer::Prusa] {
        save_copy(&new, &path, Format::ThreeMf(Some(slicer)), true).unwrap();
        let copy = open_file(&path).unwrap().model;
        assert_eq!(pieces(&copy, true).len(), pieces(&new, true).len());
    }
    std::fs::remove_dir_all(folder).unwrap();
}
