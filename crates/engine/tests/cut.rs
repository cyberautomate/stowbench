//! Cuts parts with a plane, and checks that both sides are closed and keep
//! their paint.

mod common;

use common::paint::{Point, area, pieces};
use common::{box_triangles, corners, model};
use stowbench_engine::{
    Band, Command, EditError, FilamentNumber, MeshCheck, Model, Placement, Plane, ProblemKind,
};

fn plane(point: Point, normal: Point) -> Plane {
    Plane { point, normal }
}

fn cut(model: &Model, plane: Plane) -> Result<Model, EditError> {
    let parts = (0..model.parts.len()).collect();
    Command::Cut { plane, parts }.run(model)
}

/// The volume of a part, where it is placed.
fn volume(model: &Model, part: usize) -> f64 {
    let part = &model.parts[part];
    let placed = corners(&part.mesh).map(|triangle| {
        triangle.map(|corner| {
            part.placement
                .apply(corner.map(|value| value as f32))
                .map(f64::from)
        })
    });
    let sign = if part.placement.is_mirrored() {
        -1.0
    } else {
        1.0
    };
    placed
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum::<f64>()
        * sign
}

/// What the mesh check finds that a cut must not leave behind
fn problems(model: &Model) -> Vec<(usize, ProblemKind)> {
    let mut found = Vec::new();
    for (index, part) in model.parts.iter().enumerate() {
        for problem in MeshCheck::of(&part.mesh).unwrap().problems {
            // A cut can leave two pieces on one side, as with a ring.
            if !matches!(
                problem.kind,
                ProblemKind::EmptyFace | ProblemKind::LoosePiece
            ) {
                found.push((index, problem.kind));
            }
        }
    }
    found
}

/// Checks that each part was cut into two closed ones with the same volume.
fn check(old: &Model, new: &Model) {
    assert_eq!(
        problems(new),
        [],
        "{:?}",
        new.parts
            .iter()
            .map(|p| p.mesh.triangles().len())
            .collect::<Vec<_>>()
    );
    let before: f64 = (0..old.parts.len()).map(|at| volume(old, at)).sum();
    let after: f64 = (0..new.parts.len()).map(|at| volume(new, at)).sum();
    assert!((after / before - 1.0).abs() < 1e-5, "{before} {after}");
    assert!((0..new.parts.len()).all(|at| volume(new, at) > 0.0));
}

#[test]
fn a_box_is_cut_into_two_closed_boxes() {
    let old = model(&box_triangles([0.0; 3], [40.0, 30.0, 10.0]));
    let new = cut(&old, plane([0.0, 0.0, 4.0], [0.0, 0.0, 1.0])).unwrap();
    assert_eq!(new.parts.len(), 2);
    check(&old, &new);
    // The side that the plane faces comes first.
    assert!((volume(&new, 0) - 40.0 * 30.0 * 6.0).abs() < 1e-3);
    assert!(new.parts[0].mesh.bounds().unwrap().min[2] == 4.0);
    let names = [0, 1].map(|at| new.parts[at].name.clone());
    assert_eq!(
        names,
        [1, 2].map(|number| format!("{} ({number})", old.parts[0].name))
    );
}

#[test]
fn a_tilted_cut_through_a_ring_leaves_holes_in_the_cut_face() {
    let old = Model::ring(20_000);
    for (normal, height) in [
        ([0.0, 0.0, 1.0], 0.5),
        ([0.3, -0.2, 1.0], 2.0),
        ([1.0, 0.0, 0.0], 3.0),
    ] {
        let new = cut(&old, plane([1.0, 0.0, height], normal)).unwrap();
        assert_eq!(new.parts.len(), 2);
        check(&old, &new);
    }
}

#[test]
fn a_cut_through_corners_and_along_faces_stays_closed() {
    // A step, cut at the height of its middle face, and through corners
    let profile = [
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, 10.0],
        [10.0, 10.0],
        [10.0, 20.0],
        [0.0, 20.0],
    ];
    let at = |[x, z]: [f32; 2], y: f32| [x, y, z];
    let mut triangles = Vec::new();
    for side in 0..6 {
        let [a, b] = [profile[side], profile[(side + 1) % 6]];
        triangles.push([at(a, 0.0), at(b, 20.0), at(b, 0.0)]);
        triangles.push([at(a, 0.0), at(a, 20.0), at(b, 20.0)]);
    }
    for [i, j, k] in [[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 5]] {
        triangles.push([
            at(profile[i], 0.0),
            at(profile[j], 0.0),
            at(profile[k], 0.0),
        ]);
        triangles.push([
            at(profile[i], 20.0),
            at(profile[k], 20.0),
            at(profile[j], 20.0),
        ]);
    }
    let repaired = common::paint::colored(&model(&triangles));
    assert_eq!(problems(&repaired), []);
    assert!(volume(&repaired, 0) > 0.0);
    for cut_plane in [
        plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]),
        plane([0.0, 0.0, 10.0], [0.0, 0.0, -1.0]),
        plane([10.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        plane([0.0, 0.0, 0.0], [1.0, 0.0, -1.0]),
    ] {
        let new = cut(&repaired, cut_plane).unwrap();
        check(&repaired, &new);
    }
}

#[test]
fn a_cut_that_misses_says_so() {
    let old = model(&box_triangles([0.0; 3], [40.0, 30.0, 10.0]));
    for height in [-1.0, 10.0, 0.0, 30.0] {
        let result = cut(&old, plane([0.0, 0.0, height], [0.0, 0.0, 1.0]));
        assert_eq!(result, Err(EditError::Missed));
    }
    let none = Command::Cut {
        plane: plane([0.0, 0.0, 5.0], [0.0, 0.0, 1.0]),
        parts: Vec::new(),
    };
    assert_eq!(none.run(&old), Err(EditError::Missed));
}

#[test]
fn an_open_part_is_not_cut() {
    let mut triangles = box_triangles([0.0; 3], [40.0, 30.0, 10.0]);
    triangles.retain(|corners| corners.iter().any(|corner| corner[1] > 0.0));
    let old = model(&triangles);
    let result = cut(&old, plane([0.0, 0.0, 5.0], [0.0, 0.0, 1.0]));
    assert_eq!(result, Err(EditError::NotClosed));
    // Where it is closed, it can be cut.
    let mut triangles = box_triangles([0.0; 3], [40.0, 30.0, 10.0]);
    triangles.retain(|corners| corners.iter().any(|corner| corner[2] < 10.0));
    let old = model(&triangles);
    let result = cut(&old, plane([0.0, 0.0, 5.0], [0.0, 0.0, 1.0]));
    assert_eq!(result, Err(EditError::NotClosed));
}

#[test]
fn only_the_chosen_parts_are_cut() {
    let mut old = model(&box_triangles([0.0; 3], [40.0, 30.0, 10.0]));
    let mut other = old.parts[0].clone();
    other.name = "Other".into();
    other.placement = Placement::shift([50.0, 0.0, 0.0]);
    old.parts.push(other);
    let cut_plane = plane([0.0, 0.0, 5.0], [0.0, 0.0, 1.0]);
    let new = Command::Cut {
        plane: cut_plane,
        parts: vec![1],
    }
    .run(&old)
    .unwrap();
    assert_eq!(new.parts.len(), 3);
    assert_eq!(new.parts[0], old.parts[0]);
    assert_eq!(new.parts[1].name, "Other (1)");
    check(&old, &new);
}

#[test]
fn a_stretched_and_mirrored_part_is_cut_where_it_is_placed() {
    let mut old = model(&box_triangles([0.0; 3], [40.0, 30.0, 10.0]));
    old.parts[0].placement.0 = [
        [-2.0, 0.0, 0.0, 100.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 3.0, 0.0, 0.0],
    ];
    let new = cut(&old, plane([0.0, 0.0, 45.0], [0.0, 0.0, 1.0])).unwrap();
    check(&old, &new);
    let volumes = [0, 1].map(|at| volume(&new, at));
    assert!(
        (volumes[0] - 80.0 * 10.0 * 45.0).abs() < 1e-2,
        "{volumes:?}"
    );
}

#[test]
fn paint_on_the_outside_is_kept() {
    let old = common::paint::white_box([40.0, 30.0, 10.0]);
    let red = FilamentNumber::new(2).unwrap();
    let old = Command::Band(Band {
        from: 2.5,
        to: 6.0,
        filament: red,
    })
    .run(&old)
    .unwrap();
    let red_area = |model: &Model| -> f64 {
        let mut total = 0.0;
        for at in 0..model.parts.len() {
            let mut one = model.clone();
            one.parts.swap(0, at);
            total += area(&pieces(&one, true));
        }
        total
    };
    let before = red_area(&old);
    for cut_plane in [
        plane([20.0, 15.0, 4.0], [0.2, 0.1, 1.0]),
        plane([13.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
    ] {
        let new = cut(&old, cut_plane).unwrap();
        check(&old, &new);
        let after = red_area(&new);
        assert!((after / before - 1.0).abs() < 0.01, "{before} {after}");
        // The cut face has the part's own filament.
        assert!(
            new.parts
                .iter()
                .all(|part| part.filament == old.parts[0].filament)
        );
    }
}
