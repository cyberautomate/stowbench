//! Simplifies models, and compares the result with the old shape.

mod common;

use common::{box_triangles, corners, found, model, volume};
use stowbench_engine::{
    Amount, Command, EditError, Model, Placement, Progress, open_file, simplify_model,
};

fn simplify(model: &Model, amount: Amount) -> (Model, f64) {
    simplify_model(model, amount, &Progress::default()).unwrap()
}

/// A box of 10 mm with thousands of triangles.
fn dense_box() -> Model {
    let model = model(&box_triangles([0.0; 3], [10.0; 3]));
    let parts = vec![0];
    Command::Rebuild { detail: 0.7, parts }.run(&model).unwrap()
}

type Point = [f64; 3];

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The distance from a spot to a triangle, by trying many spots on it.
fn roughly(spot: Point, [a, b, c]: [Point; 3]) -> f64 {
    let steps = 24;
    let mut least = f64::MAX;
    for i in 0..=steps {
        for j in 0..=steps - i {
            let [u, v] = [i, j].map(|n| f64::from(n) / f64::from(steps));
            let on: Point = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * u + (c[k] - a[k]) * v);
            let way = minus(on, spot);
            least = least.min(dot(way, way).sqrt());
        }
    }
    least
}

#[test]
fn a_flat_side_needs_only_two_triangles() {
    let old = dense_box();
    assert!(old.triangle_count() > 4000);
    let (new, moved) = simplify(&old, Amount::Change(0.02));
    assert_eq!(new.triangle_count(), 12);
    assert_eq!(found(&new), []);
    assert!(moved <= 0.02, "{moved}");
    assert!((volume(&new) - 1000.0).abs() < 3.0);
}

#[test]
fn a_round_model_stays_closed_and_close() {
    let old = Model::ring(6000);
    let size = old.bounds().unwrap().size()[0];
    for limit in [0.002, 0.01].map(|share| share * f64::from(size)) {
        let (new, moved) = simplify(&old, Amount::Change(limit));
        assert_eq!(found(&new), []);
        assert!(moved <= limit && moved > limit * 0.2, "{moved} {limit}");
        assert!(new.triangle_count() * 6 < old.triangle_count() * 5);
        // Compare with the slow way.
        let triangles: Vec<_> = corners(&new.parts[0].mesh).collect();
        for point in old.parts[0].mesh.points().iter().step_by(97) {
            let point = point.map(f64::from);
            let away = triangles.iter().map(|&t| roughly(point, t));
            let away = away.fold(f64::MAX, f64::min);
            assert!(away <= moved + f64::from(size) * 0.004, "{away} {moved}");
        }
    }
    for share in [0.5, 0.1, 0.02] {
        let (new, _) = simplify(&old, Amount::Share(share));
        let wanted = (old.triangle_count() as f64 * share).ceil() as usize;
        assert!((wanted - 2..=wanted).contains(&new.triangle_count()));
        assert_eq!(found(&new), []);
    }
}

/// The dense box with everything below a slanted line in filament 1, and a few
/// triangles divided into pieces.
fn painted() -> Model {
    let old = dense_box();
    let mesh = &old.parts[0].mesh;
    let points = mesh.points().iter();
    let points: String = points
        .map(|[x, y, z]| format!(r#"<vertex x="{x}" y="{y}" z="{z}"/>"#))
        .collect();
    let places = corners(mesh).zip(mesh.triangles()).enumerate();
    let triangles: String = places
        .map(|(index, (place, [a, b, c]))| {
            let [x, _, z] = place[0];
            let paint = match index {
                1000..1005 => "00083",
                _ if z < 3.0 + x * 0.4 => "4",
                _ => "",
            };
            format!(r#"<triangle v1="{a}" v2="{b}" v3="{c}" paint_color="{paint}"/>"#)
        })
        .collect();
    let object = format!(
        r#"<object id="1"><mesh><vertices>{points}</vertices><triangles>{triangles}</triangles></mesh></object>"#
    );
    let main = common::package::model("", &object, r#"<item objectid="1"/>"#);
    let opened = common::package::open(&[("3D/3dmodel.model", &main)]);
    opened.unwrap().model
}

/// The area of each color, with that of the divided triangles last.
fn areas(model: &Model) -> [f64; 3] {
    let part = &model.parts[0];
    let paint = part.paint.as_ref().unwrap();
    let mut areas = [0.0; 3];
    for (index, [a, b, c]) in corners(&part.mesh).enumerate() {
        let [u, v] = [minus(b, a), minus(c, a)];
        let area = (dot(u, u) * dot(v, v) - dot(u, v).powi(2)).max(0.0).sqrt() / 2.0;
        let is_painted = paint.whole()[index].is_some();
        areas[if paint.is_divided(index) {
            2
        } else {
            is_painted.into()
        }] += area;
    }
    areas
}

#[test]
fn colors_keep_their_outline() {
    let old = painted();
    let before = areas(&old);
    for (amount, most) in [
        (Amount::Change(0.05), 200),
        (Amount::Change(1.0), 100),
        (Amount::Share(0.1), 1010),
    ] {
        let (new, moved) = simplify(&old, amount);
        assert_eq!(found(&new), []);
        assert!(new.triangle_count() <= most, "{}", new.triangle_count());
        let after = areas(&new);
        // The outline is about 45 mm long.
        for (before, after) in before.iter().zip(after) {
            assert!(
                (before - after).abs() <= 45.0 * moved + 0.1,
                "{before} {after}"
            );
        }
        // Divided triangles stay exactly as they are.
        assert!((before[2] - after[2]).abs() < 1e-9);
        if let Amount::Change(limit) = amount {
            assert!(moved <= limit, "{moved}");
        }
    }
}

#[test]
fn stretching_a_part_makes_changes_larger() {
    let mut old = Model::ring(6000);
    let (small, _) = simplify(&old, Amount::Change(0.1));
    old.parts[0].placement = Placement::scale(10.0);
    let (large, moved) = simplify(&old, Amount::Change(1.0));
    let difference = small.triangle_count().abs_diff(large.triangle_count());
    assert!(difference * 50 < small.triangle_count(), "{difference}");
    assert!(moved > 0.2 && moved <= 1.0, "{moved}");
}

#[test]
fn an_open_surface_keeps_its_outline() {
    // The box without its top
    let old = dense_box();
    let open: Vec<_> = corners(&old.parts[0].mesh)
        .filter(|t| t.iter().any(|p| p[2] < 9.95))
        .map(|t| t.map(|p| p.map(|v| v as f32)))
        .collect();
    let old = model(&open);
    let (new, _) = simplify(&old, Amount::Change(0.02));
    assert_eq!(found(&new), found(&old));
    assert_eq!(new.triangle_count(), 10);
    let (old, new) = (old.bounds().unwrap(), new.bounds().unwrap());
    for axis in 0..3 {
        assert!((old.size()[axis] - new.size()[axis]).abs() < 0.03);
    }
}

#[test]
fn a_damaged_model_gets_no_new_problems() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/problems.stl");
    let old = open_file(path.as_ref()).unwrap().model;
    let before = found(&old);
    for amount in [Amount::Change(0.1), Amount::Share(0.3), Amount::Share(0.01)] {
        for (kind, count) in found(&simplify(&old, amount).0) {
            let known = before.iter().find(|known| known.0 == kind);
            assert!(
                known.is_some_and(|known| count <= known.1),
                "{amount:?} {kind:?} {count}"
            );
        }
    }
}

#[test]
fn says_why_it_cannot_be_done() {
    let old = Model::ring(5000);
    for amount in [
        Amount::Change(0.0),
        Amount::Share(-1.0),
        Amount::Share(f64::NAN),
    ] {
        let result = Command::Simplify(amount).run(&old);
        assert_eq!(result, Err(EditError::NotAboveZero));
    }
    let progress = Progress::default();
    progress.cancel();
    let result = Command::Simplify(Amount::Share(0.5)).run_with(&old, &progress);
    assert_eq!(result, Err(EditError::Cancelled));
}
