//! Repairs models that were made to contain each kind of problem.

mod common;

use std::num::NonZeroU16;

use common::{box_triangles, open_as};
use stowbench_engine::{
    Command, EditError, Mesh, MeshCheck, Model, Piece, ProblemKind, Progress, open_file,
};

type Triangle = [[f32; 3]; 3];

fn stl(triangles: &[Triangle]) -> Vec<u8> {
    let mut bytes = vec![0; 80];
    bytes.extend((triangles.len() as u32).to_le_bytes());
    for triangle in triangles {
        bytes.extend([0; 12]);
        for value in triangle.as_flattened() {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend([0; 2]);
    }
    bytes
}

fn model(triangles: &[Triangle]) -> Model {
    open_as("model.stl", stl(triangles)).unwrap().model
}

fn repair(model: &Model) -> Model {
    Command::Repair { remove: Vec::new() }.run(model).unwrap()
}

fn found(model: &Model) -> Vec<(ProblemKind, usize)> {
    let check = MeshCheck::of(&model.parts[0].mesh).unwrap();
    let problems = check.problems.iter();
    problems.map(|found| (found.kind, found.count)).collect()
}

fn corners(mesh: &Mesh) -> impl Iterator<Item = [[f64; 3]; 3]> {
    let points = mesh.points();
    let triangles = mesh.triangles().iter();
    triangles.map(|t| t.map(|corner| points[corner as usize].map(f64::from)))
}

fn volume(model: &Model) -> f64 {
    corners(&model.parts[0].mesh)
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

fn cube() -> Vec<Triangle> {
    box_triangles([0.0; 3], [10.0; 3])
}

/// Repairs it, and expects a closed box without any problem.
fn becomes_a_box(triangles: &[Triangle], before: &[(ProblemKind, usize)]) {
    let model = model(triangles);
    assert_eq!(found(&model), before);
    let repaired = repair(&model);
    assert_eq!(found(&repaired), []);
    let volume = volume(&repaired);
    assert!((volume - 1000.0).abs() < 0.1, "{volume}");
}

fn turned([a, b, c]: Triangle) -> Triangle {
    [a, c, b]
}

#[test]
fn a_good_model_stays_as_it_is() {
    let model = model(&cube());
    assert_eq!(repair(&model), model);
}

#[test]
fn closes_holes() {
    becomes_a_box(&cube()[1..], &[(ProblemKind::Hole, 1)]);
    becomes_a_box(&cube()[2..], &[(ProblemKind::Hole, 1)]);
}

#[test]
fn turns_flipped_faces() {
    let mut one = cube();
    one[3] = turned(one[3]);
    becomes_a_box(&one, &[(ProblemKind::FlippedFace, 1)]);
    let all: Vec<_> = cube().into_iter().map(turned).collect();
    becomes_a_box(&all, &[(ProblemKind::FlippedFace, 12)]);
    // With a hole as well, and most of them the wrong way.
    let most: Vec<_> = all[..8].iter().chain(&cube()[8..11]).copied().collect();
    let model = model(&most);
    let repaired = repair(&model);
    assert_eq!(found(&repaired), []);
    assert!((volume(&repaired) - 1000.0).abs() < 0.1);
}

#[test]
fn removes_faces_without_area() {
    // Two corners in one place.
    let mut triangles = cube();
    triangles.push([[0.0; 3], [0.0; 3], [10.0, 0.0, 0.0]]);
    becomes_a_box(&triangles, &[(ProblemKind::EmptyFace, 1)]);

    // Three corners in a row, between the pieces of one side and the next.
    let mut triangles = cube();
    let [a, b, c] = triangles[0];
    let middle: [f32; 3] = std::array::from_fn(|axis| (a[axis] + b[axis]) / 2.0);
    triangles[0] = [a, middle, c];
    triangles.push([middle, b, c]);
    triangles.push([a, b, middle]);
    becomes_a_box(&triangles, &[(ProblemKind::EmptyFace, 1)]);

    // The same without the triangle in between, which leaves a crack.
    triangles.pop();
    becomes_a_box(&triangles, &[(ProblemKind::Hole, 1)]);
}

#[test]
fn removes_walls_inside_and_faces_that_are_there_twice() {
    let mut twice = cube();
    twice.push(twice[5]);
    becomes_a_box(&twice, &[(ProblemKind::SharedEdge, 3)]);

    // Two halves with a wall between them.
    let mut halves = box_triangles([0.0; 3], [5.0, 10.0, 10.0]);
    halves.extend(box_triangles([5.0, 0.0, 0.0], [5.0, 10.0, 10.0]));
    let model = model(&halves);
    assert!(found(&model).iter().any(|f| f.0 == ProblemKind::SharedEdge));
    let repaired = repair(&model);
    assert_eq!(found(&repaired), []);
    assert_eq!(repaired.triangle_count(), 20);
    assert!((volume(&repaired) - 1000.0).abs() < 0.1);
}

#[test]
fn removes_a_small_sheet_that_sticks_out() {
    let mut triangles = Model::ring(5000);
    let mesh = &triangles.parts[0].mesh;
    let mut all: Vec<Triangle> = mesh
        .triangles()
        .iter()
        .map(|t| t.map(|corner| mesh.points()[corner as usize]))
        .collect();
    let [a, b, _] = all[100];
    all.push([a, b, [a[0], a[1], a[2] + 3.0]]);
    triangles = model(&all);
    assert!(
        found(&triangles)
            .iter()
            .any(|f| f.0 == ProblemKind::SharedEdge)
    );
    let repaired = repair(&triangles);
    assert_eq!(found(&repaired), []);
    assert_eq!(repaired.triangle_count(), all.len() - 1);
}

#[test]
fn says_what_is_left() {
    // Two boxes that touch along one edge can't be told apart from here.
    let mut touching = cube();
    touching.extend(box_triangles([10.0, 10.0, 0.0], [10.0; 3]));
    assert_eq!(
        found(&repair(&model(&touching))),
        [(ProblemKind::SharedEdge, 1)]
    );

    // Closing a flat piece would not make it solid.
    let flat = model(&[[[0.0; 3], [9.0, 1.0, 2.0], [3.0, 8.0, 5.0]]]);
    assert_eq!(repair(&flat), flat);
}

#[test]
fn loose_pieces_stay_until_they_are_chosen() {
    let mut triangles = cube();
    triangles.extend(box_triangles([20.0, 0.0, 0.0], [1.0; 3]));
    triangles.extend(box_triangles([30.0, 0.0, 0.0], [2.0; 3]));
    let model = model(&triangles);
    assert_eq!(found(&repair(&model)), [(ProblemKind::LoosePiece, 2)]);

    let check = MeshCheck::of(&model.parts[0].mesh).unwrap();
    let small = check.problems[0].places[0].triangles.clone();
    let remove = vec![Piece {
        part: 0,
        triangles: small,
    }];
    let repaired = Command::Repair { remove }.run(&model).unwrap();
    assert_eq!(found(&repaired), [(ProblemKind::LoosePiece, 1)]);
    assert!((volume(&repaired) - 1008.0).abs() < 0.1);
    // The points went too.
    assert_eq!(repaired.parts[0].mesh.points().len(), 16);
}

#[test]
fn the_sample_can_be_repaired() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/problems.stl");
    let model = open_file(path.as_ref()).unwrap().model;
    let repaired = repair(&model);
    // It has two boxes that touch along an edge.
    let expected = [(ProblemKind::SharedEdge, 1), (ProblemKind::LoosePiece, 1)];
    assert_eq!(found(&repaired), expected);
}

#[test]
fn removes_what_hangs_in_a_hole_by_a_corner() {
    let ring = Model::ring(5000);
    let mesh = &ring.parts[0].mesh;
    let all = mesh.triangles();
    // Leave out every neighbour of one triangle, but not the triangle.
    let around = |t: &[u32; 3]| t.iter().filter(|corner| all[100].contains(corner)).count() == 2;
    let kept: Vec<Triangle> = all
        .iter()
        .filter(|t| !around(t))
        .map(|t| t.map(|corner| mesh.points()[corner as usize]))
        .collect();
    assert_eq!(kept.len(), all.len() - 3);
    let repaired = repair(&model(&kept));
    assert_eq!(found(&repaired), []);
    assert_eq!(repaired.triangle_count(), all.len());
}

#[test]
fn colors_stay_and_new_triangles_match() {
    let points: String = (0..8)
        .map(|at| {
            let [x, y, z] = [at & 1, at >> 1 & 1, at >> 2].map(|value| value * 10);
            format!(r#"<vertex x="{x}" y="{y}" z="{z}"/>"#)
        })
        .collect();
    // The sides of a box, with filament 2 around most of the open top. One
    // triangle is divided, and one that faces the wrong way is too.
    let sides = [
        ([0, 2, 1], "4"),
        ([1, 2, 3], ""),
        ([0, 1, 4], ""),
        ([1, 5, 4], "8"),
        ([1, 3, 5], ""),
        ([3, 7, 5], "8"),
        ([3, 2, 7], ""),
        ([2, 6, 7], "8"),
        ([2, 6, 0], "4841"),
        ([0, 4, 6], ""),
    ];
    let triangles: String = sides
        .iter()
        .map(|([a, b, c], paint)| {
            format!(r#"<triangle v1="{a}" v2="{b}" v3="{c}" paint_color="{paint}"/>"#)
        })
        .collect();
    let object = format!(
        r#"<object id="1"><mesh><vertices>{points}</vertices><triangles>{triangles}</triangles></mesh></object>"#
    );
    let main = common::package::model("", &object, r#"<item objectid="1"/>"#);
    let model = common::package::open(&[("3D/3dmodel.model", &main)]);
    let model = model.unwrap().model;
    let repaired = repair(&model);
    assert_eq!(found(&repaired), []);

    let (old, new) = (&model.parts[0], &repaired.parts[0]);
    assert_eq!(new.mesh.triangles().len(), 12);
    let two = NonZeroU16::new(2);
    let (old_paint, new_paint) = (old.paint.as_ref().unwrap(), new.paint.as_ref().unwrap());
    assert_eq!(new_paint.whole()[..8], old_paint.whole()[..8]);
    // The two that close the top.
    assert_eq!(new_paint.whole()[10..], [two, two]);

    // Every spot on the divided triangle still has its color.
    let spots = |model: &Model| {
        let part = &model.parts[0];
        let mut spots = Vec::new();
        for (index, triangle) in part.mesh.triangles().iter().enumerate().take(10) {
            let corners = triangle.map(|corner| part.mesh.points()[corner as usize]);
            let paint = part.paint.as_ref().unwrap();
            paint.pieces(index, corners, |mut corners, filament| {
                corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
                spots.push((corners, filament));
            });
        }
        spots.sort_by(|a, b| a.partial_cmp(b).unwrap());
        spots
    };
    assert!(old_paint.is_divided(8));
    assert_eq!(spots(&repaired), spots(&model));
}

#[test]
fn can_be_cancelled() {
    let model = Model::ring(5000);
    let progress = Progress::default();
    progress.cancel();
    let result = Command::Repair { remove: Vec::new() }.run_with(&model, &progress);
    assert_eq!(result, Err(EditError::Cancelled));
}

/// Damages a good model in many places at once.
#[test]
fn random_damage_is_repaired() {
    let ring = Model::ring(3000);
    let mesh = &ring.parts[0].mesh;
    let good: Vec<Triangle> = mesh
        .triangles()
        .iter()
        .map(|t| t.map(|corner| mesh.points()[corner as usize]))
        .collect();
    let expected = volume(&ring);
    let mut seed = 7u64;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    for round in 0..200 {
        let mut triangles = good.clone();
        for _ in 0..random(40) {
            let at = random(triangles.len());
            match random(4) {
                0 | 1 => {
                    triangles.swap_remove(at);
                }
                2 => triangles[at] = turned(triangles[at]),
                _ => triangles.push(triangles[at]),
            }
        }
        let repaired = repair(&model(&triangles));
        let left = found(&repaired);
        assert_eq!(left, [], "round {round}");
        let volume = volume(&repaired);
        assert!(
            (volume / expected - 1.0).abs() < 0.02,
            "round {round}: {volume}"
        );
    }
}
