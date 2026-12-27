//! Cutting parts in two with a flat plane, and closing both sides.

use std::sync::Arc;

use rustc_hash::FxHashMap;
use spade::handles::FixedVertexHandle;
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

use crate::model::{Mesh, Model, Part};
use crate::paint::{Cover, FilamentNumber, Paint, Shape, Spot};
use crate::progress::{Cancelled, Progress};
use crate::tree::{cross_f64, dot_f64, minus_f64};

type Point = [f64; 3];

/// A flat plane, in the model's millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    /// Any spot on the plane.
    pub point: Point,
    /// The direction that the plane faces. The part on this side comes first.
    pub normal: Point,
}

/// Why a cut could not be made.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CutError {
    /// The plane goes past every part.
    Missed,
    /// A part is not closed where the plane goes through it.
    NotClosed,
    Cancelled,
}

impl From<Cancelled> for CutError {
    fn from(Cancelled: Cancelled) -> Self {
        Self::Cancelled
    }
}

/// How finely the paint of a divided triangle is divided again where the cut
/// goes through it, in the part's own millimetres.
const FINEST: f64 = 0.05;

/// Cuts some parts in two. Each one that the plane goes through is replaced by
/// the part on the side that the plane faces, and then the other one.
pub(crate) fn cut(
    model: &Model,
    plane: Plane,
    parts: &[usize],
    progress: &Progress,
) -> Result<Model, CutError> {
    let mut new = model.clone();
    new.parts.clear();
    let total: usize = parts
        .iter()
        .filter_map(|&index| model.parts.get(index))
        .map(|part| part.mesh.triangles().len())
        .sum();
    let mut done = 0;
    let mut is_cut = false;
    for (index, part) in model.parts.iter().enumerate() {
        if !parts.contains(&index) {
            new.parts.push(part.clone());
            continue;
        }
        let count = part.mesh.triangles().len();
        let progress = progress.part(
            done as f32 / total.max(1) as f32,
            (done + count) as f32 / total.max(1) as f32,
        );
        done += count;
        match cut_part(part, plane, &progress)? {
            Some([front, back]) => {
                new.parts.extend([front, back]);
                is_cut = true;
            }
            None => new.parts.push(part.clone()),
        }
    }
    if is_cut {
        Ok(new)
    } else {
        Err(CutError::Missed)
    }
}

/// Where a triangle of a side comes from.
#[derive(Clone, Copy)]
enum Source {
    /// A whole old triangle.
    Old(usize),
    /// A piece of an old triangle.
    Piece(usize),
    /// The cut face.
    Face,
}

/// The triangles on one side of the plane.
#[derive(Default)]
struct Side {
    triangles: Vec<[u32; 3]>,
    sources: Vec<Source>,
}

impl Side {
    fn push(&mut self, corners: [u32; 3], source: Source) {
        // Two corners in one place make a triangle without area, which is
        // only in the way.
        let [a, b, c] = corners;
        if a != b && b != c && c != a {
            self.triangles.push(corners);
            self.sources.push(source);
        }
    }
}

fn cut_part(part: &Part, plane: Plane, progress: &Progress) -> Result<Option<[Part; 2]>, CutError> {
    let mesh = &part.mesh;
    // The plane in the part's own space: a point x is on it where
    // normal · x + offset is zero.
    let rows = part.placement.0;
    let normal: Point =
        std::array::from_fn(|axis| (0..3).map(|row| rows[row][axis] * plane.normal[row]).sum());
    let shift: Point = std::array::from_fn(|row| rows[row][3]);
    let offset = dot_f64(plane.normal, minus_f64(shift, plane.point));
    let length = dot_f64(normal, normal).sqrt();
    let Some(bounds) = mesh.bounds() else {
        return Ok(None);
    };
    if length == 0.0 || !length.is_finite() {
        return Ok(None);
    }
    let size = bounds.size().into_iter().fold(0.0_f32, f32::max);
    // Points closer than this to the plane are on it. Their numbers aren't
    // more exact than this in any case.
    let near = f64::from(size) * 1e-6;
    let height = |point: [f32; 3]| -> f64 {
        let value = (dot_f64(normal, point.map(f64::from)) + offset) / length;
        if value.abs() <= near { 0.0 } else { value }
    };
    let heights: Vec<f64> = mesh.points().iter().map(|&point| height(point)).collect();
    if heights.iter().all(|&h| h >= 0.0) || heights.iter().all(|&h| h <= 0.0) {
        return Ok(None);
    }

    let mut points = mesh.points().to_vec();
    // The new point on each edge that the plane crosses
    let mut crossings: FxHashMap<[u32; 2], u32> = FxHashMap::default();
    let mut crossing = |points: &mut Vec<[f32; 3]>, a: u32, b: u32| -> u32 {
        let key = [a.min(b), a.max(b)];
        *crossings.entry(key).or_insert_with(|| {
            let [from, to] = key.map(|at| points[at as usize].map(f64::from));
            let [h_from, h_to] = key.map(|at| heights[at as usize]);
            let share = h_from / (h_from - h_to);
            let point =
                std::array::from_fn(|axis| (from[axis] + (to[axis] - from[axis]) * share) as f32);
            points.push(point);
            (points.len() - 1) as u32
        })
    };
    let up = normal.map(|value| value / length);
    let mut sides = [Side::default(), Side::default()];
    for (index, &corners) in mesh.triangles().iter().enumerate() {
        progress.step(index, mesh.triangles().len())?;
        let h = corners.map(|corner| heights[corner as usize]);
        if h.iter().all(|&h| h == 0.0) {
            // In the plane: it closes the solid on the side it faces away
            // from.
            let [a, b, c] = corners.map(|corner| mesh.points()[corner as usize].map(f64::from));
            let facing = dot_f64(cross_f64(minus_f64(b, a), minus_f64(c, a)), up);
            sides[usize::from(facing > 0.0)].push(corners, Source::Old(index));
        } else if h.iter().all(|&h| h >= 0.0) {
            sides[0].push(corners, Source::Old(index));
        } else if h.iter().all(|&h| h <= 0.0) {
            sides[1].push(corners, Source::Old(index));
        } else {
            // Start with the corner that is alone on its side, or on the
            // plane.
            let sign = h.map(|h| {
                if h > 0.0 {
                    1
                } else if h < 0.0 {
                    -1
                } else {
                    0
                }
            });
            let start = (0..3)
                .find(|&at| sign[at] == 0)
                .or_else(|| {
                    (0..3).find(|&at| {
                        sign[at] != sign[(at + 1) % 3] && sign[at] != sign[(at + 2) % 3]
                    })
                })
                .unwrap_or(0);
            let [a, b, c] = [0, 1, 2].map(|step| corners[(start + step) % 3]);
            let [sa, sb, _] = [0, 1, 2].map(|step| sign[(start + step) % 3]);
            let side_of = |sign: i32| usize::from(sign < 0);
            if sa == 0 {
                // The plane goes through a and across the opposite side.
                let m = crossing(&mut points, b, c);
                sides[side_of(sb)].push([a, b, m], Source::Piece(index));
                sides[side_of(-sb)].push([a, m, c], Source::Piece(index));
            } else {
                let (ab, ca) = (crossing(&mut points, a, b), crossing(&mut points, c, a));
                sides[side_of(sa)].push([a, ab, ca], Source::Piece(index));
                let other = &mut sides[side_of(-sa)];
                other.push([ab, b, c], Source::Piece(index));
                other.push([ab, c, ca], Source::Piece(index));
            }
        }
    }

    // Every side has an opening where it was cut. The face that closes the
    // front faces back along the plane, and the other way round.
    let basis = basis(up);
    for (side, faces_up) in sides.iter_mut().zip([false, true]) {
        let flat = |at: u32| {
            let point = points[at as usize].map(f64::from);
            Point2::new(dot_f64(point, basis[0]), dot_f64(point, basis[1]))
        };
        let on_plane = |at: u32| (at as usize) >= heights.len() || heights[at as usize] == 0.0;
        let face = close(&side.triangles, flat, on_plane, faces_up)?;
        for corners in face {
            side.push(corners, Source::Face);
        }
    }
    let [mut front, mut back] = sides.map(|side| side_part(part, &points, side));
    // The arrow on the plane points at the first.
    for (part, number) in [(&mut front, 1), (&mut back, 2)] {
        part.name = if part.name.is_empty() {
            number.to_string()
        } else {
            format!("{} ({number})", part.name)
        };
    }
    Ok(Some([front, back]))
}

/// Two directions along a plane that faces `up`, such that the first turned
/// to the second turns around `up`.
fn basis(up: Point) -> [Point; 2] {
    let helper = if up[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let first = cross_f64(helper, up);
    let length = dot_f64(first, first).sqrt();
    let first = first.map(|value| value / length);
    [first, cross_f64(up, first)]
}

/// Finds the triangles that close the openings of a side. Every edge that has
/// no partner must lie in the plane. `faces_up` says which way the new
/// triangles face: along the plane's direction or against it.
fn close(
    triangles: &[[u32; 3]],
    flat: impl Fn(u32) -> Point2<f64>,
    on_plane: impl Fn(u32) -> bool,
    faces_up: bool,
) -> Result<Vec<[u32; 3]>, CutError> {
    let mut edges: FxHashMap<[u32; 2], i32> = FxHashMap::default();
    for corners in triangles {
        for side in 0..3 {
            let [a, b] = [corners[side], corners[(side + 1) % 3]];
            *edges.entry([a, b]).or_default() += 1;
            *edges.entry([b, a]).or_default() -= 1;
        }
    }
    // An edge that goes one way more often than back is open.
    let mut open: Vec<[u32; 2]> = edges
        .iter()
        .filter(|(_, count)| **count > 0)
        .flat_map(|(&edge, &count)| std::iter::repeat_n(edge, count as usize))
        .collect();
    if open.is_empty() {
        return Ok(Vec::new());
    }
    open.sort_unstable();
    if !open.iter().all(|&[a, b]| on_plane(a) && on_plane(b)) {
        return Err(CutError::NotClosed);
    }

    let mut flat_face = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
    let mut handles: FxHashMap<u32, FixedVertexHandle> = FxHashMap::default();
    // Points in the same place become one. Each handle keeps the first.
    let mut corner_of: FxHashMap<usize, u32> = FxHashMap::default();
    for &corner in open.as_flattened() {
        if let std::collections::hash_map::Entry::Vacant(entry) = handles.entry(corner) {
            let handle = flat_face
                .insert(flat(corner))
                .map_err(|_| CutError::NotClosed)?;
            entry.insert(handle);
            corner_of.entry(handle.index()).or_insert(corner);
        }
    }
    for &[a, b] in &open {
        let [from, to] = [handles[&a], handles[&b]];
        if from == to {
            continue;
        }
        // Edges of a closed part never cross on the plane.
        if !flat_face.can_add_constraint(from, to) {
            return Err(CutError::NotClosed);
        }
        flat_face.add_constraint(from, to);
    }
    // The new face is beside each open edge: to its left if it faces back,
    // because it goes round the other way then.
    let mut is_inside = vec![false; flat_face.num_all_faces()];
    let mut waiting = Vec::new();
    for &[a, b] in &open {
        let [from, to] = if faces_up { [b, a] } else { [a, b] }.map(|at| handles[&at]);
        let Some(edge) = flat_face.get_edge_from_neighbors(from, to) else {
            continue;
        };
        if let Some(face) = edge.face().as_inner() {
            let index = face.fix().index();
            if !is_inside[index] {
                is_inside[index] = true;
                waiting.push(face.fix());
            }
        } else {
            return Err(CutError::NotClosed);
        }
    }
    let mut found = Vec::new();
    while let Some(face) = waiting.pop() {
        let face = flat_face.face(face);
        let corners = face
            .vertices()
            .map(|vertex| corner_of[&vertex.fix().index()]);
        let [a, b, c] = corners;
        found.push(if faces_up { [a, b, c] } else { [a, c, b] });
        for edge in face.adjacent_edges() {
            if edge.is_constraint_edge() {
                continue;
            }
            let Some(next) = edge.rev().face().as_inner() else {
                // It reached the outside, so the outline was not closed.
                return Err(CutError::NotClosed);
            };
            let index = next.fix().index();
            if !is_inside[index] {
                is_inside[index] = true;
                waiting.push(next.fix());
            }
        }
    }
    // Corners that became one must be one in the side too.
    let mut same: Vec<(u32, u32)> = handles
        .iter()
        .map(|(&corner, handle)| (corner, corner_of[&handle.index()]))
        .filter(|(corner, kept)| corner != kept)
        .collect();
    same.sort_unstable();
    if !same.is_empty() {
        return Err(CutError::NotClosed);
    }
    Ok(found)
}

/// Makes a part of one side.
fn side_part(part: &Part, points: &[[f32; 3]], side: Side) -> Part {
    let paint = part.paint.as_ref().map(|old| {
        let mut paint = Paint::default();
        let mesh = &part.mesh;
        let corners_of = |corners: [u32; 3]| corners.map(|at| points[at as usize].map(f64::from));
        for (&corners, source) in side.triangles.iter().zip(&side.sources) {
            let spot = match *source {
                Source::Old(index) => old.spot(index),
                Source::Piece(index) => {
                    let old_corners = corners_of(mesh.triangles()[index]);
                    let spot = old.spot(index);
                    spot.part_of(old_corners, corners_of(corners), part.filament)
                }
                Source::Face => Spot::Whole(None),
            };
            paint.push_spot(spot);
        }
        Arc::new(paint)
    });
    let mesh = Mesh::new(points.to_vec(), side.triangles).without_loose_points();
    let paint = paint.filter(|paint| !paint.is_bare());
    Part {
        mesh: Arc::new(mesh),
        paint,
        ..part.clone()
    }
}

impl Spot {
    /// The paint on a piece of a triangle. Both are given by their corners in
    /// the same space. `own` is the filament of spots that have none.
    fn part_of(&self, old: [Point; 3], new: [Point; 3], own: Option<FilamentNumber>) -> Self {
        let Self::Divided(_) = self else {
            return self.clone();
        };
        let frame = Frame::of(old);
        let mut pieces = Vec::new();
        let old_f32 = old.map(|corner| corner.map(|value| value as f32));
        self.pieces(old_f32, |corners, filament| {
            let corners = corners.map(|corner| frame.flat(corner.map(f64::from)));
            pieces.push((corners, filament));
        });
        let middle: Point =
            std::array::from_fn(|axis| new.iter().map(|corner| corner[axis]).sum::<f64>() / 3.0);
        let middle = frame.flat(middle);
        let first = pieces
            .iter()
            .find(|(corners, _)| contains(corners, middle))
            .and_then(|(_, filament)| *filament);
        let mut spot = Self::Whole(first);
        let mut others: Vec<Option<FilamentNumber>> =
            pieces.iter().map(|(_, filament)| *filament).collect();
        others.sort_unstable();
        others.dedup();
        for filament in others.into_iter().filter(|&filament| filament != first) {
            // Painting with the part's own filament leaves none of its own.
            let Some(number) = filament.or(own) else {
                continue;
            };
            let region = Region {
                frame: &frame,
                pieces: &pieces,
                filament,
            };
            if let Some(painted) = spot.painted(new, &region, number, own, FINEST) {
                spot = painted;
            }
        }
        spot
    }
}

/// Positions on the flat surface of a triangle.
struct Frame {
    start: Point,
    axes: [Point; 2],
}

impl Frame {
    fn of([a, b, c]: [Point; 3]) -> Self {
        let first = minus_f64(b, a);
        let up = cross_f64(first, minus_f64(c, a));
        let second = cross_f64(up, first);
        let unit = |way: Point| {
            let length = dot_f64(way, way).sqrt();
            if length > 0.0 {
                way.map(|value| value / length)
            } else {
                [0.0; 3]
            }
        };
        Self {
            start: a,
            axes: [unit(first), unit(second)],
        }
    }

    fn flat(&self, point: Point) -> [f64; 2] {
        let way = minus_f64(point, self.start);
        self.axes.map(|axis| dot_f64(way, axis))
    }
}

type Flat = [[f64; 2]; 3];

/// The pieces of an old triangle that have one filament.
struct Region<'a> {
    frame: &'a Frame,
    pieces: &'a [(Flat, Option<FilamentNumber>)],
    filament: Option<FilamentNumber>,
}

impl Shape for Region<'_> {
    fn cover(&self, corners: &[Point; 3]) -> Cover {
        let flat = corners.map(|corner| self.frame.flat(corner));
        let overlaps = |is_same: bool| {
            self.pieces.iter().any(|(piece, filament)| {
                (*filament == self.filament) == is_same && overlap(piece, &flat)
            })
        };
        // The pieces cover the old triangle without gaps.
        if !overlaps(true) {
            Cover::Nothing
        } else if !overlaps(false) {
            Cover::All
        } else {
            Cover::Partly
        }
    }

    fn has(&self, spot: Point) -> bool {
        let flat = self.frame.flat(spot);
        let piece = self
            .pieces
            .iter()
            .find(|(corners, _)| contains(corners, flat));
        piece.is_some_and(|(_, filament)| *filament == self.filament)
    }
}

fn across(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// True if a spot is inside a triangle or on its edge.
fn contains(corners: &Flat, spot: [f64; 2]) -> bool {
    let [a, b, c] = *corners;
    let turns = [across(a, b, spot), across(b, c, spot), across(c, a, spot)];
    let tolerance = across(a, b, c).abs() * 1e-9;
    turns.iter().all(|&turn| turn >= -tolerance) || turns.iter().all(|&turn| turn <= tolerance)
}

/// True if two triangles share more than an edge or a corner.
fn overlap(one: &Flat, other: &Flat) -> bool {
    let size = across(one[0], one[1], one[2])
        .abs()
        .max(across(other[0], other[1], other[2]).abs());
    let tolerance = size.sqrt() * 1e-9;
    for corners in [one, other] {
        for side in 0..3 {
            let [a, b] = [corners[side], corners[(side + 1) % 3]];
            let normal = [b[1] - a[1], a[0] - b[0]];
            let length = normal[0].hypot(normal[1]);
            if length == 0.0 {
                continue;
            }
            let along = |point: [f64; 2]| (point[0] * normal[0] + point[1] * normal[1]) / length;
            let range = |corners: &Flat| {
                let values = corners.map(along);
                (
                    values.iter().copied().fold(f64::INFINITY, f64::min),
                    values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                )
            };
            let ((low, high), (other_low, other_high)) = (range(one), range(other));
            if high <= other_low + tolerance || other_high <= low + tolerance {
                return false;
            }
        }
    }
    true
}
