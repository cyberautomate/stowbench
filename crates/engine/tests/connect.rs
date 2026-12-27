//! Finds the faces of a cut, puts matching holes in them, and checks that
//! the parts stay closed, the holes line up, and pegs fit.

mod common;

use common::{box_triangles, corners, model};
use stowbench_engine::{
    CLEARANCE, Command, EditError, MeshCheck, Model, Peg, PegShape, Placement, Plane, ProblemKind,
    best_spots, clearance_test, joints,
};

/// A box of 20 mm, cut across at the given height.
fn cut_box(height: f32, at: f64) -> Model {
    let model = model(&box_triangles([0.0; 3], [20.0, 20.0, height]));
    Command::Cut {
        plane: Plane {
            point: [0.0, 0.0, at],
            normal: [0.0, 0.0, 1.0],
        },
        parts: vec![0],
    }
    .run(&model)
    .unwrap()
}

/// The volume of a part, where it is placed.
fn volume(model: &Model, part: usize) -> f64 {
    let part = &model.parts[part];
    corners(&part.mesh)
        .map(|triangle| {
            triangle.map(|corner| {
                part.placement
                    .apply(corner.map(|value| value as f32))
                    .map(f64::from)
            })
        })
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

/// Checks that every part is closed and has no faces the wrong way round.
fn check(model: &Model) {
    for (index, part) in model.parts.iter().enumerate() {
        let check = MeshCheck::of(&part.mesh).unwrap();
        let serious: Vec<_> = check
            .problems
            .iter()
            .filter(|found| !matches!(found.kind, ProblemKind::EmptyFace | ProblemKind::LoosePiece))
            .map(|found| (found.kind, found.count))
            .collect();
        assert_eq!(serious, [], "part {index} {}", part.name);
        assert!(volume(model, index) > 0.0, "part {index}");
    }
}

fn connect(model: &Model, spots: Vec<[f64; 3]>, peg: Peg) -> Result<Model, EditError> {
    let joint = &joints(model, &[])[0];
    Command::Connect {
        parts: joint.parts,
        plane: joint.plane,
        spots,
        peg,
    }
    .run(model)
}

/// The area of a round hole of `peg`, as the outline of 48 sides gives it.
fn round_area(radius: f64) -> f64 {
    let sides = 48.0;
    sides / 2.0 * radius * radius * (std::f64::consts::TAU / sides).sin()
}

#[test]
fn the_two_faces_of_a_cut_are_found() {
    let model = cut_box(20.0, 10.0);
    let found = joints(&model, &[]);
    assert_eq!(found.len(), 1);
    let joint = &found[0];
    assert_eq!(joint.parts, [0, 1]);
    assert!((joint.area - 400.0).abs() < 20.0, "{}", joint.area);
    assert!((joint.plane.point[2] - 10.0).abs() < 1e-4);
    // Out of the first part, which is the one above.
    assert!(
        (joint.plane.normal[2] + 1.0).abs() < 1e-6 || (joint.plane.normal[2] - 1.0).abs() < 1e-6
    );
    let spots = best_spots(&model, joint, &Peg::default(), 1);
    assert_eq!(spots.len(), 1);
    let [x, y, z] = spots[0];
    assert!((x - 10.0).abs() < 1.0 && (y - 10.0).abs() < 1.0, "{x} {y}");
    assert!((z - 10.0).abs() < 1e-4);
    let two = best_spots(&model, joint, &Peg::default(), 2);
    assert_eq!(two.len(), 2);
}

#[test]
fn round_holes_line_up_and_pegs_are_added() {
    let old = cut_box(20.0, 10.0);
    let joint = &joints(&old, &[])[0];
    let spots = best_spots(&old, joint, &Peg::default(), 2);
    let new = connect(&old, spots.clone(), Peg::default()).unwrap();
    check(&new);
    assert_eq!(new.parts.len(), 4);
    assert_eq!(new.parts[2].name, "Peg 1");
    assert_eq!(new.parts[3].name, "Peg 2");
    // Each part loses two holes of 5 mm deep, 0.2 mm wider than the peg.
    let hole = round_area(2.5 + CLEARANCE) * 5.0;
    for part in [0, 1] {
        let lost = volume(&old, part) - volume(&new, part);
        assert!((lost - 2.0 * hole).abs() < 0.5, "part {part} lost {lost}");
    }
    // The peg is as long as both holes, less the clearance at each end.
    let peg = round_area(2.5) * 2.0 * (5.0 - CLEARANCE);
    assert!((volume(&new, 2) - peg).abs() < 0.1, "{}", volume(&new, 2));
    // The new points on the face are the same in both parts.
    let on_face = |part: usize| {
        let mut found: Vec<[i64; 2]> = new.parts[part]
            .mesh
            .points()
            .iter()
            .filter(|p| (p[2] - 10.0).abs() < 1e-4)
            .filter(|p| p[0] > 0.1 && p[0] < 19.9 && p[1] > 0.1 && p[1] < 19.9)
            .map(|p| [(p[0] * 1e4).round() as i64, (p[1] * 1e4).round() as i64])
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    };
    assert_eq!(on_face(0).len(), 96);
    assert_eq!(on_face(0), on_face(1));
}

#[test]
fn triangle_and_rectangle_pegs_fit_too() {
    let old = cut_box(20.0, 10.0);
    for shape in [PegShape::Triangle, PegShape::Rectangle] {
        let peg = Peg {
            shape,
            ..Peg::default()
        };
        let joint = &joints(&old, &[])[0];
        let spots = best_spots(&old, joint, &peg, 1);
        let new = connect(&old, spots, peg).unwrap();
        check(&new);
        assert_eq!(new.parts.len(), 3);
    }
}

#[test]
fn a_hole_near_the_edge_or_through_a_thin_part_is_refused() {
    let old = cut_box(20.0, 10.0);
    let edge = connect(&old, vec![[1.0, 10.0, 10.0]], Peg::default());
    assert_eq!(edge, Err(EditError::NearEdge));
    let overlap = connect(
        &old,
        vec![[10.0, 10.0, 10.0], [12.0, 10.0, 10.0]],
        Peg::default(),
    );
    assert_eq!(overlap, Err(EditError::Overlap));
    // Each half is 3 mm thick, and the holes would be 5 mm deep.
    let thin = cut_box(6.0, 3.0);
    let through = connect(&thin, vec![[10.0, 10.0, 3.0]], Peg::default());
    assert_eq!(through, Err(EditError::BreaksThrough));
}

#[test]
fn parts_without_touching_faces_have_no_joint() {
    let apart = model(&box_triangles([0.0; 3], [10.0; 3]));
    assert!(joints(&apart, &[]).is_empty());
    let old = cut_box(20.0, 10.0);
    // A hidden part is left out.
    assert!(joints(&old, &[true, false]).is_empty());
}

#[test]
fn a_stretched_part_still_gets_holes_of_the_right_size() {
    let mut old = cut_box(20.0, 10.0);
    // Make both parts twice as large, from the corner.
    for part in &mut old.parts {
        part.placement = Placement([
            [2.0, 0.0, 0.0, 0.0],
            [0.0, 2.0, 0.0, 0.0],
            [0.0, 0.0, 2.0, 0.0],
        ]);
    }
    let joint = &joints(&old, &[])[0];
    assert!((joint.plane.point[2] - 20.0).abs() < 1e-3);
    let new = connect(&old, vec![[20.0, 20.0, 20.0]], Peg::default()).unwrap();
    check(&new);
    let hole = round_area(2.5 + CLEARANCE) * 5.0;
    let lost = volume(&old, 0) - volume(&new, 0);
    assert!((lost - hole).abs() < 0.5, "{lost}");
}

#[test]
fn the_clearance_test_has_a_hole_for_each_clearance() {
    let clearances = [0.1, 0.15, 0.2, 0.25, 0.3];
    let test = clearance_test(&Peg::default(), &clearances);
    check(&test);
    assert_eq!(test.parts.len(), 2);
    let plate = volume(&test, 0);
    let holes: f64 = clearances.iter().map(|c| round_area(2.5 + c) * 5.0).sum();
    let [width, across, height] = {
        let b = test.parts[0].mesh.bounds().unwrap();
        [0, 1, 2].map(|k| f64::from(b.max[k] - b.min[k]))
    };
    let corner = across / 4.0;
    let solid = (width * across - corner * corner / 2.0) * height;
    assert!(
        (solid - holes - plate).abs() < 1.0,
        "{solid} {holes} {plate}"
    );
}

#[test]
fn a_part_stretched_one_way_gets_holes_of_the_right_depth() {
    let mut old = cut_box(20.0, 10.0);
    // Three times as tall, so the holes go along the stretch.
    for part in &mut old.parts {
        part.placement = Placement([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 3.0, 0.0],
        ]);
    }
    let new = connect(&old, vec![[10.0, 10.0, 30.0]], Peg::default()).unwrap();
    check(&new);
    let hole = round_area(2.5 + CLEARANCE) * 5.0;
    for part in 0..2 {
        let lost = volume(&old, part) - volume(&new, part);
        assert!((lost - hole).abs() < 0.5, "part {part}: {lost}");
    }
}
