//! Painting with a round brush.

use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::color::{Around, Target, cover_area, edge_area};
use crate::model::{Mesh, Model, Part};
use crate::paint::{Cover, FilamentNumber, Paint, Shape, Spot};
use crate::progress::{Cancelled, Progress, expect_memory};
use crate::tree::{Tree, cross_f64, dot_f64, minus_f64, through};

type Point = [f64; 3];

/// A short stretch of a brush stroke. All positions are in the model, in
/// millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dab {
    /// Where the brush touches the model now.
    pub hit: Hit,
    /// Where the brush comes from. This is the same spot at the start of a
    /// stroke.
    pub from: Point,
    /// Where the person looks from. Only what faces this way is painted.
    pub eye: Point,
    pub radius: f64,
    pub filament: FilamentNumber,
}

/// Where a line first meets a model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub target: Target,
    pub point: Point,
    /// True if the line comes from outside. The back of a surface is seen
    /// through a hole, or if the face is flipped.
    pub is_front: bool,
}

/// What it takes to paint on a model without looking at every triangle.
#[derive(Default)]
pub struct Surfaces {
    /// By the address of each mesh. The mesh is kept too, so an address can't
    /// mean something else by now.
    known: FxHashMap<usize, (Arc<Mesh>, Surface)>,
}

struct Surface {
    tree: Tree,
    around: Around,
}

fn address(mesh: &Arc<Mesh>) -> usize {
    Arc::as_ptr(mesh).addr()
}

/// More than it takes to prepare each triangle.
const BYTES_TO_PREPARE: usize = 250;

/// How finely triangles are divided at the edge of the brush, as a part of its
/// radius, and in millimetres. Finer than a printer can follow is a waste.
const FINEST_SHARE: f64 = 0.1;
const FINEST: [f64; 2] = [0.05, 0.25];

impl Surfaces {
    /// Prepares every mesh of a model. Returns `None` if that was cancelled or
    /// there is not enough memory.
    pub fn new(model: &Model, progress: &Progress) -> Option<Self> {
        let total = model.triangle_count();
        expect_memory(total.saturating_mul(BYTES_TO_PREPARE)).ok()?;
        let mut known = FxHashMap::default();
        let mut done = 0;
        for part in &model.parts {
            let share = |triangles: usize| triangles as f32 / total.max(1) as f32;
            let start = done;
            done += part.mesh.triangles().len();
            let address = address(&part.mesh);
            if known.contains_key(&address) {
                continue;
            }
            let progress = progress.part(share(start), share(done));
            let surface = Surface::new(&part.mesh, &progress).ok()?;
            known.insert(address, (Arc::clone(&part.mesh), surface));
        }
        Some(Self { known })
    }

    /// True if every mesh of a model is prepared.
    pub fn is_for(&self, model: &Model) -> bool {
        let mut parts = model.parts.iter();
        parts.all(|part| self.known.contains_key(&address(&part.mesh)))
    }

    fn of(&self, part: &Part) -> Option<&Surface> {
        let (_, surface) = self.known.get(&address(&part.mesh))?;
        Some(surface)
    }

    /// Finds what a straight line from `start` hits first, as
    /// [`Model::first_hit`] does, but fast enough to follow the mouse.
    pub fn first_hit(
        &self,
        model: &Model,
        start: Point,
        direction: Point,
        visible: &[bool],
    ) -> Option<Hit> {
        let mut nearest = f64::INFINITY;
        let mut target = None;
        for (index, part) in model.parts.iter().enumerate() {
            if visible.get(index) == Some(&false) {
                continue;
            }
            let Some((start, direction)) = part.placement.inverse_line(start, direction) else {
                continue;
            };
            let hit = self.of(part)?.tree.first_hit(start, direction, nearest);
            if let Some((triangle, distance, along)) = hit {
                nearest = distance;
                target = Some(Target {
                    part: index,
                    triangle: triangle as usize,
                    along: along.map(|value| value as f32),
                });
            }
        }
        let target = target?;
        let part = &model.parts[target.part];
        let corners = part.mesh.triangles()[target.triangle].map(|corner| {
            let point = part.mesh.points()[corner as usize];
            part.placement.apply(point).map(f64::from)
        });
        Some(Hit {
            target,
            is_front: (dot_f64(up(&corners), direction) <= 0.0) != part.placement.is_mirrored(),
            point: std::array::from_fn(|axis| start[axis] + direction[axis] * nearest),
        })
    }

    /// Finds the area that an edge fill from a spot would give, as
    /// [`crate::FillArea::Edges`] does. Each triangle of the part is marked.
    /// Returns `None` if the part is not prepared.
    pub fn edge_area(&self, model: &Model, target: Target, degrees: u8) -> Option<Vec<bool>> {
        let part = model.parts.get(target.part)?;
        let surface = self.of(part)?;
        let progress = Progress::default();
        edge_area(part, target.triangle, degrees, &surface.around, &progress).ok()
    }

    /// Paints what the brush touches. Starting from the hit, that is all of
    /// the surface that is connected inside the brush and faces the person.
    /// Returns false if nothing changed.
    ///
    /// A color is always on the front of a surface. So nothing is painted if
    /// the hit is on the back, because the person can't see where it goes.
    pub fn paint(&self, model: &mut Model, dab: &Dab) -> bool {
        if !dab.hit.is_front {
            return false;
        }
        let part = &mut model.parts[dab.hit.target.part];
        let Some(surface) = self.of(part) else {
            return false;
        };
        let mesh = Arc::clone(&part.mesh);
        let placement = part.placement;
        let placed = |triangle: usize| {
            let corners = mesh.triangles()[triangle];
            corners.map(|corner| {
                placement
                    .apply(mesh.points()[corner as usize])
                    .map(f64::from)
            })
        };
        let brush = Brush {
            from: dab.from,
            to: dab.hit.point,
            radius: dab.radius,
        };
        let finest = (dab.radius * FINEST_SHARE).clamp(FINEST[0], FINEST[1]);
        let facing = |corners: &[Point; 3]| dot_f64(up(corners), minus_f64(dab.eye, corners[0]));
        let first = dab.hit.target.triangle;
        let side = facing(&placed(first));

        let own = part.filament;
        let mut is_changed = false;
        // One bit for each triangle. A wide brush can touch many thousands, so
        // this has to be fast.
        let mut seen = vec![0_u64; mesh.triangles().len().div_ceil(64)];
        let mut is_new = |triangle: usize| {
            let (group, bit) = (&mut seen[triangle / 64], 1 << (triangle % 64));
            let is_new = *group & bit == 0;
            *group |= bit;
            is_new
        };
        is_new(first);
        let mut waiting = vec![first];
        while let Some(triangle) = waiting.pop() {
            let corners = placed(triangle);
            if facing(&corners) * side < 0.0 {
                continue;
            }
            let cover = brush.cover(&corners);
            if cover == Cover::Nothing {
                continue;
            }
            let bare = Spot::Whole(None);
            let spot = part
                .paint
                .as_ref()
                .map_or(bare, |paint| paint.spot(triangle));
            let new = spot.paint_with(corners, cover, &brush, dab.filament, own, finest);
            if let Some(spot) = new {
                let count = mesh.triangles().len();
                let paint = part
                    .paint
                    .get_or_insert_with(|| Arc::new(Paint::bare(count)));
                Arc::make_mut(paint).set(triangle, spot);
                is_changed = true;
            }
            let corners = mesh.triangles()[triangle];
            for side in 0..3 {
                let ends = [corners[side], corners[(side + 1) % 3]];
                for (other, ..) in surface.around.across(&mesh, triangle, ends) {
                    if is_new(other) {
                        waiting.push(other);
                    }
                }
            }
        }
        is_changed
    }
}

impl Surface {
    fn new(mesh: &Mesh, progress: &Progress) -> Result<Self, Cancelled> {
        let corners = mesh.triangles().iter();
        let corners = corners.map(|corners| corners.map(|at| mesh.points()[at as usize]));
        Ok(Self {
            tree: Tree::new(&corners.collect::<Vec<_>>(), progress)?,
            around: Around::new(mesh),
        })
    }
}

/// Gives an area of a part one filament, as whole triangles. The area marks
/// each triangle of the part, as [`Surfaces::edge_area`] gives it.
pub fn fill_area(model: &Model, part: usize, area: &[bool], filament: FilamentNumber) -> Model {
    let mut model = model.clone();
    if let Some(part) = model.parts.get_mut(part)
        && area.len() == part.mesh.triangles().len()
    {
        cover_area(part, area, filament);
    }
    model
}

/// Paints a whole stroke at once.
pub(crate) fn stroke(
    model: &Model,
    dabs: &[Dab],
    progress: &Progress,
) -> Result<Option<Model>, Cancelled> {
    let Some(surfaces) = Surfaces::new(model, progress) else {
        progress.at(0, 1)?;
        return Ok(None);
    };
    let mut model = model.clone();
    for dab in dabs {
        surfaces.paint(&mut model, dab);
    }
    Ok(Some(model))
}

/// The way that a triangle faces, if it is not mirrored.
fn up([a, b, c]: &[Point; 3]) -> Point {
    cross_f64(minus_f64(*b, *a), minus_f64(*c, *a))
}

/// The space that a round brush goes through between two spots: a rod with
/// round ends.
struct Brush {
    from: Point,
    to: Point,
    radius: f64,
}

impl Shape for Brush {
    fn cover(&self, corners: &[Point; 3]) -> Cover {
        // The space has no dents, so everything between spots inside it is
        // inside too.
        if corners.iter().all(|&corner| self.has(corner)) {
            return Cover::All;
        }
        let reach = self.radius * self.radius;
        let way = minus_f64(self.to, self.from);
        let is_near = to_triangle(self.from, corners) <= reach
            || to_triangle(self.to, corners) <= reach
            || (0..3).any(|side| {
                let ends = [corners[side], corners[(side + 1) % 3]];
                between([self.from, self.to], ends) <= reach
            })
            || through(*corners, self.from, way).is_some_and(|(distance, _)| distance <= 1.0);
        if is_near {
            Cover::Partly
        } else {
            Cover::Nothing
        }
    }

    fn has(&self, spot: Point) -> bool {
        to_line(spot, [self.from, self.to]) <= self.radius * self.radius
    }
}

/// The square of the distance from a spot to a line between two others.
fn to_line(spot: Point, [a, b]: [Point; 2]) -> f64 {
    let way = minus_f64(b, a);
    let length = dot_f64(way, way);
    let share = if length > 0.0 {
        (dot_f64(minus_f64(spot, a), way) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let rest: Point = std::array::from_fn(|axis| a[axis] + way[axis] * share - spot[axis]);
    dot_f64(rest, rest)
}

/// The square of the distance from a spot to a triangle.
fn to_triangle(spot: Point, &[a, b, c]: &[Point; 3]) -> f64 {
    let (ab, ac) = (minus_f64(b, a), minus_f64(c, a));
    let up = cross_f64(ab, ac);
    let size = dot_f64(up, up);
    let from = minus_f64(spot, a);
    if size > 0.0 {
        let along = dot_f64(cross_f64(from, ac), up);
        let beside = dot_f64(cross_f64(ab, from), up);
        if along >= 0.0 && beside >= 0.0 && along + beside <= size {
            let height = dot_f64(from, up);
            return height * height / size;
        }
    }
    let sides = [[a, b], [b, c], [c, a]].map(|side| to_line(spot, side));
    sides.into_iter().fold(f64::INFINITY, f64::min)
}

/// The square of the distance between two lines. See Ericson, "Real-Time
/// Collision Detection", section 5.1.9.
fn between(one: [Point; 2], other: [Point; 2]) -> f64 {
    // It is at an end of one of them, unless they cross at a distance.
    let ends = [
        to_line(one[0], other),
        to_line(one[1], other),
        to_line(other[0], one),
        to_line(other[1], one),
    ];
    let least = ends.into_iter().fold(f64::INFINITY, f64::min);
    let (u, v) = (minus_f64(one[1], one[0]), minus_f64(other[1], other[0]));
    let from = minus_f64(one[0], other[0]);
    let (a, b, c) = (dot_f64(u, u), dot_f64(u, v), dot_f64(v, v));
    let (d, e) = (dot_f64(u, from), dot_f64(v, from));
    let size = a * c - b * b;
    if size <= 0.0 {
        return least;
    }
    let (s, t) = ((b * e - c * d) / size, (a * e - b * d) / size);
    if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
        return least;
    }
    let rest: Point = std::array::from_fn(|axis| from[axis] + u[axis] * s - v[axis] * t);
    least.min(dot_f64(rest, rest))
}
