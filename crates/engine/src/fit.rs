//! Fitting a large model to a printer: flat cuts so that every piece fits in
//! the build space, numbers on the faces that go together, and connectors.

use crate::connect::{ConnectError, Joint, Peg, best_spots, connect, cut_shapes, joints};
use crate::cut::{CutError, Plane, cut};
use crate::model::Model;
use crate::progress::Progress;
use rustc_hash::FxHashMap;

type Point = [f64; 3];

/// A printer and the space it can print in, in millimetres: across (X),
/// front to back (Y) and up (Z).
#[derive(Clone, Debug, PartialEq)]
pub struct PrinterSpace {
    pub name: String,
    pub size: Point,
}

/// Printers that come with the app, with the build space their makers give.
/// Checked against the makers' pages on 2026-12-27. Where a printer has two
/// nozzles, the space that both reach is used.
pub const PRINTERS: &[(&str, Point)] = &[
    ("Bambu Lab A1 mini", [180.0, 180.0, 180.0]),
    ("Bambu Lab A1", [256.0, 256.0, 256.0]),
    ("Bambu Lab P1S, P1P, X1 Carbon", [256.0, 256.0, 256.0]),
    ("Bambu Lab H2D (both nozzles)", [325.0, 320.0, 325.0]),
    ("Creality Ender-3 V3 SE", [220.0, 220.0, 250.0]),
    ("Creality K1C", [220.0, 220.0, 250.0]),
    ("Creality K1 Max", [300.0, 300.0, 300.0]),
    ("Elegoo Neptune 4 Pro", [225.0, 225.0, 265.0]),
    ("Prusa MINI+", [180.0, 180.0, 180.0]),
    ("Prusa MK4S", [250.0, 210.0, 220.0]),
    ("Prusa CORE One", [250.0, 220.0, 270.0]),
    ("Prusa CORE One L", [300.0, 300.0, 330.0]),
    ("Prusa XL", [360.0, 360.0, 360.0]),
];

/// How much is taken off each size of the build space to start with, in
/// millimetres, so pieces don't go right to the edge.
pub const MARGIN: f64 = 5.0;

/// How deep the numbers are engraved, in millimetres.
pub const NUMBER_DEPTH: f64 = 0.6;

/// The tallest and smallest numbers, in millimetres.
const TALLEST_NUMBER: f64 = 12.0;
const SMALLEST_NUMBER: f64 = 5.0;

/// One flat cut across the whole model, square to an axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitCut {
    /// 0 for X, 1 for Y, 2 for Z.
    pub axis: usize,
    /// Where it crosses the axis, in the model's millimetres.
    pub at: f64,
}

impl FitCut {
    pub fn plane(self) -> Plane {
        let mut point = [0.0; 3];
        let mut normal = [0.0; 3];
        point[self.axis] = self.at;
        normal[self.axis] = 1.0;
        Plane { point, normal }
    }
}

/// One piece that the cuts leave: the box between cuts, and the box round
/// the model inside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitPiece {
    pub low: Point,
    pub high: Point,
    pub fits: bool,
}

impl FitPiece {
    pub fn size(&self) -> Point {
        std::array::from_fn(|axis| self.high[axis] - self.low[axis])
    }
}

/// The space left for pieces: the build space less the margin, or `None` if
/// nothing is left.
pub fn usable(space: Point, margin: f64) -> Option<Point> {
    let left = space.map(|size| size - margin);
    left.iter().all(|&size| size > 0.0).then_some(left)
}

/// True if a box of `size` fits in `space` when turned to lie along it in
/// any way.
pub fn fits_in(size: Point, space: Point) -> bool {
    let mut a = size;
    let mut b = space;
    a.sort_by(f64::total_cmp);
    b.sort_by(f64::total_cmp);
    (0..3).all(|k| a[k] <= b[k] + 1e-6)
}

/// The parts that need cutting: those of each group that is too big for the
/// space less the margin. A slicer keeps the parts of a group together, so a
/// group is printed as one. Empty if every group fits, or if the margin
/// leaves no space.
pub fn too_big(model: &Model, space: Point, margin: f64) -> Vec<usize> {
    let Some(left) = usable(space, margin) else {
        return Vec::new();
    };
    let mut boxes: Vec<Option<crate::model::Bounds>> = vec![None; model.groups.len().max(1)];
    for part in &model.parts {
        if part.group >= boxes.len() {
            boxes.resize(part.group + 1, None);
        }
        if let Some(bounds) = part.bounds() {
            let entry = &mut boxes[part.group];
            *entry = Some(entry.map_or(bounds, |b| b.union(bounds)));
        }
    }
    let group_fits: Vec<bool> = boxes
        .iter()
        .map(|bounds| {
            bounds.is_none_or(|b| {
                fits_in(
                    std::array::from_fn(|axis| f64::from(b.max[axis]) - f64::from(b.min[axis])),
                    left,
                )
            })
        })
        .collect();
    (0..model.parts.len())
        .filter(|&index| !group_fits[model.parts[index].group])
        .collect()
}

/// The fewest cuts square to the axes that leave pieces of `parts` that each
/// fit, with the pieces along each axis the same size. Empty if they already
/// fit. `None` if the margin leaves no space.
pub fn suggest_cuts(
    model: &Model,
    parts: &[usize],
    space: Point,
    margin: f64,
) -> Option<Vec<FitCut>> {
    let left = usable(space, margin)?;
    let Some(bounds) = parts
        .iter()
        .filter_map(|&index| model.parts.get(index)?.bounds())
        .reduce(crate::model::Bounds::union)
    else {
        return Some(Vec::new());
    };
    let low = bounds.min.map(f64::from);
    let size: Point = std::array::from_fn(|axis| f64::from(bounds.max[axis]) - low[axis]);
    if fits_in(size, left) {
        return Some(Vec::new());
    }
    // Each way of turning the pieces on the printer gives a number of pieces
    // along each axis; the fewest pieces win, then the fewest cuts, then
    // keeping the model's up the printer's up.
    const TURNS: [[usize; 3]; 6] = [
        [0, 1, 2],
        [1, 0, 2],
        [0, 2, 1],
        [2, 0, 1],
        [1, 2, 0],
        [2, 1, 0],
    ];
    let counts = |turn: [usize; 3]| -> [usize; 3] {
        std::array::from_fn(|axis| {
            ((size[axis] / left[turn[axis]]) - 1e-9).ceil().max(1.0) as usize
        })
    };
    let best = TURNS
        .iter()
        .enumerate()
        .map(|(order, &turn)| {
            let n = counts(turn);
            (n[0] * n[1] * n[2], n[0] + n[1] + n[2], order, n)
        })
        .min_by_key(|&(pieces, cuts, order, _)| (pieces, cuts, order))?;
    let n = best.3;
    let mut cuts = Vec::new();
    for axis in 0..3 {
        for k in 1..n[axis] {
            cuts.push(FitCut {
                axis,
                at: low[axis] + size[axis] * k as f64 / n[axis] as f64,
            });
        }
    }
    Some(cuts)
}

/// The pieces that some cuts of `parts` leave, with the box round each: the
/// parts of one group between the same cuts. Groups with no part in `parts`
/// are pieces as they are.
pub fn pieces(
    model: &Model,
    cuts: &[FitCut],
    parts: &[usize],
    space: Point,
    margin: f64,
) -> Vec<FitPiece> {
    let left = usable(space, margin).unwrap_or([0.0; 3]);
    let mut at: [Vec<f64>; 3] = Default::default();
    for cut in cuts {
        if cut.axis < 3 {
            at[cut.axis].push(cut.at);
        }
    }
    for list in &mut at {
        list.sort_by(f64::total_cmp);
        list.dedup();
    }
    let counts = at.clone().map(|list| list.len() + 1);
    let cell_of = |axis: usize, value: f64| at[axis].partition_point(|&cut| cut <= value);
    let cell_low = |axis: usize, k: usize| if k == 0 { f64::MIN } else { at[axis][k - 1] };
    let cell_high = |axis: usize, k: usize| at[axis].get(k).copied().unwrap_or(f64::MAX);
    let total = counts[0] * counts[1] * counts[2];
    let mut boxes: FxHashMap<(usize, usize), (Point, Point)> = FxHashMap::default();
    let mut grow = |key: (usize, usize), p: Point| {
        let entry = boxes.entry(key).or_insert((p, p));
        *entry = (
            std::array::from_fn(|k| entry.0[k].min(p[k])),
            std::array::from_fn(|k| entry.1[k].max(p[k])),
        );
    };
    for (index, part) in model.parts.iter().enumerate() {
        if parts.contains(&index) {
            continue;
        }
        if let Some(b) = part.bounds() {
            grow((part.group, total), b.min.map(f64::from));
            grow((part.group, total), b.max.map(f64::from));
        }
    }
    for &index in parts {
        let Some(part) = model.parts.get(index) else {
            continue;
        };
        let points: Vec<Point> = part
            .mesh
            .points()
            .iter()
            .map(|&p| part.placement.apply(p).map(f64::from))
            .collect();
        for triangle in part.mesh.triangles() {
            let corners = triangle.map(|c| points[c as usize]);
            let first: [usize; 3] = std::array::from_fn(|axis| {
                cell_of(
                    axis,
                    corners.iter().map(|p| p[axis]).fold(f64::MAX, f64::min),
                )
            });
            let last: [usize; 3] = std::array::from_fn(|axis| {
                cell_of(
                    axis,
                    corners.iter().map(|p| p[axis]).fold(f64::MIN, f64::max),
                )
            });
            for i in first[0]..=last[0] {
                for j in first[1]..=last[1] {
                    for k in first[2]..=last[2] {
                        let cell = [i, j, k];
                        let index = (part.group, (k * counts[1] + j) * counts[0] + i);
                        if first == last {
                            for p in corners {
                                grow(index, p);
                            }
                            continue;
                        }
                        let low: Point = std::array::from_fn(|a| cell_low(a, cell[a]));
                        let high: Point = std::array::from_fn(|a| cell_high(a, cell[a]));
                        for p in clip(&corners, low, high) {
                            grow(index, p);
                        }
                    }
                }
            }
        }
    }
    let mut found: Vec<((usize, usize), (Point, Point))> = boxes.into_iter().collect();
    found.sort_by_key(|&(key, _)| (key.1, key.0));
    found
        .into_iter()
        .map(|(_, (low, high))| {
            let size = std::array::from_fn(|k| high[k] - low[k]);
            FitPiece {
                low,
                high,
                fits: fits_in(size, left),
            }
        })
        .collect()
}

/// The part of a triangle inside a box, as the corners of its outline.
fn clip(corners: &[Point; 3], low: Point, high: Point) -> Vec<Point> {
    let mut polygon: Vec<Point> = corners.to_vec();
    for axis in 0..3 {
        for (limit, keep_below) in [(low[axis], false), (high[axis], true)] {
            if polygon.is_empty() {
                return polygon;
            }
            let inside = |p: &Point| {
                if keep_below {
                    p[axis] <= limit
                } else {
                    p[axis] >= limit
                }
            };
            let mut next = Vec::with_capacity(polygon.len() + 2);
            for k in 0..polygon.len() {
                let p = polygon[k];
                let q = polygon[(k + 1) % polygon.len()];
                if inside(&p) {
                    next.push(p);
                }
                if inside(&p) != inside(&q) {
                    let t = (limit - p[axis]) / (q[axis] - p[axis]);
                    let mut cross: Point = std::array::from_fn(|a| p[a] + (q[a] - p[a]) * t);
                    cross[axis] = limit;
                    next.push(cross);
                }
            }
            polygon = next;
        }
    }
    polygon
}

/// Why a model could not be cut to fit.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FitError {
    NotClosed,
    Cancelled,
}

/// What [`fit_model`] did besides cutting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FitReport {
    /// Pairs of faces that got a number.
    pub numbered: usize,
    /// Pairs of faces too small for a number.
    pub too_small_for_number: usize,
    /// Pairs of faces that got connectors.
    pub connected: usize,
    /// Pairs of faces with no room for a peg.
    pub no_room_for_peg: usize,
}

/// Cuts `parts` with each cut, then adds connectors and numbers to the faces
/// that each cut leaves. The pieces of a group between the same cuts become a
/// group of their own. [`Command::Fit`](crate::Command::Fit) does
/// this as one step that can be undone.
pub fn fit_model(
    model: &Model,
    cuts: &[FitCut],
    parts: &[usize],
    numbers: bool,
    peg: Option<&Peg>,
) -> Result<(Model, FitReport), crate::EditError> {
    fit(model, cuts, parts, numbers, peg, &Progress::default()).map_err(FitError::into_edit)
}

impl FitError {
    pub(crate) fn into_edit(self) -> crate::EditError {
        match self {
            Self::NotClosed => crate::EditError::NotClosed,
            Self::Cancelled => crate::EditError::Cancelled,
        }
    }
}

pub(crate) fn fit(
    model: &Model,
    cuts: &[FitCut],
    parts: &[usize],
    numbers: bool,
    peg: Option<&Peg>,
    progress: &Progress,
) -> Result<(Model, FitReport), FitError> {
    let mut new = model.clone();
    // Each part is named by its position while it is cut, so the pieces can
    // be named after it at the end.
    let names: Vec<String> = new.parts.iter().map(|part| part.name.clone()).collect();
    for (index, part) in new.parts.iter_mut().enumerate() {
        part.name = format!("#{index}");
    }
    let steps = cuts.len() as f32 + 1.0;
    let origin_of = |model: &Model| -> Vec<Option<usize>> {
        model
            .parts
            .iter()
            .map(|part| {
                part.name
                    .strip_prefix('#')
                    .and_then(|rest| rest.split(' ').next())
                    .and_then(|number| number.parse::<usize>().ok())
                    .filter(|&index| index < names.len())
            })
            .collect()
    };
    for (k, fit_cut) in cuts.iter().enumerate() {
        let to_cut: Vec<usize> = origin_of(&new)
            .iter()
            .enumerate()
            .filter(|(_, from)| from.is_some_and(|from| parts.contains(&from)))
            .map(|(index, _)| index)
            .collect();
        let progress = progress.part(k as f32 / steps, (k + 1) as f32 / steps);
        match cut(&new, fit_cut.plane(), &to_cut, &progress) {
            Ok(cut_model) => new = cut_model,
            Err(CutError::Missed) => {}
            Err(CutError::NotClosed) => return Err(FitError::NotClosed),
            Err(CutError::Cancelled) => return Err(FitError::Cancelled),
        }
    }
    // Name the pieces after the part they come from.
    let mut seen = vec![0_usize; names.len()];
    let origin = origin_of(&new);
    regroup(&mut new, &origin, parts, cuts);
    let mut total = vec![0_usize; names.len()];
    for &index in origin.iter().flatten() {
        total[index] += 1;
    }
    for (part, from) in new.parts.iter_mut().zip(&origin) {
        let Some(index) = *from else {
            continue;
        };
        let name = &names[index];
        part.name = if total[index] == 1 {
            name.clone()
        } else {
            seen[index] += 1;
            let base = if name.is_empty() { "Piece" } else { name };
            format!("{base} piece {}", seen[index])
        };
    }
    progress
        .at(cuts.len(), cuts.len() + 1)
        .map_err(|_| FitError::Cancelled)?;
    // The faces that the cuts left, in the order of the cuts.
    let on_cut = |joint: &Joint| {
        cuts.iter().any(|fit_cut| {
            let plane = fit_cut.plane();
            dot(joint.plane.normal, plane.normal).abs() > 0.999
                && (dot(sub(joint.plane.point, plane.point), plane.normal)).abs() < 0.05
        })
    };
    let mut found: Vec<Joint> = if cuts.is_empty() || (!numbers && peg.is_none()) {
        Vec::new()
    } else {
        joints(&new, &[]).into_iter().filter(on_cut).collect()
    };
    // Numbered from one end of the model to the other, axis by axis.
    let order = |joint: &Joint| {
        let axis = (0..3)
            .max_by(|&a, &b| {
                joint.plane.normal[a]
                    .abs()
                    .total_cmp(&joint.plane.normal[b].abs())
            })
            .unwrap_or(0);
        let p = joint.plane.point;
        (axis, p[axis], p[(axis + 1) % 3], p[(axis + 2) % 3])
    };
    found.sort_by(|a, b| {
        let (a, b) = (order(a), order(b));
        a.0.cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.total_cmp(&b.2))
            .then(a.3.total_cmp(&b.3))
    });
    let mut report = FitReport::default();
    if let Some(peg) = peg {
        for joint in &found {
            let most = if joint.area > 40.0 * peg.width * peg.width {
                2
            } else {
                1
            };
            let spots = best_spots(&new, joint, peg, most);
            if spots.is_empty() {
                report.no_room_for_peg += 1;
                continue;
            }
            match connect(&new, joint.parts, joint.plane, &spots, peg) {
                Ok(connected) => {
                    new = connected;
                    report.connected += 1;
                }
                Err(_) => report.no_room_for_peg += 1,
            }
        }
    }
    if numbers {
        for (k, joint) in found.iter().enumerate() {
            match engrave(&new, joint, k + 1) {
                Ok(Some(engraved)) => {
                    new = engraved;
                    report.numbered += 1;
                }
                Ok(None) | Err(_) => report.too_small_for_number += 1,
            }
        }
    }
    // A 3MF stores the parts group by group, so they are kept in that order,
    // and a saved copy has its parts in the same order as the model.
    new.parts.sort_by_key(|part| part.group);
    Ok((new, report))
}

/// Gives the pieces of each group that lie between the same cuts a group of
/// their own, so a slicer can place them on their own.
fn regroup(model: &mut Model, origin: &[Option<usize>], parts: &[usize], cuts: &[FitCut]) {
    let mut keys: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut key_of: Vec<Option<usize>> = vec![None; model.parts.len()];
    for (index, part) in model.parts.iter().enumerate() {
        if !origin[index].is_some_and(|from| parts.contains(&from)) {
            continue;
        }
        let Some(bounds) = part.bounds() else {
            continue;
        };
        let middle = bounds.center().map(f64::from);
        let cell: Vec<usize> = cuts
            .iter()
            .map(|cut| usize::from(middle[cut.axis] > cut.at))
            .collect();
        let key = (part.group, cell);
        let at = keys
            .iter()
            .position(|known| *known == key)
            .unwrap_or_else(|| {
                keys.push(key);
                keys.len() - 1
            });
        key_of[index] = Some(at);
    }
    let mut count: FxHashMap<usize, usize> = FxHashMap::default();
    for (group, _) in &keys {
        *count.entry(*group).or_default() += 1;
    }
    // Every group a part has must be listed before new ones are added.
    let highest = model
        .parts
        .iter()
        .map(|part| part.group + 1)
        .max()
        .unwrap_or(0);
    if model.groups.len() < highest {
        model.groups.resize(highest, None);
    }
    let mut numbered: FxHashMap<usize, usize> = FxHashMap::default();
    let mut new_group: Vec<usize> = Vec::with_capacity(keys.len());
    for (group, _) in &keys {
        if count[group] == 1 {
            new_group.push(*group);
            continue;
        }
        let number = numbered.entry(*group).or_default();
        *number += 1;
        let name = model.groups.get(*group).cloned().flatten();
        model
            .groups
            .push(name.map(|name| format!("{name} piece {number}")));
        new_group.push(model.groups.len() - 1);
    }
    for (part, key) in model.parts.iter_mut().zip(key_of) {
        if let Some(key) = key {
            part.group = new_group[key];
        }
    }
}

/// Engraves a number on both faces of a joint, where there is most room.
/// `None` if there is no room for one.
fn engrave(model: &Model, joint: &Joint, number: usize) -> Result<Option<Model>, ConnectError> {
    let Some((middle, room)) = crate::connect::roomiest(model, joint) else {
        return Ok(None);
    };
    let digits: Vec<u8> = number.to_string().bytes().map(|b| b - b'0').collect();
    // The number's half width and height for a height of 1, with its dot.
    let (half_w, half_h) = number_half_size(digits.len());
    let per_height = (half_w * half_w + half_h * half_h).sqrt();
    let height = ((room - crate::connect::THINNEST_WALL) / per_height).min(TALLEST_NUMBER);
    if height < SMALLEST_NUMBER {
        return Ok(None);
    }
    let normal = joint.plane.normal;
    // Up on the face is the way up the model, or towards the back when the
    // face lies flat.
    let towards = if normal[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let up = unit(sub(towards, scale(normal, dot(towards, normal))));
    let mut new = model.clone();
    for (side, part) in joint.parts.iter().enumerate() {
        // Each face is read from outside it.
        let out = if side == 0 {
            normal
        } else {
            scale(normal, -1.0)
        };
        let right = cross(up, out);
        let shapes: Vec<Vec<Point>> = number_shapes(&digits, height)
            .into_iter()
            .map(|shape| {
                shape
                    .into_iter()
                    .map(|[x, y]| add(middle, add(scale(right, x), scale(up, y))))
                    .collect()
            })
            .collect();
        let plane = Plane {
            point: joint.plane.point,
            normal: out,
        };
        new.parts[*part] = cut_shapes(&new.parts[*part], plane, &shapes, NUMBER_DEPTH)?;
    }
    Ok(Some(new))
}

/// How wide a digit is, how thick its strokes are, and the gap between
/// strokes and between digits, for a height of 1.
const DIGIT_WIDTH: f64 = 0.6;
const STROKE: f64 = 0.12;
const GAP: f64 = 0.035;
const SPACE: f64 = 0.25;

/// Which of the seven strokes each digit has: top, top right, bottom right,
/// bottom, bottom left, top left, middle.
const STROKES: [[bool; 7]; 10] = [
    [true, true, true, true, true, true, false],
    [false, true, true, false, false, false, false],
    [true, true, false, true, true, false, true],
    [true, true, true, true, false, false, true],
    [false, true, true, false, false, true, true],
    [true, false, true, true, false, true, true],
    [true, false, true, true, true, true, true],
    [true, true, true, false, false, false, false],
    [true, true, true, true, true, true, true],
    [true, true, true, true, false, true, true],
];

/// Half the width and height of a number of `count` digits and its dot, for
/// a height of 1.
fn number_half_size(count: usize) -> (f64, f64) {
    let width = count as f64 * (DIGIT_WIDTH + SPACE) + STROKE;
    (width / 2.0, 0.5)
}

/// The strokes of a number, as rectangles laid flat round its middle, with a
/// dot at the bottom right so it can't be read upside down.
fn number_shapes(digits: &[u8], height: f64) -> Vec<Vec<[f64; 2]>> {
    let (half_w, _) = number_half_size(digits.len());
    let (w, t, g, h) = (DIGIT_WIDTH, STROKE, GAP, 0.5);
    let rectangle = |x0: f64, y0: f64, x1: f64, y1: f64| {
        vec![
            [x0 * height, y0 * height],
            [x1 * height, y0 * height],
            [x1 * height, y1 * height],
            [x0 * height, y1 * height],
        ]
    };
    let mut shapes = Vec::new();
    for (k, &digit) in digits.iter().enumerate() {
        let left = -half_w + k as f64 * (w + SPACE);
        let right = left + w;
        let across = (left + t + g, right - t - g);
        let strokes = [
            (across.0, h - t, across.1, h),
            (right - t, g / 2.0 + t / 2.0, right, h - t - g),
            (right - t, -h + t + g, right, -g / 2.0 - t / 2.0),
            (across.0, -h, across.1, -h + t),
            (left, -h + t + g, left + t, -g / 2.0 - t / 2.0),
            (left, g / 2.0 + t / 2.0, left + t, h - t - g),
            (across.0, -t / 2.0, across.1, t / 2.0),
        ];
        for (stroke, &on) in strokes.iter().zip(&STROKES[usize::from(digit.min(9))]) {
            if on {
                shapes.push(rectangle(stroke.0, stroke.1, stroke.2, stroke.3));
            }
        }
    }
    let dot_left = half_w - t;
    shapes.push(rectangle(dot_left, -h, half_w, -h + t));
    shapes
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: Point, s: f64) -> Point {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: Point) -> Point {
    let length = dot(a, a).sqrt();
    if length > 0.0 {
        scale(a, 1.0 / length)
    } else {
        a
    }
}
