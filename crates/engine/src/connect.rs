//! Connectors: matching holes in two flat faces that touch, such as the two
//! faces of a cut, and pegs that join them.
//!
//! A hole always starts on a flat face, so no general way of combining solids
//! is needed. The face is filled with triangles again with the hole's outline
//! left out, and walls and a floor close the hole. See ADR 0010.

use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

use crate::cut::Plane;
use crate::model::{Mesh, Model, Part, Placement};
use crate::paint::{Paint, Spot};

type Point = [f64; 3];
type Flat = [f64; 2];

/// The shape of a peg, seen from its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PegShape {
    Round,
    /// Three equal sides. It can't turn in its hole.
    Triangle,
    /// Four sides at right angles. It can't turn in its hole.
    Rectangle,
}

/// A peg and the holes it fits. Lengths are in millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peg {
    pub shape: PegShape,
    /// Across a round peg, along a side of a triangle, or the short side of a
    /// rectangle.
    pub width: f64,
    /// The long side of a rectangle. Not used by the other shapes.
    pub length: f64,
    /// How deep each hole goes. The peg is twice as long, less the clearance
    /// at both ends.
    pub depth: f64,
    /// The gap between the peg and the wall of its hole, on each side.
    pub clearance: f64,
}

/// The gap on each side that most printers fit with. A test piece finds the
/// right one for a printer.
pub const CLEARANCE: f64 = 0.2;

/// The thinnest wall left between a hole and the edge of its face.
pub const THINNEST_WALL: f64 = 1.0;

impl Default for Peg {
    fn default() -> Self {
        Self {
            shape: PegShape::Round,
            width: 5.0,
            length: 8.0,
            depth: 5.0,
            clearance: CLEARANCE,
        }
    }
}

impl Peg {
    /// How far the peg reaches from its middle, at most, with the clearance.
    fn reach(&self) -> f64 {
        let c = self.clearance;
        match self.shape {
            PegShape::Round => self.width / 2.0 + c,
            // From the middle to a corner, which moves out twice as far.
            PegShape::Triangle => self.width / 3_f64.sqrt() + 2.0 * c,
            PegShape::Rectangle => {
                ((self.width + 2.0 * c).powi(2) + (self.length + 2.0 * c).powi(2)).sqrt() / 2.0
            }
        }
    }

    /// The outline of the peg round its middle, grown by `grow` on each
    /// side, as spots along two directions at right angles. It goes round
    /// anticlockwise.
    pub fn outline(&self, grow: f64) -> Vec<[f64; 2]> {
        match self.shape {
            PegShape::Round => {
                let radius = self.width / 2.0 + grow;
                (0..ROUND_SIDES)
                    .map(|k| {
                        let angle = k as f64 / ROUND_SIDES as f64 * std::f64::consts::TAU;
                        [radius * angle.cos(), radius * angle.sin()]
                    })
                    .collect()
            }
            PegShape::Triangle => {
                // The circle inside grows by `grow`, so the corners move out
                // by twice as much.
                let corner = self.width / 3_f64.sqrt() + 2.0 * grow;
                (0..3)
                    .map(|k| {
                        let angle =
                            std::f64::consts::FRAC_PI_2 + k as f64 / 3.0 * std::f64::consts::TAU;
                        [corner * angle.cos(), corner * angle.sin()]
                    })
                    .collect()
            }
            PegShape::Rectangle => {
                let (x, y) = (self.length / 2.0 + grow, self.width / 2.0 + grow);
                vec![[-x, -y], [x, -y], [x, y], [-x, y]]
            }
        }
    }
}

/// The sides of the outline of a round peg. Enough that it prints round.
const ROUND_SIDES: usize = 48;

/// Two flat faces of two parts that lie on each other, facing opposite ways,
/// such as the two faces of a cut.
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    /// Positions in [`Model::parts`].
    pub parts: [usize; 2],
    /// The plane of the faces. It faces out of the first part, towards the
    /// second. Its point is in the middle of where the faces overlap.
    pub plane: Plane,
    /// How much of the faces overlap, in square millimetres.
    pub area: f64,
}

/// Why connectors could not be added.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ConnectError {
    /// A part has no flat face on the plane.
    NoFace,
    /// A hole is too near the edge of its face, or not on it.
    NearEdge,
    /// A hole would come out of the part somewhere else.
    BreaksThrough,
    /// Two holes overlap.
    Overlap,
    /// A hole all the way through would not come out on a flat face that
    /// faces the other way.
    NoFarFace,
}

/// Faces smaller than this, in square millimetres, are too small for a peg.
const SMALLEST_FACE: f64 = 4.0;

/// Finds the flat faces of the parts that lie on each other, largest first.
/// Only the parts with `true` in `visible`, or all if it is shorter, are
/// looked at.
pub fn joints(model: &Model, visible: &[bool]) -> Vec<Joint> {
    let shown = |index: usize| visible.get(index) != Some(&false);
    let faces: Vec<(usize, Vec<FlatFace>)> = model
        .parts
        .iter()
        .enumerate()
        .filter(|&(index, _)| shown(index))
        .map(|(index, part)| (index, flat_faces(part)))
        .collect();
    let mut found = Vec::new();
    for (k, (first, first_faces)) in faces.iter().enumerate() {
        for (second, second_faces) in &faces[k + 1..] {
            for a in first_faces {
                for b in second_faces {
                    if dot(a.normal, b.normal) > -0.999 || (a.offset + b.offset).abs() > 0.05 {
                        continue;
                    }
                    let shared = Shared::new(a, b);
                    let Some((middle, area)) = shared.middle() else {
                        continue;
                    };
                    if area < SMALLEST_FACE {
                        continue;
                    }
                    found.push(Joint {
                        parts: [*first, *second],
                        plane: Plane {
                            point: middle,
                            normal: a.normal,
                        },
                        area,
                    });
                }
            }
        }
    }
    found.sort_by(|a, b| b.area.total_cmp(&a.area));
    found
}

/// The spots on a joint with the most room for a peg, at most `most` of
/// them and at least the width of two holes apart. Empty if no peg fits.
pub fn best_spots(model: &Model, joint: &Joint, peg: &Peg, most: usize) -> Vec<Point> {
    let [Some(a), Some(b)] = joint.parts.map(|index| model.parts.get(index)) else {
        return Vec::new();
    };
    let (part_a, part_b) = (a, b);
    let normal = joint.plane.normal;
    let offset = dot(normal, joint.plane.point);
    let (Some(a), Some(b)) = (
        face_on(a, normal, offset),
        face_on(b, scale(normal, -1.0), -offset),
    ) else {
        return Vec::new();
    };
    let shared = Shared::new(&a, &b);
    let need = peg.reach() + THINNEST_WALL;
    let rooms = shared.rooms();
    // Spots with a little more room than needed when there are any, so pegs
    // don't sit right at the edge.
    let roomy = need + 2.0;
    let enough = if rooms.iter().any(|&(_, room)| room >= roomy) {
        roomy
    } else {
        need
    };
    let mut spots: Vec<(Flat, f64)> = rooms
        .into_iter()
        .filter(|&(_, room)| room >= enough)
        .collect();
    let turned = Plane {
        point: joint.plane.point,
        normal: scale(normal, -1.0),
    };
    let fits = |spot: Flat| {
        let placed = [a.frame.place(spot)];
        cut_holes(part_a, joint.plane, &placed, peg).is_ok()
            && cut_holes(part_b, turned, &placed, peg).is_ok()
    };
    // A spot with room on the face can still be over a thin part, so each
    // is tried, up to a limit.
    let middle = spots
        .iter()
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .map(|&(spot, _)| spot);
    let mut chosen: Vec<Flat> = Vec::new();
    let mut tries = 0;
    while chosen.len() < most && tries < MOST_TRIES && !spots.is_empty() {
        // One peg goes where there is most room. With more, the first goes
        // as far as it can from there, and each next one as far as it can
        // from the others, so they spread out.
        let score = |&(spot, room): &(Flat, f64)| {
            if chosen.is_empty() && most == 1 {
                room
            } else if chosen.is_empty() {
                middle.map_or(room, |middle| distance2(middle, spot))
            } else {
                chosen
                    .iter()
                    .map(|other| distance2(*other, spot))
                    .fold(f64::MAX, f64::min)
            }
        };
        let best = spots
            .iter()
            .enumerate()
            .max_by(|x, y| score(x.1).total_cmp(&score(y.1)))
            .map(|(at, _)| at);
        let Some(best) = best else {
            break;
        };
        let (spot, _) = spots.swap_remove(best);
        if !chosen.is_empty() && score(&(spot, 0.0)) < 2.0 * need {
            break;
        }
        tries += 1;
        if fits(spot) {
            chosen.push(spot);
        }
    }
    chosen.into_iter().map(|spot| a.frame.place(spot)).collect()
}

/// The spot on a joint with the most room, placed in the model, and how far
/// it is from the nearest edge of either face.
pub(crate) fn roomiest(model: &Model, joint: &Joint) -> Option<(Point, f64)> {
    let [Some(a), Some(b)] = joint.parts.map(|index| model.parts.get(index)) else {
        return None;
    };
    let normal = joint.plane.normal;
    let offset = dot(normal, joint.plane.point);
    let a = face_on(a, normal, offset)?;
    let b = face_on(b, scale(normal, -1.0), -offset)?;
    let shared = Shared::new(&a, &b);
    shared
        .rooms()
        .into_iter()
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(spot, room)| (a.frame.place(spot), room))
}

/// The largest flat face of a part on a plane.
fn face_on(part: &Part, normal: Point, offset: f64) -> Option<FlatFace> {
    flat_faces(part)
        .into_iter()
        .filter(|face| dot(face.normal, normal) > 0.999 && (face.offset - offset).abs() < 0.05)
        .max_by(|x, y| x.area.total_cmp(&y.area))
}

/// How many spots [`best_spots`] tries before it gives up.
const MOST_TRIES: usize = 24;

/// One flat face of a part, placed in the model.
struct FlatFace {
    normal: Point,
    offset: f64,
    area: f64,
    frame: Frame,
    /// The triangles laid flat in `frame`.
    triangles: Vec<[Flat; 3]>,
    /// The sides of the face's outline, laid flat.
    sides: Vec<[Flat; 2]>,
}

/// The flat faces of a part, placed in the model: triangles that lie in one
/// plane and touch, at least [`SMALLEST_FACE`] square millimetres.
fn flat_faces(part: &Part) -> Vec<FlatFace> {
    let points: Vec<Point> = part
        .mesh
        .points()
        .iter()
        .map(|&point| part.placement.apply(point).map(f64::from))
        .collect();
    let triangles = part.mesh.triangles();
    // Triangles of the same plane, by the plane rounded.
    let mut planes: FxHashMap<[i64; 4], Vec<u32>> = FxHashMap::default();
    let mut facing = Vec::with_capacity(triangles.len());
    for (at, triangle) in triangles.iter().enumerate() {
        let [a, b, c] = triangle.map(|corner| points[corner as usize]);
        let across = cross(sub(b, a), sub(c, a));
        let area = length(across) / 2.0;
        let normal = unit(across);
        facing.push((normal, area));
        if area <= 0.0 {
            continue;
        }
        let offset = dot(normal, a);
        let key = [
            (normal[0] * 500.0).round() as i64,
            (normal[1] * 500.0).round() as i64,
            (normal[2] * 500.0).round() as i64,
            (offset * 20.0).round() as i64,
        ];
        planes.entry(key).or_default().push(at as u32);
    }
    // Rounding can put a face on both sides of a step, so planes that are
    // nearly the same are joined. Only the larger ones can matter.
    let mut groups: Vec<(Point, f64, f64, Vec<u32>)> = Vec::new();
    let mut nearby: FxHashMap<[i64; 4], Vec<usize>> = FxHashMap::default();
    for list in planes.into_values() {
        let area: f64 = list.iter().map(|&at| facing[at as usize].1).sum();
        if area < SMALLEST_FACE / 8.0 {
            continue;
        }
        let normal = unit(list.iter().fold([0.0; 3], |sum, &at| {
            let (each, area) = facing[at as usize];
            add(sum, scale(each, area))
        }));
        let offset = dot(normal, points[triangles[list[0] as usize][0] as usize]);
        // Only groups in nearby cells of a coarser rounding can be the same
        // plane, so a model with many small planes stays quick.
        let coarse = [
            (normal[0] * 50.0).round() as i64,
            (normal[1] * 50.0).round() as i64,
            (normal[2] * 50.0).round() as i64,
            (offset * 10.0).round() as i64,
        ];
        let mut same = None;
        'search: for d0 in -1..=1 {
            for d1 in -1..=1 {
                for d2 in -1..=1 {
                    for d3 in -1..=1 {
                        let key = [
                            coarse[0] + d0,
                            coarse[1] + d1,
                            coarse[2] + d2,
                            coarse[3] + d3,
                        ];
                        let Some(near) = nearby.get(&key) else {
                            continue;
                        };
                        if let Some(&found) = near.iter().find(|&&g| {
                            let (n, o, _, _) = &groups[g];
                            dot(*n, normal) > 0.9999 && (o - offset).abs() < 0.02
                        }) {
                            same = Some(found);
                            break 'search;
                        }
                    }
                }
            }
        }
        match same {
            Some(found) => {
                let group = &mut groups[found];
                group.2 += area;
                group.3.extend(list);
            }
            None => {
                nearby.entry(coarse).or_default().push(groups.len());
                groups.push((normal, offset, area, list));
            }
        }
    }
    let mut faces = Vec::new();
    for (_, _, area, list) in &groups {
        let (area, list) = (*area, list);
        if area < SMALLEST_FACE {
            continue;
        }
        let mut normal = [0.0; 3];
        for &at in list {
            let (each, area) = facing[at as usize];
            normal = add(normal, scale(each, area));
        }
        let normal = unit(normal);
        let first = points[triangles[list[0] as usize][0] as usize];
        let offset = dot(normal, first);
        let frame = Frame::new(scale(normal, offset), normal);
        let in_face: FxHashSet<[u32; 2]> = list
            .iter()
            .flat_map(|&at| {
                let t = triangles[at as usize];
                [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]
            })
            .collect();
        let sides = in_face
            .iter()
            .filter(|&&[a, b]| !in_face.contains(&[b, a]))
            .map(|&[a, b]| [a, b].map(|corner| frame.flat(points[corner as usize])))
            .collect();
        let flat_triangles = list
            .iter()
            .map(|&at| triangles[at as usize].map(|corner| frame.flat(points[corner as usize])))
            .collect();
        faces.push(FlatFace {
            normal,
            offset,
            area,
            frame,
            triangles: flat_triangles,
            sides,
        });
    }
    faces
}

/// A plane with two directions along it, to lay points on it flat.
#[derive(Clone, Copy, Debug)]
struct Frame {
    origin: Point,
    u: Point,
    v: Point,
}

impl Frame {
    fn new(origin: Point, normal: Point) -> Self {
        let [u, v] = basis(normal);
        Self { origin, u, v }
    }

    fn flat(&self, point: Point) -> Flat {
        let d = sub(point, self.origin);
        [dot(d, self.u), dot(d, self.v)]
    }

    fn place(&self, spot: Flat) -> Point {
        add(
            self.origin,
            add(scale(self.u, spot[0]), scale(self.v, spot[1])),
        )
    }
}

/// Where two faces that lie on each other overlap, laid flat in the frame of
/// the first.
struct Shared<'a> {
    a: &'a FlatFace,
    /// The second face's triangles and sides, laid flat in the first's frame.
    b_triangles: Vec<[Flat; 3]>,
    b_sides: Vec<[Flat; 2]>,
}

impl<'a> Shared<'a> {
    fn new(a: &'a FlatFace, b: &FlatFace) -> Self {
        let again = |spot: Flat| a.frame.flat(b.frame.place(spot));
        Self {
            a,
            b_triangles: b.triangles.iter().map(|t| t.map(again)).collect(),
            b_sides: b.sides.iter().map(|s| s.map(again)).collect(),
        }
    }

    /// Spots on a grid over the overlap, with the room round each: how far
    /// it is to the nearest edge of either face.
    fn rooms(&self) -> Vec<(Flat, f64)> {
        let a_index = TriangleIndex::new(&self.a.triangles);
        let b_index = TriangleIndex::new(&self.b_triangles);
        let (low, high) = bounds(self.a.triangles.iter().flatten());
        let size = (high[0] - low[0]).max(high[1] - low[1]);
        if size <= 0.0 {
            return Vec::new();
        }
        let step = size / 60.0;
        let sides: Vec<[Flat; 2]> = self.a.sides.iter().chain(&self.b_sides).copied().collect();
        let side_index = SideIndex::new(&sides, step * 4.0);
        let mut found = Vec::new();
        let mut y = low[1] + step / 2.0;
        while y < high[1] {
            let mut x = low[0] + step / 2.0;
            while x < high[0] {
                let spot = [x, y];
                if a_index.contains(spot) && b_index.contains(spot) {
                    found.push((spot, side_index.nearest(spot, &sides)));
                }
                x += step;
            }
            y += step;
        }
        found
    }

    /// The middle of the overlap, placed in the model, and its area.
    fn middle(&self) -> Option<(Point, f64)> {
        let a_index = TriangleIndex::new(&self.a.triangles);
        let b_index = TriangleIndex::new(&self.b_triangles);
        let (low, high) = bounds(self.a.triangles.iter().flatten());
        let size = (high[0] - low[0]).max(high[1] - low[1]);
        if size <= 0.0 {
            return None;
        }
        let step = size / 80.0;
        let (mut sum, mut count) = ([0.0, 0.0], 0_usize);
        let mut y = low[1] + step / 2.0;
        while y < high[1] {
            let mut x = low[0] + step / 2.0;
            while x < high[0] {
                if a_index.contains([x, y]) && b_index.contains([x, y]) {
                    sum = [sum[0] + x, sum[1] + y];
                    count += 1;
                }
                x += step;
            }
            y += step;
        }
        (count > 0).then(|| {
            let middle = [sum[0] / count as f64, sum[1] / count as f64];
            (self.a.frame.place(middle), count as f64 * step * step)
        })
    }
}

/// Flat triangles sorted into a grid, to find the one a spot is in.
struct TriangleIndex<'a> {
    triangles: &'a [[Flat; 3]],
    low: Flat,
    cell: f64,
    columns: usize,
    cells: Vec<Vec<u32>>,
}

impl<'a> TriangleIndex<'a> {
    fn new(triangles: &'a [[Flat; 3]]) -> Self {
        let (low, high) = bounds(triangles.iter().flatten());
        let size = (high[0] - low[0]).max(high[1] - low[1]).max(1e-9);
        let columns = ((triangles.len() as f64).sqrt().ceil() as usize).clamp(1, 512);
        let cell = size / columns as f64 * 1.0001;
        let mut cells = vec![Vec::new(); columns * columns];
        for (at, triangle) in triangles.iter().enumerate() {
            let (a, b) = bounds(triangle.iter());
            let key = |value: f64, start: f64| (((value - start) / cell) as usize).min(columns - 1);
            for y in key(a[1], low[1])..=key(b[1], low[1]) {
                for x in key(a[0], low[0])..=key(b[0], low[0]) {
                    cells[y * columns + x].push(at as u32);
                }
            }
        }
        Self {
            triangles,
            low,
            cell,
            columns,
            cells,
        }
    }

    fn contains(&self, spot: Flat) -> bool {
        let x = (spot[0] - self.low[0]) / self.cell;
        let y = (spot[1] - self.low[1]) / self.cell;
        if x < 0.0 || y < 0.0 || x >= self.columns as f64 || y >= self.columns as f64 {
            return false;
        }
        self.cells[y as usize * self.columns + x as usize]
            .iter()
            .any(|&at| in_triangle(self.triangles[at as usize], spot))
    }
}

/// Flat sides sorted into a grid, to find the nearest one quickly.
struct SideIndex {
    low: Flat,
    cell: f64,
    cells: FxHashMap<[i64; 2], Vec<u32>>,
}

impl SideIndex {
    fn new(sides: &[[Flat; 2]], cell: f64) -> Self {
        let (low, _) = bounds(sides.iter().flatten());
        let mut cells: FxHashMap<[i64; 2], Vec<u32>> = FxHashMap::default();
        let key = |spot: Flat| {
            [
                ((spot[0] - low[0]) / cell).floor() as i64,
                ((spot[1] - low[1]) / cell).floor() as i64,
            ]
        };
        for (at, side) in sides.iter().enumerate() {
            let (a, b) = (key(side[0]), key(side[1]));
            for y in a[1].min(b[1])..=a[1].max(b[1]) {
                for x in a[0].min(b[0])..=a[0].max(b[0]) {
                    cells.entry([x, y]).or_default().push(at as u32);
                }
            }
        }
        Self { low, cell, cells }
    }

    /// How far the nearest side is, looking in rings of cells until one is
    /// found and no nearer one can be further out.
    fn nearest(&self, spot: Flat, sides: &[[Flat; 2]]) -> f64 {
        let [cx, cy] = [
            ((spot[0] - self.low[0]) / self.cell).floor() as i64,
            ((spot[1] - self.low[1]) / self.cell).floor() as i64,
        ];
        let mut best = f64::MAX;
        for ring in 0..256_i64 {
            if best <= (ring - 1).max(0) as f64 * self.cell {
                break;
            }
            for y in cy - ring..=cy + ring {
                for x in cx - ring..=cx + ring {
                    if (x - cx).abs() != ring && (y - cy).abs() != ring {
                        continue;
                    }
                    for &at in self.cells.get(&[x, y]).into_iter().flatten() {
                        best = best.min(to_side(spot, sides[at as usize]));
                    }
                }
            }
        }
        best
    }
}

/// Cuts holes into a flat face of a part. `plane` is placed in the model and
/// faces out of the face; the holes go the other way, `peg.depth` deep.
pub(crate) fn cut_holes(
    part: &Part,
    plane: Plane,
    spots: &[Point],
    peg: &Peg,
) -> Result<Part, ConnectError> {
    let model_frame = Frame::new(plane.point, plane.normal);
    let outline = peg.outline(peg.clearance);
    let shapes: Vec<Vec<Point>> = spots
        .iter()
        .map(|&spot| {
            let middle = model_frame.flat(spot);
            outline
                .iter()
                .map(|&[x, y]| model_frame.place([middle[0] + x, middle[1] + y]))
                .collect()
        })
        .collect();
    cut_shapes(part, plane, &shapes, peg.depth)
}

/// Cuts holes of any convex shape into a flat face of a part, `depth` deep.
/// Each shape is a loop of points on `plane`, placed in the model. Shapes
/// that overlap are refused.
pub(crate) fn cut_shapes(
    part: &Part,
    plane: Plane,
    shapes: &[Vec<Point>],
    depth: f64,
) -> Result<Part, ConnectError> {
    cut_pockets(part, plane, shapes, depth, true)
}

/// A flat face filled again with holes left out.
struct Opened {
    /// Which of the part's triangles were on the face.
    on_face: Vec<bool>,
    face_triangles: Vec<[u32; 3]>,
    /// The corners of each hole, as positions in the new points.
    hole_rings: Vec<Vec<u32>>,
}

/// Finds the flat face of a part on the plane through `origin` that faces
/// `along`, all in the part's own space, and fills it again with `holes`
/// left out: loops of points in the part's space, at least `wall` from the
/// face's edges. The holes' corners are added to `new_points`, which starts
/// as the part's points.
#[allow(clippy::too_many_arguments)]
fn open_face(
    points: &[Point],
    triangles: &[[u32; 3]],
    new_points: &mut Vec<Point>,
    origin: Point,
    along: Point,
    near: f64,
    holes: &[Vec<Point>],
    wall: f64,
    separate: bool,
) -> Result<Opened, ConnectError> {
    let on_face: Vec<bool> = triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|corner| points[corner as usize]);
            let facing = unit(cross(sub(b, a), sub(c, a)));
            dot(facing, along) > 0.999
                && [a, b, c]
                    .iter()
                    .all(|&p| dot(sub(p, origin), along).abs() <= near)
        })
        .collect();
    if !on_face.contains(&true) {
        return Err(ConnectError::NoFace);
    }
    let frame = Frame::new(origin, along);
    // The outlines of the face, as loops of its points.
    let mut next: FxHashMap<u32, u32> = FxHashMap::default();
    let face_edges: FxHashSet<[u32; 2]> = triangles
        .iter()
        .zip(&on_face)
        .filter(|(_, is_on)| **is_on)
        .flat_map(|(t, _)| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]])
        .collect();
    for &[a, b] in &face_edges {
        if !face_edges.contains(&[b, a]) && next.insert(a, b).is_some() {
            // The face touches itself at a point.
            return Err(ConnectError::NoFace);
        }
    }
    let mut loops: Vec<Vec<u32>> = Vec::new();
    let mut done: FxHashSet<u32> = FxHashSet::default();
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    for start in starts {
        if done.contains(&start) {
            continue;
        }
        let mut ring = Vec::new();
        let mut at = start;
        loop {
            if !done.insert(at) {
                break;
            }
            ring.push(at);
            match next.get(&at) {
                Some(&after) => at = after,
                None => return Err(ConnectError::NoFace),
            }
        }
        if at != start || ring.len() < 3 {
            return Err(ConnectError::NoFace);
        }
        loops.push(ring);
    }
    let outlines: Vec<Vec<Flat>> = loops
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|&c| frame.flat(points[c as usize]))
                .collect()
        })
        .collect();
    let mut sides: Vec<[Flat; 2]> = Vec::new();
    for outline in &outlines {
        for k in 0..outline.len() {
            sides.push([outline[k], outline[(k + 1) % outline.len()]]);
        }
    }
    for hole in holes {
        let flat: Vec<Flat> = hole.iter().map(|&p| frame.flat(p)).collect();
        let is_inside = flat.iter().all(|&spot| inside(&outlines, spot));
        let is_clear = flat.iter().enumerate().all(|(k, &p)| {
            let q = flat[(k + 1) % flat.len()];
            sides
                .iter()
                .all(|&side| to_side(p, side) >= wall && !segments_cross(p, q, side[0], side[1]))
        });
        if !is_inside || !is_clear {
            return Err(ConnectError::NearEdge);
        }
    }
    if !separate {
        let flat: Vec<Vec<Flat>> = holes
            .iter()
            .map(|hole| hole.iter().map(|&p| frame.flat(p)).collect())
            .collect();
        if crate::text::crosses(&flat) {
            return Err(ConnectError::Overlap);
        }
    }
    for (k, hole) in holes.iter().enumerate().filter(|_| separate) {
        let flat: Vec<Flat> = hole.iter().map(|&p| frame.flat(p)).collect();
        for other in &holes[k + 1..] {
            let other: Vec<Flat> = other.iter().map(|&p| frame.flat(p)).collect();
            let touches = (0..flat.len()).any(|i| {
                (0..other.len()).any(|j| {
                    segments_cross(
                        flat[i],
                        flat[(i + 1) % flat.len()],
                        other[j],
                        other[(j + 1) % other.len()],
                    )
                })
            }) || inside(std::slice::from_ref(&flat), other[0])
                || inside(std::slice::from_ref(&other), flat[0]);
            if touches {
                return Err(ConnectError::Overlap);
            }
        }
    }
    // Fill the face again, with the holes left out.
    let mut face = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
    let mut point_of: FxHashMap<usize, u32> = FxHashMap::default();
    let mut add_loop = |ring: &[u32], face: &mut ConstrainedDelaunayTriangulation<Point2<f64>>| {
        let mut handles = Vec::with_capacity(ring.len());
        for &corner in ring {
            let [x, y] = frame.flat(points[corner as usize]);
            let handle = face
                .insert(Point2::new(x, y))
                .map_err(|_| ConnectError::NearEdge)?;
            point_of.entry(handle.index()).or_insert(corner);
            handles.push(handle);
        }
        for k in 0..handles.len() {
            let (a, b) = (handles[k], handles[(k + 1) % handles.len()]);
            if a == b || !face.can_add_constraint(a, b) {
                return Err(ConnectError::NearEdge);
            }
            face.add_constraint(a, b);
        }
        Ok(())
    };
    for ring in &loops {
        add_loop(ring, &mut face)?;
    }
    let mut hole_rings: Vec<Vec<u32>> = Vec::new();
    for hole in holes {
        let first = new_points.len() as u32;
        new_points.extend(hole.iter().copied());
        let ring: Vec<u32> = (first..new_points.len() as u32).collect();
        hole_rings.push(ring);
    }
    let all_points: Vec<Point> = new_points.clone();
    let mut add_hole = |ring: &[u32], face: &mut ConstrainedDelaunayTriangulation<Point2<f64>>| {
        let mut handles = Vec::with_capacity(ring.len());
        for &corner in ring {
            let [x, y] = frame.flat(all_points[corner as usize]);
            let handle = face
                .insert(Point2::new(x, y))
                .map_err(|_| ConnectError::NearEdge)?;
            point_of.entry(handle.index()).or_insert(corner);
            handles.push(handle);
        }
        for k in 0..handles.len() {
            let (a, b) = (handles[k], handles[(k + 1) % handles.len()]);
            if a == b || !face.can_add_constraint(a, b) {
                return Err(ConnectError::NearEdge);
            }
            face.add_constraint(a, b);
        }
        Ok(())
    };
    for ring in &hole_rings {
        add_hole(ring, &mut face)?;
    }
    let mut every_outline = outlines.clone();
    for hole in holes {
        every_outline.push(hole.iter().map(|&p| frame.flat(p)).collect());
    }
    let mut face_triangles: Vec<[u32; 3]> = Vec::new();
    for triangle in face.inner_faces() {
        let handles = triangle.vertices();
        let spots = handles.map(|h| {
            let p = h.position();
            [p.x, p.y]
        });
        let middle = [
            (spots[0][0] + spots[1][0] + spots[2][0]) / 3.0,
            (spots[0][1] + spots[1][1] + spots[2][1]) / 3.0,
        ];
        if !inside(&every_outline, middle) {
            continue;
        }
        let corners = handles.map(|h| point_of[&h.fix().index()]);
        // Anticlockwise when laid flat faces along the plane.
        let turn = (spots[1][0] - spots[0][0]) * (spots[2][1] - spots[0][1])
            - (spots[1][1] - spots[0][1]) * (spots[2][0] - spots[0][0]);
        face_triangles.push(if turn > 0.0 {
            corners
        } else {
            [corners[0], corners[2], corners[1]]
        });
    }
    Ok(Opened {
        on_face,
        face_triangles,
        hole_rings,
    })
}

/// Cuts a pocket into a flat face of a part, `depth` deep: the area inside
/// the outlines by the even-odd rule, so outlines inside others make
/// islands, as in the letter "o". Outlines are loops of points on `plane`,
/// placed in the model. With `separate`, each outline is a hole of its own
/// and may not touch another.
pub(crate) fn cut_pockets(
    part: &Part,
    plane: Plane,
    shapes: &[Vec<Point>],
    depth: f64,
    separate: bool,
) -> Result<Part, ConnectError> {
    let to_model = part.placement;
    let to_part = inverse(&to_model);
    let mesh = &part.mesh;
    let points: Vec<Point> = mesh.points().iter().map(|p| p.map(f64::from)).collect();
    let triangles = mesh.triangles();
    // The plane in the part's own space.
    let origin = apply(&to_part, plane.point);
    let along = unit(transpose_apply(&to_model, plane.normal));
    let scale_of = linear_scale(&to_model);
    let size = part_size(&points);
    let near = 1e-5 * size + 1e-6;
    // The holes, laid flat. Each is made in the model and moved into the
    // part, so a part that is stretched still gets a hole of the right size.
    let wall = THINNEST_WALL / scale_of;
    let holes: Vec<Vec<Point>> = shapes
        .iter()
        .map(|shape| shape.iter().map(|&p| apply(&to_part, p)).collect())
        .collect();
    let mut new_points = points.clone();
    let Opened {
        on_face,
        face_triangles,
        hole_rings,
    } = open_face(
        &points,
        triangles,
        &mut new_points,
        origin,
        along,
        near,
        &holes,
        wall,
        separate,
    )?;
    let frame = Frame::new(origin, along);
    // The walls and floor of each hole.
    // Straight into the face in the model, `depth` deep there, also when the
    // part is stretched more one way than another.
    let down = sub(
        apply(&to_part, sub(plane.point, scale(unit(plane.normal), depth))),
        apply(&to_part, plane.point),
    );
    let mut hole_triangles: Vec<[u32; 3]> = Vec::new();
    // Each outline goes with the pocket on its left, laid flat, so its walls
    // face into the pocket.
    let flat_rings: Vec<Vec<Flat>> = hole_rings
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|&c| frame.flat(new_points[c as usize]))
                .collect()
        })
        .collect();
    let on_left = crate::text::filled_on_left(&flat_rings);
    let mut floor_outlines: Vec<Vec<Flat>> = Vec::new();
    let mut floor_points: Vec<u32> = Vec::new();
    for ((ring, flat), left) in hole_rings.iter().zip(&flat_rings).zip(&on_left) {
        let n = ring.len();
        let ring: Vec<u32> = if flat == left {
            ring.clone()
        } else {
            ring.iter().rev().copied().collect()
        };
        let first = new_points.len() as u32;
        for &corner in &ring {
            new_points.push(add(new_points[corner as usize], down));
            floor_points.push(new_points.len() as u32 - 1);
        }
        for k in 0..n {
            let (top, top_next) = (ring[k], ring[(k + 1) % n]);
            let (bottom, bottom_next) = (first + k as u32, first + ((k + 1) % n) as u32);
            hole_triangles.push([top, top_next, bottom_next]);
            hole_triangles.push([top, bottom_next, bottom]);
        }
        floor_outlines.push(left.clone());
    }
    let floor = crate::text::fill(&floor_outlines).ok_or(ConnectError::Overlap)?;
    for triangle in floor {
        hole_triangles.push(triangle.map(|at| floor_points[at as usize]));
    }
    // A hole may not cross the rest of the part.
    let corners_of = |t: &[u32; 3]| t.map(|c| new_points[c as usize]);
    let (low, high) = bounds3(hole_triangles.iter().map(corners_of));
    let rest_near: Vec<[Point; 3]> = triangles
        .iter()
        .zip(&on_face)
        .filter(|(_, is_on)| !**is_on)
        .map(|(t, _)| corners_of(t))
        .filter(|corners| {
            (0..3).all(|axis| {
                corners.iter().any(|p| p[axis] >= low[axis] - near)
                    && corners.iter().any(|p| p[axis] <= high[axis] + near)
            })
        })
        .collect();
    for hole in &hole_triangles {
        let corners = corners_of(hole);
        if rest_near
            .iter()
            .any(|other| crate::split::triangles_cross(corners, *other).is_some())
        {
            return Err(ConnectError::BreaksThrough);
        }
    }
    // The hole's floor must be inside the part as it was: a ray from it
    // crosses the old surface an odd number of times.
    let old: Vec<[Point; 3]> = triangles.iter().map(corners_of).collect();
    for ring in &hole_rings {
        let floor = add(
            scale(
                ring.iter()
                    .fold([0.0; 3], |sum, &c| add(sum, new_points[c as usize])),
                1.0 / ring.len() as f64,
            ),
            scale(down, 0.999),
        );
        if !is_inside_solid(floor, &old) {
            return Err(ConnectError::BreaksThrough);
        }
    }
    // The new part: the old triangles off the face keep their paint.
    let mut kept: Vec<[u32; 3]> = Vec::with_capacity(triangles.len() + hole_triangles.len());
    let mut paint = part.paint.as_ref().map(|_| Paint::default());
    for (at, triangle) in triangles.iter().enumerate() {
        if on_face[at] {
            continue;
        }
        kept.push(*triangle);
        if let (Some(paint), Some(old)) = (&mut paint, &part.paint) {
            paint.push_spot(old.spot(at));
        }
    }
    for triangle in face_triangles.into_iter().chain(hole_triangles) {
        kept.push(triangle);
        if let Some(paint) = &mut paint {
            paint.push_spot(Spot::Whole(None));
        }
    }
    let points: Vec<[f32; 3]> = new_points.iter().map(|p| p.map(|v| v as f32)).collect();
    let mesh = Mesh::new(points, kept).without_loose_points();
    Ok(Part {
        mesh: Arc::new(mesh),
        paint: paint.filter(|paint| !paint.is_bare()).map(Arc::new),
        ..part.clone()
    })
}

/// Cuts holes all the way through a part: in at a flat face and out at the
/// flat face straight opposite it, which must face the other way. Shapes
/// are loops of points on `plane`, placed in the model.
pub(crate) fn cut_through(
    part: &Part,
    plane: Plane,
    shapes: &[Vec<Point>],
) -> Result<Part, ConnectError> {
    let to_model = part.placement;
    let to_part = inverse(&to_model);
    let mesh = &part.mesh;
    let points: Vec<Point> = mesh.points().iter().map(|p| p.map(f64::from)).collect();
    let triangles = mesh.triangles();
    let origin = apply(&to_part, plane.point);
    let along = unit(transpose_apply(&to_model, plane.normal));
    let wall = THINNEST_WALL / linear_scale(&to_model);
    let size = part_size(&points);
    let near = 1e-5 * size + 1e-6;
    let holes: Vec<Vec<Point>> = shapes
        .iter()
        .map(|shape| shape.iter().map(|&p| apply(&to_part, p)).collect())
        .collect();
    // Straight into the part, in the model, moved into the part.
    let inward = sub(
        apply(&to_part, sub(plane.point, unit(plane.normal))),
        origin,
    );
    let corners_of = |t: &[u32; 3]| t.map(|c| points[c as usize]);
    // How far in the far face is: the nearest surface behind the middle of
    // the first hole that faces the other way.
    let Some(first) = holes.first() else {
        return Err(ConnectError::NearEdge);
    };
    let middle = scale(
        first.iter().fold([0.0; 3], |sum, &p| add(sum, p)),
        1.0 / first.len() as f64,
    );
    let hit = triangles
        .iter()
        .filter_map(|t| {
            let corners = corners_of(t);
            ray_distance(middle, inward, corners)
                .filter(|&far| far > near / dot(inward, inward).sqrt().max(1e-12))
                .map(|far| (far, corners))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((far, [a, b, c])) = hit else {
        return Err(ConnectError::NoFarFace);
    };
    let facing = unit(cross(sub(b, a), sub(c, a)));
    if dot(facing, along) > -0.999 {
        return Err(ConnectError::NoFarFace);
    }
    let through = scale(inward, far);
    let far_origin = add(origin, through);
    let far_holes: Vec<Vec<Point>> = holes
        .iter()
        .map(|hole| hole.iter().map(|&p| add(p, through)).collect())
        .collect();
    let mut new_points = points.clone();
    let top = open_face(
        &points,
        triangles,
        &mut new_points,
        origin,
        along,
        near,
        &holes,
        wall,
        true,
    )?;
    let bottom = open_face(
        &points,
        triangles,
        &mut new_points,
        far_origin,
        scale(along, -1.0),
        near,
        &far_holes,
        wall,
        true,
    )
    .map_err(|error| match error {
        ConnectError::NoFace => ConnectError::NoFarFace,
        other => other,
    })?;
    // Walls from each hole's corners on the near face to the same corners
    // on the far face, facing into the hole.
    let frame = Frame::new(origin, along);
    let mut walls: Vec<[u32; 3]> = Vec::new();
    for (top_ring, bottom_ring) in top.hole_rings.iter().zip(&bottom.hole_rings) {
        let flat: Vec<Flat> = top_ring
            .iter()
            .map(|&c| frame.flat(new_points[c as usize]))
            .collect();
        let anticlockwise = crate::text::area(&flat) > 0.0;
        let n = top_ring.len();
        for k in 0..n {
            let next = (k + 1) % n;
            let (t, tn, b, bn) = (
                top_ring[k],
                top_ring[next],
                bottom_ring[k],
                bottom_ring[next],
            );
            if anticlockwise {
                walls.push([t, tn, bn]);
                walls.push([t, bn, b]);
            } else {
                walls.push([t, bn, tn]);
                walls.push([t, b, bn]);
            }
        }
    }
    // The walls may not cross the rest of the part.
    let all_corners = |t: &[u32; 3]| t.map(|c| new_points[c as usize]);
    let (low, high) = bounds3(walls.iter().map(all_corners));
    let rest_near: Vec<[Point; 3]> = triangles
        .iter()
        .enumerate()
        .filter(|(at, _)| !top.on_face[*at] && !bottom.on_face[*at])
        .map(|(_, t)| corners_of(t))
        .filter(|corners| {
            (0..3).all(|axis| {
                corners.iter().any(|p| p[axis] >= low[axis] - near)
                    && corners.iter().any(|p| p[axis] <= high[axis] + near)
            })
        })
        .collect();
    for wall in &walls {
        let corners = all_corners(wall);
        if rest_near
            .iter()
            .any(|other| crate::split::triangles_cross(corners, *other).is_some())
        {
            return Err(ConnectError::BreaksThrough);
        }
    }
    let mut kept: Vec<[u32; 3]> = Vec::with_capacity(triangles.len() + walls.len());
    let mut paint = part.paint.as_ref().map(|_| Paint::default());
    for (at, triangle) in triangles.iter().enumerate() {
        if top.on_face[at] || bottom.on_face[at] {
            continue;
        }
        kept.push(*triangle);
        if let (Some(paint), Some(old)) = (&mut paint, &part.paint) {
            paint.push_spot(old.spot(at));
        }
    }
    for triangle in top
        .face_triangles
        .into_iter()
        .chain(bottom.face_triangles)
        .chain(walls)
    {
        kept.push(triangle);
        if let Some(paint) = &mut paint {
            paint.push_spot(Spot::Whole(None));
        }
    }
    let points: Vec<[f32; 3]> = new_points.iter().map(|p| p.map(|v| v as f32)).collect();
    let mesh = Mesh::new(points, kept).without_loose_points();
    Ok(Part {
        mesh: Arc::new(mesh),
        paint: paint.filter(|paint| !paint.is_bare()).map(Arc::new),
        ..part.clone()
    })
}

/// True if every spot, on `plane` in the model, is on a face of the part
/// that lies in that plane and faces the same way.
pub(crate) fn spots_on_face(part: &Part, plane: Plane, spots: &[Point]) -> bool {
    let points: Vec<Point> = part
        .mesh
        .points()
        .iter()
        .map(|&point| part.placement.apply(point).map(f64::from))
        .collect();
    let normal = unit(plane.normal);
    let size = part_size(&points);
    let near = 1e-4 * size + 1e-6;
    let frame = Frame::new(plane.point, normal);
    let face: Vec<[Flat; 3]> = part
        .mesh
        .triangles()
        .iter()
        .map(|triangle| triangle.map(|corner| points[corner as usize]))
        .filter(|&[a, b, c]| {
            dot(unit(cross(sub(b, a), sub(c, a))), normal) > 0.999
                && [a, b, c]
                    .iter()
                    .all(|&p| dot(sub(p, plane.point), normal).abs() <= near)
        })
        .map(|corners| corners.map(|p| frame.flat(p)))
        .collect();
    let slack = near.max(1e-9);
    spots.iter().all(|&spot| {
        let p = frame.flat(spot);
        let turn = |o: Flat, q: Flat, r: Flat| {
            (q[0] - o[0]) * (r[1] - o[1]) - (q[1] - o[1]) * (r[0] - o[0])
        };
        face.iter().any(|&[a, b, c]| {
            let way = turn(a, b, c).signum();
            [[a, b], [b, c], [c, a]].iter().all(|&[q, r]| {
                let size = ((r[0] - q[0]).powi(2) + (r[1] - q[1]).powi(2)).sqrt();
                turn(q, r, p) * way >= -slack * size
            })
        })
    })
}

/// True if `spot` is inside a closed surface: a line from it in a slanted
/// direction crosses it an odd number of times.
fn is_inside_solid(spot: Point, surface: &[[Point; 3]]) -> bool {
    let direction = unit([0.5773, 0.5774, 0.5775]);
    let crossings = surface
        .iter()
        .filter(|triangle| ray_hits(spot, direction, **triangle))
        .count();
    crossings % 2 == 1
}

/// How far along a ray it meets a triangle, in lengths of `direction`.
fn ray_distance(start: Point, direction: Point, [a, b, c]: [Point; 3]) -> Option<f64> {
    let (e1, e2) = (sub(b, a), sub(c, a));
    let p = cross(direction, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-14 {
        return None;
    }
    let t0 = sub(start, a);
    let u = dot(t0, p) / det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(t0, e1);
    let v = dot(direction, q) / det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(dot(e2, q) / det)
}

/// Möller and Trumbore's test of a ray against a triangle.
fn ray_hits(start: Point, direction: Point, [a, b, c]: [Point; 3]) -> bool {
    let (e1, e2) = (sub(b, a), sub(c, a));
    let p = cross(direction, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-14 {
        return false;
    }
    let t0 = sub(start, a);
    let u = dot(t0, p) / det;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = cross(t0, e1);
    let v = dot(direction, q) / det;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    dot(e2, q) / det > 0.0
}

/// A peg as a part of its own, standing on its end with its middle at
/// `spot`, ready to print.
pub(crate) fn peg_part(peg: &Peg, spot: [f64; 3], name: String, from: &Part, group: usize) -> Part {
    let outline = peg.outline(0.0);
    let n = outline.len();
    let height = 2.0 * (peg.depth - peg.clearance);
    let mut points: Vec<[f32; 3]> = Vec::with_capacity(2 * n);
    for z in [0.0, height] {
        for &[x, y] in &outline {
            points.push([
                (spot[0] + x) as f32,
                (spot[1] + y) as f32,
                (spot[2] + z) as f32,
            ]);
        }
    }
    let n32 = n as u32;
    let mut triangles = Vec::new();
    for k in 0..n32 {
        let next = (k + 1) % n32;
        triangles.push([k, next, n32 + next]);
        triangles.push([k, n32 + next, n32 + k]);
    }
    for k in 1..n32 - 1 {
        // The bottom faces down and the top up.
        triangles.push([0, k + 1, k]);
        triangles.push([n32, n32 + k, n32 + k + 1]);
    }
    Part {
        name,
        mesh: Arc::new(Mesh::new(points, triangles)),
        placement: Placement::IDENTITY,
        group,
        filament: from.filament,
        paint: None,
    }
}

/// Adds holes on both faces of a joint and the pegs that join them, as new
/// parts beside the model.
pub(crate) fn connect(
    model: &Model,
    parts: [usize; 2],
    plane: Plane,
    spots: &[Point],
    peg: &Peg,
) -> Result<Model, ConnectError> {
    let [Some(first), Some(second)] = parts.map(|index| model.parts.get(index)) else {
        return Err(ConnectError::NoFace);
    };
    if spots.is_empty() {
        return Err(ConnectError::NoFace);
    }
    let turned = Plane {
        point: plane.point,
        normal: scale(plane.normal, -1.0),
    };
    let first = cut_holes(first, plane, spots, peg)?;
    let second = cut_holes(second, turned, spots, peg)?;
    let mut new = model.clone();
    let bounds = model.bounds();
    new.parts[parts[0]] = first;
    new.parts[parts[1]] = second;
    // The pegs stand in a row beside the model, on its floor.
    let (right, front, floor) = bounds.map_or((0.0, 0.0, 0.0), |b| {
        (
            f64::from(b.max[0]),
            f64::from(b.min[1]),
            f64::from(b.min[2]),
        )
    });
    let spacing = 2.0 * peg.reach() + 3.0;
    let count = new
        .parts
        .iter()
        .filter(|p| p.name.starts_with("Peg "))
        .count();
    for k in 0..spots.len() {
        let group = new.groups.len();
        let number = count + k + 1;
        let name = format!("Peg {number}");
        new.groups.push(Some(name.clone()));
        let spot = [
            right + 5.0 + peg.reach() + (k as f64) * spacing,
            front + peg.reach(),
            floor,
        ];
        let part = peg_part(peg, spot, name, &new.parts[parts[0]], group);
        new.parts.push(part);
    }
    Ok(new)
}

/// A plate with a row of holes, from the tightest clearance to the loosest,
/// and one peg, to print and find the clearance that fits a printer. The
/// tight end has a corner cut off.
pub fn clearance_test(peg: &Peg, clearances: &[f64]) -> Model {
    let reach = Peg {
        clearance: clearances.iter().copied().fold(0.0, f64::max),
        ..*peg
    }
    .reach();
    let gap = 2.0 * reach + 2.0 * THINNEST_WALL + 1.0;
    let width = gap * clearances.len().max(1) as f64 + 2.0 * THINNEST_WALL;
    let across = gap + 2.0 * THINNEST_WALL;
    let height = peg.depth + 2.0;
    // A box with one corner at the tight end cut off.
    let corner = across / 4.0;
    let outline: Vec<Flat> = vec![
        [corner, 0.0],
        [width, 0.0],
        [width, across],
        [0.0, across],
        [0.0, corner],
    ];
    let mut part = prism_part(&outline, height, "Clearance test".to_owned());
    let plane = Plane {
        point: [0.0, 0.0, height],
        normal: [0.0, 0.0, 1.0],
    };
    for (k, &clearance) in clearances.iter().enumerate() {
        let spot = [THINNEST_WALL + gap * (k as f64 + 0.5), across / 2.0, height];
        let each = Peg { clearance, ..*peg };
        if let Ok(holed) = cut_holes(&part, plane, &[spot], &each) {
            part = holed;
        }
    }
    let peg_spot = [width + 5.0 + reach, across / 2.0, 0.0];
    let peg = peg_part(peg, peg_spot, "Peg".to_owned(), &part, 1);
    Model {
        parts: vec![part, peg],
        palette: Vec::new(),
        groups: vec![Some("Clearance test".to_owned()), Some("Peg".to_owned())],
        slicer: None,
        printer: None,
        plates: None,
    }
}

/// A part made of an outline that goes anticlockwise, raised to a height.
fn prism_part(outline: &[Flat], height: f64, name: String) -> Part {
    let n = outline.len() as u32;
    let mut points = Vec::new();
    for z in [0.0, height] {
        for &[x, y] in outline {
            points.push([x as f32, y as f32, z as f32]);
        }
    }
    let mut triangles = Vec::new();
    for k in 0..n {
        let next = (k + 1) % n;
        triangles.push([k, next, n + next]);
        triangles.push([k, n + next, n + k]);
    }
    for k in 1..n - 1 {
        triangles.push([0, k + 1, k]);
        triangles.push([n, n + k, n + k + 1]);
    }
    Part {
        name,
        mesh: Arc::new(Mesh::new(points, triangles)),
        placement: Placement::IDENTITY,
        group: 0,
        filament: None,
        paint: None,
    }
}

/// True if `spot` is inside the outlines: a line from it crosses them an
/// odd number of times.
fn inside(outlines: &[Vec<Flat>], spot: Flat) -> bool {
    let mut odd = false;
    for outline in outlines {
        let n = outline.len();
        for k in 0..n {
            let ([x0, y0], [x1, y1]) = (outline[k], outline[(k + 1) % n]);
            if (y0 > spot[1]) != (y1 > spot[1])
                && spot[0] < x0 + (spot[1] - y0) / (y1 - y0) * (x1 - x0)
            {
                odd = !odd;
            }
        }
    }
    odd
}

fn in_triangle([a, b, c]: [Flat; 3], p: Flat) -> bool {
    let side =
        |p: Flat, q: Flat, r: Flat| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let (d1, d2, d3) = (side(a, b, p), side(b, c, p), side(c, a, p));
    let has_negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_negative && has_positive)
}

fn to_side(p: Flat, [a, b]: [Flat; 2]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let length = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if length > 0.0 {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    distance2(p, [a[0] + t * ab[0], a[1] + t * ab[1]])
}

fn segments_cross(p: Flat, q: Flat, r: Flat, s: Flat) -> bool {
    let side =
        |a: Flat, b: Flat, c: Flat| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let (d1, d2) = (side(r, s, p), side(r, s, q));
    let (d3, d4) = (side(p, q, r), side(p, q, s));
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

fn distance2(a: Flat, b: Flat) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn bounds<'a>(spots: impl Iterator<Item = &'a Flat>) -> (Flat, Flat) {
    spots.fold(([f64::MAX; 2], [f64::MIN; 2]), |(low, high), p| {
        (
            [low[0].min(p[0]), low[1].min(p[1])],
            [high[0].max(p[0]), high[1].max(p[1])],
        )
    })
}

fn bounds3(points: impl Iterator<Item = [Point; 3]>) -> (Point, Point) {
    points
        .flatten()
        .fold(([f64::MAX; 3], [f64::MIN; 3]), |(low, high), p| {
            (
                std::array::from_fn(|k| low[k].min(p[k])),
                std::array::from_fn(|k| high[k].max(p[k])),
            )
        })
}

fn part_size(points: &[Point]) -> f64 {
    let (low, high) = points
        .iter()
        .fold(([f64::MAX; 3], [f64::MIN; 3]), |(low, high), p| {
            (
                std::array::from_fn(|k| low[k].min(p[k])),
                std::array::from_fn(|k| high[k].max(p[k])),
            )
        });
    length(sub(high, low)).max(1e-9)
}

/// Two directions along a plane that faces `up`.
fn basis(up: Point) -> [Point; 2] {
    let helper = if up[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let first = unit(cross(helper, up));
    [first, cross(up, first)]
}

fn apply(placement: &Placement, p: Point) -> Point {
    placement
        .0
        .map(|[x, y, z, d]| x * p[0] + y * p[1] + z * p[2] + d)
}

/// The placement's turning and stretching, turned on its side, applied to a
/// direction. It takes the way a surface faces into the part's own space.
fn transpose_apply(placement: &Placement, n: Point) -> Point {
    let m = placement.0;
    std::array::from_fn(|k| m[0][k] * n[0] + m[1][k] * n[1] + m[2][k] * n[2])
}

/// How much the placement stretches lengths, on average.
fn linear_scale(placement: &Placement) -> f64 {
    let m = placement.0;
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    det.abs().cbrt().max(1e-12)
}

/// The placement that undoes another.
fn inverse(placement: &Placement) -> Placement {
    let m = placement.0;
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let det = if det.abs() < 1e-18 { 1e-18 } else { det };
    let c =
        |r1: usize, c1: usize, r2: usize, c2: usize| m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1];
    let inv = [
        [
            c(1, 1, 2, 2) / det,
            -c(0, 1, 2, 2) / det,
            c(0, 1, 1, 2) / det,
        ],
        [
            -c(1, 0, 2, 2) / det,
            c(0, 0, 2, 2) / det,
            -c(0, 0, 1, 2) / det,
        ],
        [
            c(1, 0, 2, 1) / det,
            -c(0, 0, 2, 1) / det,
            c(0, 0, 1, 1) / det,
        ],
    ];
    let t = [m[0][3], m[1][3], m[2][3]];
    Placement(std::array::from_fn(|r| {
        let d = -(inv[r][0] * t[0] + inv[r][1] * t[1] + inv[r][2] * t[2]);
        [inv[r][0], inv[r][1], inv[r][2], d]
    }))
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

fn length(a: Point) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: Point) -> Point {
    let l = length(a);
    if l > 0.0 { scale(a, 1.0 / l) } else { a }
}
