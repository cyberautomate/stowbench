//! Rebuilds models that a repair can't fix, and compares the result with the
//! old shape.

mod common;

use std::num::NonZeroU16;
use std::sync::Arc;

use common::{Triangle, box_triangles, corners, found, model, package, volume};
use stowbench_engine::{
    Command, EditError, Model, Placement, ProblemKind, Progress, estimate_rebuild,
};

fn rebuild(model: &Model, detail: f64) -> Model {
    let parts = (0..model.parts.len()).collect();
    Command::Rebuild { detail, parts }.run(model).unwrap()
}

/// Rebuilds it, and expects a closed solid with this volume.
fn becomes_solid(triangles: &[Triangle], expected: f64) -> Model {
    let rebuilt = rebuild(&model(triangles), 1.0);
    assert_eq!(found(&rebuilt), []);
    let volume = volume(&rebuilt);
    assert!((volume / expected - 1.0).abs() < 0.01, "{volume}");
    rebuilt
}

fn cube() -> Vec<Triangle> {
    box_triangles([0.0; 3], [10.0; 3])
}

#[test]
fn a_box_keeps_its_sharp_edges() {
    let rebuilt = becomes_solid(&cube(), 1000.0);
    // Every point is on the surface of the box, and every corner is there.
    let points = rebuilt.parts[0].mesh.points();
    for point in points {
        let depth = point.iter().map(|v| v.min(10.0 - v)).fold(9.0, f32::min);
        assert!(depth.abs() < 0.01, "{point:?}");
    }
    for corner in 0..8 {
        let corner = [0, 1, 2].map(|axis| (corner >> axis & 1) as f32 * 10.0);
        let is_near = |p: &[f32; 3]| (0..3).all(|axis| (p[axis] - corner[axis]).abs() < 0.01);
        assert!(points.iter().any(is_near), "{corner:?}");
    }
}

#[test]
fn shared_edges_overlaps_and_hollow_spaces_become_one_solid() {
    let with = |at: [f32; 3], size: [f32; 3]| [cube(), box_triangles(at, size)].concat();
    // Touching along one edge
    becomes_solid(&with([10.0, 10.0, 0.0], [10.0; 3]), 2000.0);
    // Halfway through each other
    becomes_solid(
        &with([5.0, 2.0, 2.0], [10.0, 6.0, 6.0]),
        1000.0 + 5.0 * 36.0,
    );
    // A hollow space stays hollow.
    let inside = box_triangles([3.0; 3], [4.0; 3]);
    let inside = inside.into_iter().map(|[a, b, c]| [a, c, b]);
    becomes_solid(&cube().into_iter().chain(inside).collect::<Vec<_>>(), 936.0);
}

#[test]
fn large_holes_are_closed() {
    // Five separate walls with gaps in between, and no top
    let mut triangles = Vec::new();
    for wall in cube().chunks(2).enumerate() {
        let (index, wall) = wall;
        if index == 1 {
            continue;
        }
        let points = wall.as_flattened();
        let middle: [f32; 3] =
            std::array::from_fn(|axis| points.iter().map(|p| p[axis]).sum::<f32>() / 6.0);
        let smaller = |p: [f32; 3]| std::array::from_fn(|a| middle[a] + (p[a] - middle[a]) * 0.9);
        triangles.extend(wall.iter().map(|triangle| triangle.map(smaller)));
    }
    let rebuilt = rebuild(&model(&triangles), 1.0);
    assert_eq!(found(&rebuilt), []);
    let volume = volume(&rebuilt);
    assert!((600.0..1050.0).contains(&volume), "{volume}");
}

#[test]
fn random_triangles_always_give_a_closed_solid() {
    let mut random = 3_u32;
    let mut next = || {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 16) as f32 / 65536.0
    };
    let mut solids = 0;
    for _ in 0..60 {
        // A box with loose triangles all through it, and some missing
        let mut triangles = cube();
        triangles.retain(|_| next() < 0.8);
        for _ in 0..20 {
            triangles.push([[0.0; 3]; 3].map(|p| p.map(|_| next() * 14.0 - 2.0)));
        }
        let command = Command::Rebuild {
            detail: 0.8,
            parts: vec![0],
        };
        match command.run(&model(&triangles)) {
            Ok(rebuilt) => {
                // Loose triangles can cut off a corner of the space.
                let problems = found(&rebuilt);
                let is_loose = |(kind, _): &_| *kind == ProblemKind::LoosePiece;
                assert!(problems.iter().all(is_loose), "{problems:?}");
                solids += 1;
            }
            Err(error) => assert_eq!(error, EditError::NothingInside),
        }
    }
    assert!(solids > 50, "{solids}");
}

#[test]
fn the_detail_size_is_measured_in_the_model() {
    let old = model(&cube());
    let mut stretched = old.clone();
    let mut placement = Placement::scale(1.0);
    placement.0[0][0] = 4.0;
    stretched.parts[0].placement = placement;
    let count = |model: &Model| rebuild(model, 1.0).triangle_count() as f64;
    // Four of the six sides are four times as long.
    let ratio = count(&stretched) / count(&old);
    assert!((ratio - 3.0).abs() < 0.2, "{ratio}");
    let estimate = estimate_rebuild(&stretched, 1.0, &[0]).unwrap();
    let difference = estimate.triangles as f64 / count(&stretched);
    assert!((0.9..1.1).contains(&difference), "{difference}");
}

#[test]
fn copies_still_share_one_mesh_and_other_parts_stay() {
    let mut old = model(&cube());
    let mut copy = old.parts[0].clone();
    copy.placement = Placement::shift([20.0, 0.0, 0.0]);
    old.parts.extend([copy.clone(), copy]);
    let parts = vec![0, 1];
    let new = Command::Rebuild { detail: 1.0, parts }.run(&old).unwrap();
    assert!(Arc::ptr_eq(&new.parts[0].mesh, &new.parts[1].mesh));
    assert!(!Arc::ptr_eq(&new.parts[0].mesh, &old.parts[0].mesh));
    assert_eq!(new.parts[2], old.parts[2]);
}

#[test]
fn colors_are_copied_from_the_old_surface() {
    // The bottom is filament 2. One half of the top is divided into four, with
    // filament 1 in the middle.
    let paint = |index: usize| match index {
        0 | 1 => "8",
        2 => "00043",
        _ => "",
    };
    let (mut points, mut triangles) = (String::new(), String::new());
    for (index, corners) in cube().into_iter().enumerate() {
        for [x, y, z] in corners {
            points += &format!(r#"<vertex x="{x}" y="{y}" z="{z}"/>"#);
        }
        let ([a, b, c], paint) = ([0, 1, 2].map(|i| index * 3 + i), paint(index));
        triangles += &format!(r#"<triangle v1="{a}" v2="{b}" v3="{c}" paint_color="{paint}"/>"#);
    }
    let object = format!(
        r#"<object id="1"><mesh><vertices>{points}</vertices><triangles>{triangles}</triangles></mesh></object>"#
    );
    let main = package::model("", &object, r#"<item objectid="1"/>"#);
    let old = package::open(&[("3D/3dmodel.model", &main)]).unwrap().model;
    let new = rebuild(&old, 0.5);
    assert_eq!(found(&new), []);
    let paint = new.parts[0].paint.as_ref().unwrap();
    let mut areas = [0.0; 3];
    for (index, corners) in corners(&new.parts[0].mesh).enumerate() {
        let filament = paint.whole(index);
        let [a, b, c] = corners;
        let [u, v] = [b, c].map(|p| [p[0] - a[0], p[1] - a[1]]);
        let area = (u[0] * v[1] - u[1] * v[0]).abs() / 2.0;
        let is_flat = corners.iter().all(|p| (p[2] - a[2]).abs() < 0.02);
        if is_flat {
            areas[filament.map_or(0, NonZeroU16::get) as usize] += area;
        }
    }
    let [none, middle, bottom] = areas;
    assert!((none - 87.5).abs() < 2.0, "{none}");
    assert!((middle - 12.5).abs() < 2.0, "{middle}");
    assert!((bottom - 100.0).abs() < 2.0, "{bottom}");
}

#[test]
fn says_why_it_cannot_be_done() {
    let run = |model: &Model, detail| {
        let parts = vec![0];
        Command::Rebuild { detail, parts }.run(model).unwrap_err()
    };
    let solid = model(&cube());
    assert_eq!(run(&solid, 0.0), EditError::NotAboveZero);
    assert_eq!(run(&solid, f64::NAN), EditError::NotAboveZero);
    assert_eq!(run(&solid, 0.0001), EditError::TooDetailed);
    let sheet = model(&cube()[..2]);
    assert_eq!(run(&sheet, 1.0), EditError::NothingInside);

    let progress = Progress::default();
    progress.cancel();
    let command = Command::Rebuild {
        detail: 1.0,
        parts: vec![0],
    };
    let result = command.run_with(&solid, &progress);
    assert_eq!(result.unwrap_err(), EditError::Cancelled);
}
