//! Checks models that were made to contain each kind of problem.

use std::fs;
use std::path::PathBuf;

use stowbench_engine::{CheckError, Mesh, MeshCheck, Model, ProblemKind, Progress, open_file};

type Triangle = [[f32; 3]; 3];

/// The twelve triangles of a box. The first two are the top and the next two
/// the bottom.
fn cube(at: [f32; 3], size: f32) -> Vec<Triangle> {
    let corner = |x: u8, y: u8, z: u8| {
        let place = [x, y, z].map(f32::from);
        std::array::from_fn(|axis| at[axis] + place[axis] * size)
    };
    [
        [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
        [[0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]],
        [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
        [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]],
        [[1, 1, 0], [0, 1, 0], [0, 1, 1], [1, 1, 1]],
        [[0, 1, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1]],
    ]
    .iter()
    .flat_map(|face| {
        let [a, b, c, d] = face.map(|[x, y, z]| corner(x, y, z));
        [[a, b, c], [a, c, d]]
    })
    .collect()
}

fn turned(triangles: Vec<Triangle>) -> Vec<Triangle> {
    triangles.into_iter().map(|[a, b, c]| [a, c, b]).collect()
}

fn mesh(name: &str, triangles: &[Triangle]) -> Mesh {
    let mut bytes = vec![0; 80];
    bytes.extend((triangles.len() as u32).to_le_bytes());
    for triangle in triangles {
        bytes.extend([0; 12]);
        for value in triangle.as_flattened() {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend([0; 2]);
    }
    let folder: PathBuf =
        std::env::temp_dir().join(format!("stowbench-check-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("{name}.stl"));
    fs::write(&path, bytes).unwrap();
    let model = open_file(&path).unwrap().model;
    fs::remove_file(path).unwrap();
    (*model.parts[0].mesh).clone()
}

fn check(name: &str, triangles: &[Triangle]) -> MeshCheck {
    MeshCheck::of(&mesh(name, triangles)).unwrap()
}

fn counts(check: &MeshCheck) -> Vec<(ProblemKind, usize, usize)> {
    let problems = check.problems.iter();
    problems
        .map(|found| (found.kind, found.count, found.places.len()))
        .collect()
}

#[test]
fn a_closed_shape_has_no_problems() {
    let found = check("clean", &cube([0.0; 3], 10.0));
    assert_eq!(found, MeshCheck::default());
    assert!(found.is_printable());
}

#[test]
fn every_hole_is_counted_and_faces_outward() {
    // Without the whole top, and one triangle of the bottom.
    let found = check("holes", &cube([0.0; 3], 10.0)[2..11]);
    // The last triangle was left out too, and touches both at a corner.
    assert_eq!(counts(&found), [(ProblemKind::Hole, 1, 1)]);

    let found = check("top", &cube([0.0; 3], 10.0)[2..]);
    assert_eq!(counts(&found), [(ProblemKind::Hole, 1, 1)]);
    let place = &found.problems[0].places[0];
    assert_eq!(place.edges.len(), 4);
    assert_eq!(place.facing, [0.0, 0.0, 1.0]);
    assert!(!found.is_printable());

    // Two that meet at a corner are still two.
    let mut triangles = cube([0.0; 3], 10.0);
    let touch = |a: &Triangle, b: &Triangle| a.iter().filter(|c| b.contains(c)).count();
    let first = triangles.remove(0);
    let other = triangles
        .iter()
        .position(|t| touch(&first, t) == 1)
        .unwrap();
    triangles.remove(other);
    let found = check("two", &triangles);
    assert_eq!(counts(&found), [(ProblemKind::Hole, 2, 2)]);
}

#[test]
fn flipped_faces_are_found() {
    let mut triangles = cube([0.0; 3], 10.0);
    triangles[0] = turned(vec![triangles[0]])[0];
    let mesh = mesh("one", &triangles);
    let found = MeshCheck::of(&mesh).unwrap();
    assert_eq!(counts(&found), [(ProblemKind::FlippedFace, 1, 1)]);
    let place = &found.problems[0].places[0];
    assert_eq!(place.triangles, [0]);
    assert_eq!(place.facing, [0.0, 0.0, 1.0]);
    assert_eq!(place.bounds(&mesh).unwrap().size(), [10.0, 10.0, 0.0]);

    // All of them, so that none disagrees with its neighbours.
    let found = check("all", &turned(cube([0.0; 3], 10.0)));
    assert_eq!(counts(&found), [(ProblemKind::FlippedFace, 12, 1)]);
    // They face every way, so no side is better to look from.
    assert_eq!(found.problems[0].places[0].facing, [0.0; 3]);

    // Most of them.
    let mut triangles = turned(cube([0.0; 3], 10.0));
    triangles[..4].copy_from_slice(&cube([0.0; 3], 10.0)[..4]);
    let found = check("most", &triangles);
    assert_eq!(counts(&found), [(ProblemKind::FlippedFace, 8, 1)]);
}

#[test]
fn a_hollow_space_is_meant_to_face_inward() {
    let mut triangles = cube([0.0; 3], 10.0);
    triangles.extend(turned(cube([3.0; 3], 2.0)));
    assert_eq!(counts(&check("hollow", &triangles)), []);

    // Beside the other shape instead of inside it, it is wrong.
    let mut triangles = cube([0.0; 3], 10.0);
    triangles.extend(turned(cube([3.0, 3.0, -5.0], 2.0)));
    let found = check("beside", &triangles);
    let expected = [
        (ProblemKind::FlippedFace, 12, 1),
        (ProblemKind::LoosePiece, 1, 1),
    ];
    assert_eq!(counts(&found), expected);

    // One face of the hollow space is flipped.
    let mut triangles = cube([0.0; 3], 10.0);
    triangles.extend(turned(cube([3.0; 3], 2.0)));
    triangles[12] = cube([3.0; 3], 2.0)[0];
    let found = check("hollow face", &triangles);
    assert_eq!(counts(&found), [(ProblemKind::FlippedFace, 1, 1)]);
    assert_eq!(found.problems[0].places[0].triangles, [12]);
}

#[test]
fn edges_with_too_many_faces_are_found() {
    // Two boxes that touch along one edge.
    let mut triangles = cube([0.0; 3], 10.0);
    triangles.extend(cube([10.0, 10.0, 0.0], 10.0));
    let found = check("shared", &triangles);
    assert_eq!(counts(&found), [(ProblemKind::SharedEdge, 1, 1)]);
    assert_eq!(found.problems[0].places[0].edges.len(), 1);
}

#[test]
fn faces_without_area_are_found() {
    let mut triangles = cube([0.0; 3], 10.0);
    // Two corners in the same place, far from each other.
    triangles.push([[0.0; 3], [0.0; 3], [10.0, 0.0, 0.0]]);
    triangles.push([[10.0; 3]; 3]);
    let found = check("empty", &triangles);
    assert_eq!(counts(&found), [(ProblemKind::EmptyFace, 2, 2)]);
    assert!(found.is_printable());

    // Three corners in a row, which still join their neighbours.
    let mut triangles = cube([0.0; 3], 10.0);
    let [a, b, c] = triangles[0];
    let middle = [5.0, 0.0, 10.0];
    assert_eq!((a, b), ([0.0, 0.0, 10.0], [10.0, 0.0, 10.0]));
    triangles[0] = [a, middle, c];
    triangles.push([middle, b, c]);
    triangles.push([a, b, middle]);
    let found = check("row", &triangles);
    assert_eq!(counts(&found), [(ProblemKind::EmptyFace, 1, 1)]);
}

#[test]
fn loose_pieces_are_counted_apart_from_the_largest() {
    let mut triangles = cube([20.0, 0.0, 0.0], 1.0);
    triangles.extend(cube([0.0; 3], 10.0));
    triangles.extend(cube([30.0, 0.0, 0.0], 2.0));
    let found = check("loose", &triangles);
    assert_eq!(counts(&found), [(ProblemKind::LoosePiece, 2, 2)]);
    let small: Vec<u32> = (0..12).collect();
    assert_eq!(found.problems[0].places[0].triangles, small);
    assert!(found.is_printable());
}

#[test]
fn points_listed_twice_still_join() {
    // Every triangle has points of its own, as some OBJ files do.
    let mut text = String::new();
    for triangle in cube([0.0; 3], 10.0) {
        for [x, y, z] in triangle {
            text += &format!("v {x} {y} {z}\n");
        }
        text += "f -3 -2 -1\n";
    }
    let path = std::env::temp_dir().join(format!("stowbench-twice-{}.obj", std::process::id()));
    fs::write(&path, text).unwrap();
    let model = open_file(&path).unwrap().model;
    fs::remove_file(path).unwrap();
    assert_eq!(counts(&MeshCheck::of(&model.parts[0].mesh).unwrap()), []);
}

#[test]
fn gaps_too_narrow_to_print_are_not_holes() {
    // Rounding left gaps far smaller than an atom in this file.
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/knot.stl");
    let model = open_file(path.as_ref()).unwrap().model;
    assert_eq!(counts(&MeshCheck::of(&model.parts[0].mesh).unwrap()), []);
}

#[test]
fn a_gap_that_can_be_seen_is_a_hole() {
    for (gap, holes) in [(0.00001, 0), (0.1, 1)] {
        let mut triangles = cube([0.0; 3], 10.0);
        // Lift one corner of the top.
        for triangle in &mut triangles[..2] {
            for corner in triangle {
                if *corner == [10.0; 3] {
                    corner[2] += gap;
                }
            }
        }
        let found = check(&format!("gap {gap}"), &triangles);
        let count = found.problems.first().map_or(0, |found| found.count);
        assert_eq!(count, holes, "{gap}");
    }
}

#[test]
fn a_flat_piece_has_no_wrong_side() {
    let tilted = [[0.0; 3], [9.0, 1.0, 2.0], [3.0, 8.0, 5.0]];
    let triangles = [
        tilted,
        turned(vec![tilted])[0].map(|[x, y, z]| [x + 20.0, y, z]),
    ];
    let found = check("flat", &triangles);
    let expected = [(ProblemKind::Hole, 2, 2), (ProblemKind::LoosePiece, 1, 1)];
    assert_eq!(counts(&found), expected);
}

#[test]
fn the_sample_with_problems_has_one_of_each() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/problems.stl");
    let model = open_file(path.as_ref()).unwrap().model;
    let expected = [
        (ProblemKind::Hole, 2, 2),
        (ProblemKind::FlippedFace, 4, 1),
        (ProblemKind::SharedEdge, 1, 1),
        (ProblemKind::EmptyFace, 1, 1),
        (ProblemKind::LoosePiece, 1, 1),
    ];
    assert_eq!(
        counts(&MeshCheck::of(&model.parts[0].mesh).unwrap()),
        expected
    );
}

#[test]
fn can_be_cancelled() {
    let model = Model::ring(50_000);
    let mesh = &model.parts[0].mesh;
    let progress = Progress::default();
    assert_eq!(
        MeshCheck::of_with(mesh, &progress),
        Ok(MeshCheck::default())
    );
    assert!(progress.share() > 0.8, "{}", progress.share());

    progress.cancel();
    let result = MeshCheck::of_with(mesh, &progress);
    assert_eq!(result, Err(CheckError::Cancelled));
}
