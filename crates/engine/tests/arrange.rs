//! Arranges parts on print plates, and checks that nothing overlaps, every
//! part is on a plate with the gap round it, groups stay together, and each
//! plate has one filament when asked.

mod common;

use common::box_triangles;
use stowbench_engine::{
    Arrange, Command, FilamentNumber, History, Model, Part, Placement, arrange_model,
    too_big_to_arrange,
};

type Point = [f64; 3];

/// A model with one box part for each entry: where it is, how big, its
/// group and its filament.
fn boxes(list: &[([f32; 3], [f32; 3], usize, u16)]) -> Model {
    let mut model = common::model(&box_triangles([0.0; 3], [1.0; 3]));
    let first = model.parts[0].clone();
    let groups = list.iter().map(|entry| entry.2).max().unwrap_or(0) + 1;
    model.groups = vec![None; groups];
    model.parts = list
        .iter()
        .enumerate()
        .map(|(at, &(place, size, group, filament))| {
            let one = common::model(&box_triangles(place, size));
            Part {
                name: format!("Box {at}"),
                group,
                filament: FilamentNumber::new(filament),
                ..one.parts[0].clone()
            }
        })
        .collect();
    drop(first);
    model
}

fn options(space: Point, gap: f64) -> Arrange {
    Arrange {
        space,
        gap,
        by_color: false,
        lay_flat: false,
    }
}

fn arrange(model: &Model, options: &Arrange) -> (Model, stowbench_engine::ArrangeReport) {
    let parts: Vec<usize> = (0..model.parts.len()).collect();
    arrange_model(model, &parts, options, &Default::default()).unwrap()
}

fn points(part: &Part) -> Vec<Point> {
    part.mesh
        .points()
        .iter()
        .map(|&point| part.placement.apply(point).map(f64::from))
        .collect()
}

/// The outline of a part seen from above: the corners of its box shadow,
/// which for a turned box are its four upright edges.
fn hull(part: &Part) -> Vec<[f64; 2]> {
    let mut flat: Vec<[f64; 2]> = points(part).iter().map(|p| [p[0], p[1]]).collect();
    flat.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    flat.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    // Andrew's monotone chain.
    let turn = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut lower: Vec<[f64; 2]> = Vec::new();
    for &p in &flat {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<[f64; 2]> = Vec::new();
    for &p in flat.iter().rev() {
        while upper.len() >= 2 && turn(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The shortest distance between two outlines that don't overlap, or 0 if
/// they do.
fn apart(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
    let separated = |a: &[[f64; 2]], b: &[[f64; 2]]| {
        (0..a.len()).any(|k| {
            let (p, q) = (a[k], a[(k + 1) % a.len()]);
            let normal = [q[1] - p[1], p[0] - q[0]];
            let side = |r: [f64; 2]| normal[0] * (r[0] - p[0]) + normal[1] * (r[1] - p[1]);
            b.iter().all(|&r| side(r) >= 0.0)
        })
    };
    if !separated(a, b) && !separated(b, a) {
        return 0.0;
    }
    let to_side = |r: [f64; 2], p: [f64; 2], q: [f64; 2]| {
        let d = [q[0] - p[0], q[1] - p[1]];
        let t = (((r[0] - p[0]) * d[0] + (r[1] - p[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]))
            .clamp(0.0, 1.0);
        (r[0] - p[0] - t * d[0]).hypot(r[1] - p[1] - t * d[1])
    };
    let one_way = |a: &[[f64; 2]], b: &[[f64; 2]]| {
        a.iter()
            .flat_map(|&r| (0..b.len()).map(move |k| (r, b[k], b[(k + 1) % b.len()])))
            .map(|(r, p, q)| to_side(r, p, q))
            .fold(f64::MAX, f64::min)
    };
    one_way(a, b).min(one_way(b, a))
}

/// Checks that each group rests on a plate, at least `gap` from its edges
/// and from every other group on that plate, and returns the plate of each
/// part.
fn check(model: &Model, gap: f64) -> Vec<usize> {
    let plates = model.plates.expect("the model has plates");
    let mut lowest = vec![f64::MAX; model.groups.len()];
    for part in &model.parts {
        let low = points(part).iter().map(|p| p[2]).fold(f64::MAX, f64::min);
        lowest[part.group] = lowest[part.group].min(low);
    }
    for (group, low) in lowest.iter().enumerate() {
        assert!(
            *low == f64::MAX || low.abs() < 1e-3,
            "group {group} rests at {low}"
        );
    }
    let mut plate_of = Vec::new();
    for part in &model.parts {
        let points = points(part);
        let middle = points.iter().fold([0.0; 3], |sum, p| {
            [sum[0] + p[0], sum[1] + p[1], sum[2] + p[2]]
        });
        let n = points.len() as f64;
        let plate = plates
            .plate_at(middle[0] / n, middle[1] / n)
            .unwrap_or_else(|| panic!("{} is on no plate", part.name));
        let start = plate as f64 * plates.stride;
        for p in &points {
            let edge = (p[0] - start)
                .min(start + plates.size[0] - p[0])
                .min(p[1])
                .min(plates.size[1] - p[1]);
            assert!(
                edge >= gap - 1e-6,
                "{} is {edge} mm from the edge",
                part.name
            );
        }
        plate_of.push(plate);
    }
    let hulls: Vec<_> = model.parts.iter().map(hull).collect();
    for a in 0..model.parts.len() {
        for b in a + 1..model.parts.len() {
            if plate_of[a] != plate_of[b] || model.parts[a].group == model.parts[b].group {
                continue;
            }
            let distance = apart(&hulls[a], &hulls[b]);
            assert!(
                distance >= gap - 1e-6,
                "parts {a} and {b} are {distance} mm apart"
            );
        }
    }
    plate_of
}

#[test]
fn parts_are_packed_without_overlapping_and_keep_the_gap() {
    let list: Vec<_> = (0..40)
        .map(|k| {
            let size = [10.0 + (k * 7 % 30) as f32, 8.0 + (k * 11 % 25) as f32, 5.0];
            ([k as f32 * 50.0, 0.0, 3.0], size, k, 1)
        })
        .collect();
    let old = boxes(&list);
    let (new, report) = arrange(&old, &options([180.0, 180.0, 180.0], 5.0));
    assert!(report.too_big.is_empty());
    let plates = check(&new, 5.0);
    assert_eq!(report.plates, plates.iter().max().unwrap() + 1);
    assert!(report.plates <= 2, "{} plates", report.plates);
    // Nothing changed shape.
    for (old, new) in old.parts.iter().zip(&new.parts) {
        assert!(Placement::IDENTITY.is_mirrored() == new.placement.is_mirrored());
        let size = |part: &Part| {
            let p = points(part);
            let mut most = 0.0_f64;
            for a in &p {
                for b in &p {
                    most = most.max(
                        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2))
                            .sqrt(),
                    );
                }
            }
            most
        };
        assert!((size(old) - size(new)).abs() < 1e-3);
    }
}

#[test]
fn a_group_keeps_its_shape() {
    let old = boxes(&[
        ([0.0, 0.0, 0.0], [20.0, 20.0, 10.0], 0, 1),
        ([30.0, 5.0, 10.0], [10.0, 10.0, 10.0], 0, 1),
        ([100.0, 0.0, 0.0], [40.0, 30.0, 10.0], 1, 1),
    ]);
    let (new, _) = arrange(&old, &options([180.0, 180.0, 180.0], 5.0));
    check(&new, 5.0);
    let gap = |model: &Model| {
        let a = points(&model.parts[0])[0];
        let b = points(&model.parts[1])[0];
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    assert!((gap(&old) - gap(&new)).abs() < 1e-3);
    // The group rests on its lowest part; the other stays 10 mm up.
    let low = |part: &Part| points(part).iter().map(|p| p[2]).fold(f64::MAX, f64::min);
    assert!(low(&new.parts[0]).abs() < 1e-3);
    assert!((low(&new.parts[1]) - 10.0).abs() < 1e-3);
}

#[test]
fn each_filament_gets_its_own_plates() {
    let list: Vec<_> = (0..12)
        .map(|k| ([0.0, 0.0, 0.0], [20.0, 20.0, 10.0], k, 1 + (k % 3) as u16))
        .collect();
    let old = boxes(&list);
    let mut options = options([180.0, 180.0, 180.0], 5.0);
    options.by_color = true;
    let (new, report) = arrange(&old, &options);
    assert_eq!(report.plates, 3);
    let plates = check(&new, 5.0);
    for (part, plate) in new.parts.iter().zip(&plates) {
        let others = new.parts.iter().zip(&plates).filter(|(_, p)| *p == plate);
        assert!(
            others
                .into_iter()
                .all(|(other, _)| other.filament == part.filament)
        );
    }
    // Together, they all fit on one.
    options.by_color = false;
    let (_, report) = arrange(&old, &options);
    assert_eq!(report.plates, 1);
}

/// An L-shape made of two boxes in one group: a bar along the bottom and a
/// column on the left, `height` long.
fn l_shape(group: usize, height: f32) -> [([f32; 3], [f32; 3], usize, u16); 2] {
    [
        ([0.0, 0.0, 0.0], [90.0, 20.0, 10.0], group, 1),
        ([0.0, 20.0, 0.0], [20.0, height, 10.0], group, 1),
    ]
}

#[test]
fn two_l_shapes_nest_where_their_boxes_would_not() {
    // Each box is 90 by 70; two of them need far more than the 100 by 100
    // plate. Turned half a turn, one L's column fits beside the other's.
    let mut list = l_shape(0, 50.0).to_vec();
    list.extend(l_shape(1, 50.0));
    let old = boxes(&list);
    let (new, report) = arrange(&old, &options([100.0, 100.0, 50.0], 2.0));
    assert_eq!(report.plates, 1);
    check(&new, 2.0);
}

#[test]
fn a_part_too_big_is_left_where_it_was() {
    let old = boxes(&[
        ([0.0, 0.0, 0.0], [300.0, 20.0, 10.0], 0, 1),
        ([0.0, 0.0, 0.0], [20.0, 20.0, 200.0], 1, 1),
        ([0.0, 0.0, 0.0], [20.0, 20.0, 20.0], 2, 1),
    ]);
    let options = options([180.0, 180.0, 180.0], 5.0);
    assert_eq!(too_big_to_arrange(&old, &[0, 1, 2], &options), [0, 1]);
    let (new, report) = arrange(&old, &options);
    assert_eq!(report.too_big, [0, 1]);
    assert_eq!(new.parts[0].placement, old.parts[0].placement);
    assert_eq!(new.parts[1].placement, old.parts[1].placement);
    assert_ne!(new.parts[2].placement, old.parts[2].placement);
    // A long thin part fits when turned across the plate's diagonal.
    let old = boxes(&[([0.0, 0.0, 0.0], [200.0, 10.0, 10.0], 0, 1)]);
    let (new, report) = arrange(&old, &options);
    assert!(report.too_big.is_empty());
    check(&new, 5.0);
}

#[test]
fn lay_flat_turns_a_part_onto_its_largest_face() {
    // A slab, 60 by 40 by 5, standing on its end and tipped a bit.
    let mut old = boxes(&[([0.0, 0.0, 0.0], [60.0, 5.0, 40.0], 0, 1)]);
    let tip = 0.3_f64;
    old.parts[0].placement = Placement([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, tip.cos(), -tip.sin(), 0.0],
        [0.0, tip.sin(), tip.cos(), 0.0],
    ]);
    let mut options = options([180.0, 180.0, 180.0], 5.0);
    options.lay_flat = true;
    let (new, _) = arrange(&old, &options);
    check(&new, 5.0);
    let high = points(&new.parts[0])
        .iter()
        .map(|p| p[2])
        .fold(f64::MIN, f64::max);
    assert!((high - 5.0).abs() < 1e-3, "{high}");
}

#[test]
fn arranging_is_one_step_that_undo_takes_back() {
    let old = boxes(&[
        ([0.0, 0.0, 0.0], [20.0, 20.0, 10.0], 0, 1),
        ([5.0, 5.0, 0.0], [20.0, 20.0, 10.0], 1, 1),
    ]);
    let mut history = History::new(old.clone());
    history
        .apply(Command::Arrange {
            parts: vec![0, 1],
            options: options([180.0, 180.0, 180.0], 5.0),
        })
        .unwrap();
    check(history.model(), 5.0);
    history.undo();
    assert_eq!(**history.model(), old);
}
