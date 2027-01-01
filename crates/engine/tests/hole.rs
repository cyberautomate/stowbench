//! Holes: round or square, into a flat face to a depth or all the way
//! through.

mod common;

use std::f64::consts::PI;

use common::{Triangle, box_triangles, model, volume};
use stowbench_engine::{
    Command, EditError, History, HoleEdit, HoleShape, MeshCheck, Model, Plane, add_hole,
};

/// A box 80 by 40 by 10 mm.
fn block() -> Model {
    model(&box_triangles([0.0; 3], [80.0, 40.0, 10.0]))
}

fn on_top(shape: HoleShape, depth: Option<f64>) -> HoleEdit {
    HoleEdit {
        part: 0,
        place: Plane {
            point: [40.0, 20.0, 10.0],
            normal: [0.0, 0.0, 1.0],
        },
        shape,
        depth,
        turn: 0.0,
    }
}

fn is_closed(model: &Model) {
    let check = MeshCheck::of(&model.parts[0].mesh).unwrap();
    assert_eq!(check.problems, []);
}

const BLOCK: f64 = 80.0 * 40.0 * 10.0;

#[test]
fn a_round_hole_to_a_depth_takes_out_a_cylinder() {
    let edit = on_top(HoleShape::Round { diameter: 8.0 }, Some(4.0));
    let new = add_hole(&block(), &edit).unwrap();
    is_closed(&new);
    let taken = BLOCK - volume(&new);
    let cylinder = PI * 16.0 * 4.0;
    assert!(
        taken <= cylinder + 1e-3 && taken > cylinder * 0.99,
        "{taken}"
    );
}

#[test]
fn a_square_hole_through_the_part_takes_out_a_column() {
    let edit = on_top(HoleShape::Square { side: 6.0 }, None);
    let new = add_hole(&block(), &edit).unwrap();
    is_closed(&new);
    assert!((BLOCK - volume(&new) - 36.0 * 10.0).abs() < 1e-3);
    // It comes out of the bottom.
    let points = new.parts[0].mesh.points();
    let bottom_corners = points
        .iter()
        .filter(|p| p[2] == 0.0 && (p[0] - 40.0).abs() <= 3.001 && (p[1] - 20.0).abs() <= 3.001)
        .count();
    assert_eq!(bottom_corners, 4);
}

#[test]
fn a_turned_square_hole_is_turned() {
    let mut edit = on_top(HoleShape::Square { side: 6.0 }, Some(2.0));
    edit.turn = 45.0;
    let new = add_hole(&block(), &edit).unwrap();
    let points = new.parts[0].mesh.points();
    let widest = points
        .iter()
        .filter(|p| (p[2] - 8.0).abs() < 1e-4)
        .map(|p| (f64::from(p[0]) - 40.0).abs())
        .fold(0.0, f64::max);
    assert!((widest - 3.0 * 2f64.sqrt()).abs() < 1e-4, "{widest}");
}

#[test]
fn a_hole_through_a_side_comes_out_of_the_other_side() {
    let mut edit = on_top(HoleShape::Round { diameter: 5.0 }, None);
    edit.place = Plane {
        point: [80.0, 20.0, 5.0],
        normal: [1.0, 0.0, 0.0],
    };
    let new = add_hole(&block(), &edit).unwrap();
    is_closed(&new);
    let taken = BLOCK - volume(&new);
    let column = PI * 6.25 * 80.0;
    assert!(taken <= column + 1e-3 && taken > column * 0.99, "{taken}");
}

#[test]
fn a_hole_near_the_edge_or_too_deep_is_refused() {
    let mut edit = on_top(HoleShape::Round { diameter: 6.0 }, Some(3.0));
    edit.place.point = [2.0, 20.0, 10.0];
    assert_eq!(add_hole(&block(), &edit), Err(EditError::HoleNearEdge));
    let deep = on_top(HoleShape::Round { diameter: 6.0 }, Some(12.0));
    assert_eq!(add_hole(&block(), &deep), Err(EditError::HoleBreaksThrough));
    let nothing = on_top(HoleShape::Square { side: 0.0 }, None);
    assert_eq!(add_hole(&block(), &nothing), Err(EditError::NotAboveZero));
}

#[test]
fn a_hole_through_needs_a_flat_face_straight_opposite() {
    // The bottom slopes, from 0 at one end to 5 mm at the other.
    let wedge: Vec<Triangle> = box_triangles([0.0; 3], [80.0, 40.0, 10.0])
        .into_iter()
        .map(|triangle| triangle.map(|[x, y, z]| [x, y, if z == 0.0 { x / 16.0 } else { z }]))
        .collect();
    let wedge = model(&wedge);
    let edit = on_top(HoleShape::Round { diameter: 6.0 }, None);
    assert_eq!(add_hole(&wedge, &edit), Err(EditError::NoFarFace));
    // A hole to a depth is fine.
    let shallow = on_top(HoleShape::Round { diameter: 6.0 }, Some(3.0));
    assert!(add_hole(&wedge, &shallow).is_ok());
}

#[test]
fn adding_a_hole_is_one_step_that_undo_takes_back() {
    let old = block();
    let mut history = History::new(old.clone());
    let edit = on_top(HoleShape::Round { diameter: 6.0 }, None);
    history.apply(Command::Hole(edit)).unwrap();
    assert_ne!(**history.model(), old);
    assert!(history.undo());
    assert_eq!(**history.model(), old);
}
