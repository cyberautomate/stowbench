//! Splits painted parts by color, and checks that every new part is closed,
//! nothing is lost, and the right colors end up in the right parts.

mod common;

use common::paint::colored;
use common::{box_triangles, corners, model};
use stowbench_engine::{
    Band, Command, DEPTH, EditError, FilamentNumber, MeshCheck, Model, ProblemKind, SplitWay,
    SplitWhat, Target, look,
};

fn red() -> FilamentNumber {
    FilamentNumber::new(2).unwrap()
}

fn band(model: &Model, from: f64, to: f64) -> Model {
    Command::Band(Band {
        from,
        to,
        filament: red(),
    })
    .run(model)
    .unwrap()
}

/// A white box of 10 mm with a red band between two heights.
fn banded_box(from: f64, to: f64) -> Model {
    band(
        &colored(&model(&box_triangles([0.0; 3], [10.0; 3]))),
        from,
        to,
    )
}

fn split_all(model: &Model, merge_below: f64) -> Result<Model, EditError> {
    Command::Split {
        what: SplitWhat::All,
        way: SplitWay::Through,
        parts: (0..model.parts.len()).collect(),
        merge_below,
    }
    .run(model)
}

fn volume(model: &Model, part: usize) -> f64 {
    let part = &model.parts[part];
    corners(&part.mesh)
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

/// Checks that every part is closed and has some inside, and that together
/// they hold as much as the old model.
fn check(old: &Model, new: &Model) {
    for (index, part) in new.parts.iter().enumerate() {
        let check = MeshCheck::of(&part.mesh).unwrap();
        let serious: Vec<_> = check
            .problems
            .iter()
            .filter(|problem| problem.kind.is_serious())
            .map(|problem| (problem.kind, problem.count))
            .collect();
        assert_eq!(serious, [], "part {index} {}", part.name);
        assert!(volume(new, index) > 0.0, "part {index} is inside out");
    }
    let before: f64 = (0..old.parts.len()).map(|at| volume(old, at)).sum();
    let after: f64 = (0..new.parts.len()).map(|at| volume(new, at)).sum();
    assert!((after / before - 1.0).abs() < 1e-6, "{before} {after}");
}

#[test]
fn a_band_at_the_top_comes_off_as_its_own_part() {
    let old = banded_box(7.0, 11.0);
    let new = split_all(&old, 0.0).unwrap();
    check(&old, &new);
    assert_eq!(new.parts.len(), 2);
    // The color that covers most stays first.
    assert_eq!(new.parts[0].filament, FilamentNumber::new(1));
    assert_eq!(new.parts[1].filament, Some(red()));
    assert!(new.parts.iter().all(|part| part.paint.is_none()));
    // The face inside is flat, at the edge of the band.
    let red_volume = volume(&new, 1);
    assert!((red_volume - 300.0).abs() < 5.0, "{red_volume}");
}

#[test]
fn a_band_round_the_middle_leaves_the_rest_in_two_pieces() {
    let old = banded_box(4.0, 6.0);
    let new = split_all(&old, 0.0).unwrap();
    check(&old, &new);
    assert_eq!(new.parts.len(), 2);
    let white = MeshCheck::of(&new.parts[0].mesh).unwrap();
    let loose = white
        .problems
        .iter()
        .find(|p| p.kind == ProblemKind::LoosePiece);
    assert_eq!(loose.map(|p| p.count), Some(1), "two pieces");
    // Paint edges are within 0.05 mm of the heights asked for.
    assert!(
        (volume(&new, 1) - 200.0).abs() < 5.0,
        "{} {}",
        volume(&new, 0),
        volume(&new, 1)
    );
}

#[test]
fn one_area_can_be_split_off_and_the_rest_keeps_its_name() {
    let mut old = banded_box(7.0, 11.0);
    old.parts[0].name = "Box".into();
    // The middle of the top, which is red.
    let top = old.parts[0]
        .mesh
        .triangles()
        .iter()
        .position(|triangle| {
            triangle
                .iter()
                .all(|&corner| old.parts[0].mesh.points()[corner as usize][2] == 10.0)
        })
        .unwrap();
    let what = SplitWhat::Area(Target {
        part: 0,
        triangle: top,
        along: [0.3, 0.3],
    });
    let new = Command::Split {
        what,
        way: SplitWay::Through,
        parts: Vec::new(),
        merge_below: 0.0,
    }
    .run(&old)
    .unwrap();
    check(&old, &new);
    assert_eq!(new.parts[0].name, "Box");
    assert_eq!(new.parts[1].name, "Box filament 2");
    assert_eq!(new.parts[1].filament, Some(red()));
}

#[test]
fn a_ring_with_a_band_gets_flat_faces_with_holes() {
    let old = band(&colored(&Model::ring(20_000)), 1.0, 3.0);
    let new = split_all(&old, 0.0).unwrap();
    check(&old, &new);
    assert_eq!(new.parts.len(), 2);
}

#[test]
fn small_patches_are_listed_and_can_be_merged() {
    // A band of 0.4 mm round a box of 10 mm is 16 mm².
    let old = banded_box(5.0, 5.4);
    let small = look(&old, &[0], 20.0, &Default::default()).unwrap().small;
    assert_eq!(small.len(), 1);
    assert_eq!(small[0].filament, Some(red()));
    assert!((small[0].area - 16.0).abs() < 0.5, "{}", small[0].area);
    assert_eq!(split_all(&old, 20.0), Err(EditError::OneColor));
    let new = split_all(&old, 10.0).unwrap();
    check(&old, &new);
}

#[test]
fn a_color_that_a_through_cut_would_hide_is_pointed_out() {
    // A band round the middle becomes a slab through the box, most of it
    // inside. A cap on top is mostly seen.
    let middle = look(&banded_box(4.0, 6.0), &[0], 1.0, &Default::default()).unwrap();
    assert_eq!(middle.hidden, [red()]);
    let top = look(&banded_box(7.0, 11.0), &[0], 1.0, &Default::default()).unwrap();
    assert!(top.hidden.is_empty());
    assert!(top.small.is_empty());
}

#[test]
fn a_part_with_one_color_or_holes_is_left_alone() {
    let white = colored(&model(&box_triangles([0.0; 3], [10.0; 3])));
    assert_eq!(split_all(&white, 0.0), Err(EditError::OneColor));
    let mut open = box_triangles([0.0; 3], [10.0; 3]);
    open.pop();
    let open = band(&colored(&model(&open)), 7.0, 11.0);
    assert_eq!(split_all(&open, 0.0), Err(EditError::NotClosedToSplit));
}

/// A white box of 10 mm with a red top.
fn red_top() -> Model {
    let old = colored(&model(&box_triangles([0.0; 3], [10.0; 3])));
    let top = old.parts[0]
        .mesh
        .triangles()
        .iter()
        .position(|triangle| {
            triangle
                .iter()
                .all(|&corner| old.parts[0].mesh.points()[corner as usize][2] == 10.0)
        })
        .unwrap();
    Command::Fill {
        target: Target {
            part: 0,
            triangle: top,
            along: [0.3, 0.3],
        },
        filament: red(),
        area: stowbench_engine::FillArea::Edges { degrees: 30 },
    }
    .run(&old)
    .unwrap()
}

fn split_with(model: &Model, way: SplitWay) -> Result<Model, EditError> {
    Command::Split {
        what: SplitWhat::All,
        way,
        parts: vec![0],
        merge_below: 0.0,
    }
    .run(model)
}

#[test]
fn a_flat_color_becomes_an_inlay() {
    let old = red_top();
    let new = split_with(&old, SplitWay::Inlay { depth: 1.5 }).unwrap();
    check(&old, &new);
    assert_eq!(new.parts.len(), 2);
    assert_eq!(new.parts[1].filament, Some(red()));
    assert!(
        (volume(&new, 1) - 150.0).abs() < 0.01,
        "{}",
        volume(&new, 1)
    );
    // A through cut would be paper thin, so it is an inlay of the usual depth.
    let new = split_with(&old, SplitWay::Through).unwrap();
    check(&old, &new);
    assert!((volume(&new, 1) - 100.0 * DEPTH).abs() < 0.01);
}

#[test]
fn an_inlay_deeper_than_the_part_is_refused() {
    let old = red_top();
    assert_eq!(
        split_with(&old, SplitWay::Inlay { depth: 12.0 }),
        Err(EditError::Crossing)
    );
    assert_eq!(old.parts.len(), 1);
}

/// A white cylinder standing on its end, 20 mm across and 20 mm high, with
/// sides made of long thin triangles from top to bottom, as exported from
/// most design programs.
fn cylinder() -> Model {
    tube(64, 10.0, 20.0)
}

fn tube(sides: usize, radius: f32, height: f32) -> Model {
    let at = |k: usize| {
        let angle = k as f32 / sides as f32 * std::f32::consts::TAU;
        (radius * angle.cos(), radius * angle.sin())
    };
    let mut triangles = Vec::new();
    for k in 0..sides {
        let (x0, y0) = at(k);
        let (x1, y1) = at((k + 1) % sides);
        triangles.push([[x0, y0, 0.0], [x1, y1, 0.0], [x1, y1, height]]);
        triangles.push([[x0, y0, 0.0], [x1, y1, height], [x0, y0, height]]);
        triangles.push([[0.0, 0.0, 0.0], [x1, y1, 0.0], [x0, y0, 0.0]]);
        triangles.push([[0.0, 0.0, height], [x0, y0, height], [x1, y1, height]]);
    }
    colored(&model(&triangles))
}

/// Checks that a band round the middle came off as a ring with the expected
/// volume, and that nothing is left painted.
fn check_ring(old: &Model, new: &Model, ring: f64) {
    check(old, new);
    assert_eq!(new.parts.len(), 2, "one ring and the rest");
    assert!(
        new.parts.iter().all(|part| part.paint.is_none()),
        "all split"
    );
    let found = volume(new, 1);
    assert!((found / ring - 1.0).abs() < 0.04, "{found} {ring}");
}

#[test]
fn a_band_round_a_box_becomes_an_inlay_ring() {
    let old = banded_box(4.0, 6.0);
    let new = split_with(&old, SplitWay::Inlay { depth: 1.0 }).unwrap();
    // Outside 10 by 10, inside 8 by 8, 2 high.
    check_ring(&old, &new, (100.0 - 64.0) * 2.0);
}

#[test]
fn a_band_round_a_box_can_be_cut_through() {
    let old = banded_box(4.0, 6.0);
    let new = split_with(&old, SplitWay::Through).unwrap();
    check_ring(&old, &new, 200.0);
}

#[test]
fn a_band_round_a_cylinder_becomes_an_inlay_ring() {
    let old = band(&cylinder(), 8.0, 12.0);
    let new = split_with(&old, SplitWay::Inlay { depth: 1.0 }).unwrap();
    // The 64 sides make the cylinder a bit smaller than a round one.
    let area = |radius: f64| 32.0 * radius * radius * (std::f64::consts::TAU / 64.0).sin();
    check_ring(&old, &new, (area(10.0) - area(9.0)) * 4.0);
}

#[test]
fn a_band_round_a_cylinder_can_be_cut_through() {
    let old = band(&cylinder(), 8.0, 12.0);
    let new = split_with(&old, SplitWay::Through).unwrap();
    let area = 32.0 * 100.0 * (std::f64::consts::TAU / 64.0).sin();
    check_ring(&old, &new, area * 4.0);
}

#[test]
fn a_band_with_jagged_edges_round_a_tall_cylinder_splits_both_ways() {
    // Long thin sides make the band's edges step up and down as they go
    // round, so the face across them has to be straightened.
    let (sides, radius, from, to) = (16, 5.0, 33.3, 35.1);
    let old = band(&tube(sides, radius as f32, 80.0), from, to);
    let area = |radius: f64| {
        sides as f64 / 2.0 * radius * radius * (std::f64::consts::TAU / sides as f64).sin()
    };
    let new = split_with(&old, SplitWay::Through).unwrap();
    check_ring(&old, &new, area(radius) * (to - from));
    let new = split_with(&old, SplitWay::Inlay { depth: 1.0 }).unwrap();
    check_ring(
        &old,
        &new,
        (area(radius) - area(radius - 1.0)) * (to - from),
    );
}
