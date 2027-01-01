//! Moving a group of parts by hand after arranging, and finding the groups
//! that overlap another or hang off their plate.

use rustc_hash::FxHashMap;

use crate::arrange::{placed_triangles, shadow};
use crate::model::{Bounds, Model, Placement};

/// The squares that overlaps are looked for on, across the longer side of a
/// plate: about half a millimetre on a small printer. Parts closer than one
/// square can count as touching.
const SQUARES: f64 = 512.0;

/// Left over after rounding, in millimetres.
const SLACK: f64 = 1e-3;

/// The parts in a group.
pub fn group_parts(model: &Model, group: usize) -> Vec<usize> {
    (0..model.parts.len())
        .filter(|&index| model.parts[index].group == group)
        .collect()
}

fn group_bounds(model: &Model, parts: &[usize]) -> Option<Bounds> {
    parts
        .iter()
        .filter_map(|&index| model.parts[index].bounds())
        .reduce(Bounds::union)
}

/// Moves a group along the plates by `shift` millimetres, after turning it
/// round the vertical through its middle by `turn` degrees, counterclockwise
/// seen from above. Dropped just past the last plate, it starts a new one.
/// The group is remembered as moved by hand.
pub fn move_group(model: &Model, group: usize, shift: [f64; 2], turn: f64) -> Model {
    let mut new = model.clone();
    let parts = group_parts(model, group);
    let Some(bounds) = group_bounds(model, &parts) else {
        return new;
    };
    let [x, y, _] = bounds.center().map(f64::from);
    let (sin, cos) = turn.to_radians().sin_cos();
    // Round the middle, then along.
    let outer = Placement([
        [cos, -sin, 0.0, x + shift[0] - (cos * x - sin * y)],
        [sin, cos, 0.0, y + shift[1] - (sin * x + cos * y)],
        [0.0, 0.0, 1.0, 0.0],
    ]);
    for &index in &parts {
        new.parts[index].placement = model.parts[index].placement.then(&outer);
    }
    if let Some(plates) = &mut new.plates {
        let (to_x, to_y) = (x + shift[0], y + shift[1]);
        if plates.plate_or_next_at(to_x, to_y) == Some(plates.count) {
            plates.count += 1;
        }
        if !plates.by_hand.contains(&group) {
            plates.by_hand.push(group);
        }
    }
    new
}

/// The outline of a group seen from above: the smallest shape with no dents
/// round its points.
pub fn footprint(model: &Model, group: usize) -> Vec<[f64; 2]> {
    let mut points: Vec<[f64; 2]> = Vec::new();
    for index in group_parts(model, group) {
        let part = &model.parts[index];
        points.extend(part.mesh.points().iter().map(|&point| {
            let [x, y, _] = part.placement.apply(point).map(f64::from);
            [x, y]
        }));
    }
    hull(points)
}

/// The convex hull, counterclockwise, by Andrew's monotone chain.
fn hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let turn = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut lower: Vec<[f64; 2]> = Vec::new();
    for &point in &points {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], point) <= 0.0
        {
            lower.pop();
        }
        lower.push(point);
    }
    let mut upper: Vec<[f64; 2]> = Vec::new();
    for &point in points.iter().rev() {
        while upper.len() >= 2 && turn(upper[upper.len() - 2], upper[upper.len() - 1], point) <= 0.0
        {
            upper.pop();
        }
        upper.push(point);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The groups, in order, that overlap another group or are not wholly on
/// one plate. Empty if the model has no plates.
pub fn misplaced_groups(model: &Model) -> Vec<usize> {
    let Some(plates) = &model.plates else {
        return Vec::new();
    };
    let boxes: Vec<Option<Bounds>> = (0..model.groups.len())
        .map(|group| group_bounds(model, &group_parts(model, group)))
        .collect();
    let mut bad = vec![false; boxes.len()];
    for (group, bounds) in boxes.iter().enumerate() {
        let Some(bounds) = bounds else { continue };
        let [x, y, _] = bounds.center().map(f64::from);
        let on_plate = plates.plate_at(x, y).is_some_and(|plate| {
            let left = plate as f64 * plates.stride;
            f64::from(bounds.min[0]) >= left - SLACK
                && f64::from(bounds.max[0]) <= left + plates.size[0] + SLACK
                && f64::from(bounds.min[1]) >= -SLACK
                && f64::from(bounds.max[1]) <= plates.size[1] + SLACK
        });
        bad[group] = !on_plate;
    }
    // Only groups whose boxes overlap, seen from above, are looked at closely.
    let meet = |a: &Bounds, b: &Bounds| {
        a.min[0] < b.max[0] && b.min[0] < a.max[0] && a.min[1] < b.max[1] && b.min[1] < a.max[1]
    };
    let close: Vec<usize> = (0..boxes.len())
        .filter(|&a| {
            boxes[a].is_some_and(|first| {
                (0..boxes.len())
                    .any(|b| b != a && boxes[b].is_some_and(|other| meet(&first, &other)))
            })
        })
        .collect();
    let fine = plates.size[0].max(plates.size[1]) / SQUARES;
    let mut owner: FxHashMap<(i64, i64), usize> = FxHashMap::default();
    for group in close {
        let triangles = placed_triangles(model, &group_parts(model, group));
        for [x, y] in shadow(&triangles, fine) {
            let cell = ((x / fine).floor() as i64, (y / fine).floor() as i64);
            match owner.get(&cell) {
                Some(&other) if other != group => {
                    bad[other] = true;
                    bad[group] = true;
                }
                Some(_) => {}
                None => {
                    owner.insert(cell, group);
                }
            }
        }
    }
    (0..bad.len()).filter(|&group| bad[group]).collect()
}
