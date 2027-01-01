//! Shapes: a box, cylinder, cone or sphere added as a new part, on a face
//! or alone.

mod common;

use std::f64::consts::PI;

use common::{box_triangles, corners, model};
use stowbench_engine::{
    Command, EditError, History, MeshCheck, Model, OnFace, Plane, SINK, Shape, ShapeEdit, add_shape,
};

/// A box 80 by 40 by 10 mm.
fn block() -> Model {
    model(&box_triangles([0.0; 3], [80.0, 40.0, 10.0]))
}

fn on_top(shape: Shape) -> ShapeEdit {
    ShapeEdit {
        shape,
        on: Some(OnFace {
            part: 0,
            place: Plane {
                point: [40.0, 20.0, 10.0],
                normal: [0.0, 0.0, 1.0],
            },
        }),
        turn: 0.0,
        filament: None,
    }
}

fn alone(shape: Shape) -> ShapeEdit {
    ShapeEdit {
        on: None,
        ..on_top(shape)
    }
}

fn volume(model: &Model, part: usize) -> f64 {
    corners(&model.parts[part].mesh)
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

/// The lowest and highest corner of a part.
fn extent(model: &Model, part: usize) -> ([f64; 3], [f64; 3]) {
    let bounds = model.parts[part].bounds().unwrap();
    (bounds.min.map(f64::from), bounds.max.map(f64::from))
}

fn near(a: f64, b: f64, within: f64) -> bool {
    (a - b).abs() <= within
}

const SHAPES: [Shape; 4] = [
    Shape::Box {
        width: 20.0,
        depth: 10.0,
        height: 5.0,
    },
    Shape::Cylinder {
        diameter: 12.0,
        height: 6.0,
    },
    Shape::Cone {
        diameter: 12.0,
        height: 9.0,
    },
    Shape::Sphere { diameter: 14.0 },
];

#[test]
fn each_shape_alone_is_closed_and_as_big_as_asked() {
    let expected = [
        (20.0 * 10.0 * 5.0, [20.0, 10.0, 5.0]),
        (PI * 36.0 * 6.0, [12.0, 12.0, 6.0]),
        (PI * 36.0 * 9.0 / 3.0, [12.0, 12.0, 9.0]),
        (4.0 / 3.0 * PI * 343.0, [14.0, 14.0, 14.0]),
    ];
    for (shape, (cubic, size)) in SHAPES.into_iter().zip(expected) {
        let new = add_shape(&block(), &alone(shape)).unwrap();
        assert_eq!(new.parts.len(), 2);
        let check = MeshCheck::of(&new.parts[1].mesh).unwrap();
        assert_eq!(check.problems, [], "{shape:?}");
        // Round shapes are a little smaller than true circles.
        let got = volume(&new, 1);
        assert!(
            got <= cubic + 1e-6 && got > cubic * 0.995,
            "{shape:?}: {got}"
        );
        let (low, high) = extent(&new, 1);
        for axis in 0..3 {
            assert!(near(high[axis] - low[axis], size[axis], 0.02), "{shape:?}");
        }
    }
}

#[test]
fn a_shape_alone_is_a_new_group_beside_the_model_on_the_plate() {
    let old = block();
    let new = add_shape(&old, &alone(SHAPES[1])).unwrap();
    assert_eq!(new.groups.len(), old.groups.len() + 1);
    assert_eq!(new.parts[1].group, new.groups.len() - 1);
    assert_eq!(new.groups.last().unwrap().as_deref(), Some("Cylinder"));
    let (low, _) = extent(&new, 1);
    assert!(near(low[0], 80.0 + stowbench_engine::GAP, 0.01));
    assert!(near(low[2], 0.0, 1e-6));
    assert_eq!(new.parts[0], old.parts[0]);
}

#[test]
fn a_shape_on_a_face_stands_on_it_and_joins_its_group() {
    for shape in SHAPES {
        let new = add_shape(&block(), &on_top(shape)).unwrap();
        assert_eq!(new.groups.len(), block().groups.len());
        assert_eq!(new.parts[1].group, new.parts[0].group);
        assert_eq!(new.parts[1].name, shape.name());
        let check = MeshCheck::of(&new.parts[1].mesh).unwrap();
        assert_eq!(check.problems, [], "{shape:?}");
        let (low, high) = extent(&new, 1);
        assert!(near(low[2], 10.0 - SINK, 1e-4), "{shape:?}");
        let tall = match shape {
            Shape::Box { height, .. }
            | Shape::Cylinder { height, .. }
            | Shape::Cone { height, .. } => height,
            Shape::Sphere { diameter } => diameter - SINK,
        };
        assert!(near(high[2], 10.0 + tall, 1e-4), "{shape:?}");
        assert!(near((low[0] + high[0]) / 2.0, 40.0, 1e-4));
        assert!(near((low[1] + high[1]) / 2.0, 20.0, 1e-4));
    }
}

#[test]
fn a_shape_on_a_side_face_points_out_of_it() {
    let mut edit = on_top(SHAPES[1]);
    edit.on = Some(OnFace {
        part: 0,
        place: Plane {
            point: [80.0, 20.0, 5.0],
            normal: [1.0, 0.0, 0.0],
        },
    });
    let small = Shape::Cylinder {
        diameter: 8.0,
        height: 6.0,
    };
    edit.shape = small;
    let new = add_shape(&block(), &edit).unwrap();
    let (low, high) = extent(&new, 1);
    assert!(near(low[0], 80.0 - SINK, 1e-4));
    assert!(near(high[0], 86.0, 1e-4));
}

#[test]
fn a_turned_box_is_turned() {
    let mut edit = alone(SHAPES[0]);
    edit.turn = 90.0;
    let new = add_shape(&block(), &edit).unwrap();
    let (low, high) = extent(&new, 1);
    assert!(near(high[0] - low[0], 10.0, 1e-4));
    assert!(near(high[1] - low[1], 20.0, 1e-4));
}

#[test]
fn a_shape_too_big_for_the_face_or_of_no_size_is_refused() {
    let big = Shape::Cylinder {
        diameter: 45.0,
        height: 5.0,
    };
    assert_eq!(add_shape(&block(), &on_top(big)), Err(EditError::OffFace));
    let flat = Shape::Box {
        width: 10.0,
        depth: 0.0,
        height: 5.0,
    };
    assert_eq!(
        add_shape(&block(), &alone(flat)),
        Err(EditError::NotAboveZero)
    );
}

#[test]
fn adding_a_shape_is_one_step_that_undo_takes_back() {
    let old = block();
    let mut history = History::new(old.clone());
    history.apply(Command::Shape(alone(SHAPES[3]))).unwrap();
    assert_eq!(history.model().parts.len(), 2);
    assert!(history.undo());
    assert_eq!(**history.model(), old);
}
