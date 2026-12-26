//! Makes a mesh with fewer triangles that looks almost the same.
//!
//! Again and again, it takes the edge that matters least, and pulls its two
//! ends together into one point. Every point remembers the flat surfaces that
//! it used to be on, and what matters is how far it would get away from those.
//! See Garland and Heckbert, "Surface Simplification Using Quadric Error
//! Metrics".

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use rustc_hash::FxHashMap;

use crate::check::{NARROW, NONE, Surface, cross, dot, minus};
use crate::model::{Mesh, Placement};
use crate::paint::Paint;
use crate::parallel::batches_in_parallel;
use crate::progress::{Cancelled, Progress};
use crate::tree::{self, Tree, nearest_on};

type Point = [f64; 3];

/// How much more a line between colors matters than the surface.
const LINE: f64 = 10.0;
/// How much it matters to stay close to where the points were. It is just
/// enough to spread them out evenly in flat areas.
const SPREAD: f64 = 1e-6;
/// A triangle may not turn further than the angle with this cosine.
const TURN: f64 = 0.2;
/// The height of a triangle must be more than its longest side times this.
const THIN: f64 = 1e-3;
/// For points that have to stay where they are.
const FIXED: u8 = u8::MAX;
/// Aim for a bit less than the largest allowed change. While simplifying, only
/// some spots are measured, and others can end up a little further away.
const CAUTION: f64 = 0.6;
/// How often to try again if the surface moved too far after all.
const TRIES: usize = 4;

/// When to stop.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Goal {
    /// At this number of triangles.
    Triangles(usize),
    /// When any other step would move the surface further than this, in
    /// millimetres.
    Change(f64),
}

/// A simpler mesh, and how far its surface is from the old one.
pub(crate) struct Simpler {
    pub mesh: Mesh,
    pub paint: Option<Paint>,
    /// The largest distance, in millimetres.
    pub moved: f64,
}

/// Returns `None` if there is nothing to leave out.
pub(crate) fn simplify(
    mesh: &Mesh,
    paint: Option<&Paint>,
    placement: &Placement,
    goal: Goal,
    progress: &Progress,
) -> Result<Option<Simpler>, Cancelled> {
    let Some(frame) = Frame::new(mesh, placement) else {
        return Ok(None);
    };
    let start = Work::new(mesh, paint, &frame, &progress.part(0.0, 0.15))?;
    let mut goal = goal;
    if let Goal::Change(change) = &mut goal {
        *change *= CAUTION;
    }
    let limit = match goal {
        Goal::Triangles(_) => f64::INFINITY,
        Goal::Change(change) => change / CAUTION,
    };
    for attempt in 0..TRIES {
        // Nearly always, the first try is good.
        let share = |part: f32| 0.15 + 0.85 * (attempt as f32 + part) / (attempt as f32 + 1.0);
        let mut work = start.clone();
        work.run(paint, goal, &progress.part(share(0.0), share(0.7)))?;
        if work.count == start.count {
            return Ok(None);
        }
        let moved = work.measure(&start, paint, &progress.part(share(0.7), share(1.0)))?;
        if moved <= limit {
            return Ok(Some(work.finish(mesh, paint, &frame, moved)));
        }
        if let Goal::Change(change) = &mut goal {
            *change *= (limit / moved * 0.9).min(0.9);
        }
    }
    Ok(None)
}

/// How a mesh sits in the model. Distances only make sense there, because a
/// part can be stretched.
struct Frame {
    center: Point,
    to_model: [Point; 3],
    to_mesh: [Point; 3],
}

impl Frame {
    /// Returns `None` if the mesh is empty or pressed flat.
    fn new(mesh: &Mesh, placement: &Placement) -> Option<Self> {
        let to_model = placement.0.map(|[x, y, z, _]| [x, y, z]);
        let [a, b, c] = to_model;
        let volume = dot(a, cross(b, c));
        let columns = [cross(b, c), cross(c, a), cross(a, b)];
        let to_mesh = [0, 1, 2].map(|row| columns.map(|column| column[row] / volume));
        let is_usable = to_mesh.as_flattened().iter().all(|value| value.is_finite());
        is_usable.then_some(Self {
            center: mesh.bounds()?.center().map(f64::from),
            to_model,
            to_mesh,
        })
    }

    fn enter(&self, point: [f32; 3]) -> Point {
        let point = minus(point.map(f64::from), self.center);
        self.to_model.map(|row| dot(row, point))
    }

    fn leave(&self, point: Point) -> [f32; 3] {
        let point = self.to_mesh.map(|row| dot(row, point));
        std::array::from_fn(|axis| (point[axis] + self.center[axis]) as f32)
    }
}

/// Adds up the squares of the distances to many planes. For any point, that
/// takes only these ten numbers.
#[derive(Clone, Copy, Default)]
struct Distances {
    square: [f64; 6],
    line: Point,
    rest: f64,
}

impl Distances {
    /// To the plane through a point that faces a direction with length one.
    fn to_plane(facing: Point, point: Point, weight: f64) -> Self {
        let [x, y, z] = facing;
        let away = -dot(facing, point);
        Self {
            square: [x * x, x * y, x * z, y * y, y * z, z * z].map(|value| value * weight),
            line: facing.map(|value| value * away * weight),
            rest: away * away * weight,
        }
    }

    fn to_point(point: Point, weight: f64) -> Self {
        Self {
            square: [weight, 0.0, 0.0, weight, 0.0, weight],
            line: point.map(|value| -value * weight),
            rest: dot(point, point) * weight,
        }
    }

    fn plus(mut self, other: &Self) -> Self {
        for (value, more) in self.square.iter_mut().zip(other.square) {
            *value += more;
        }
        for (value, more) in self.line.iter_mut().zip(other.line) {
            *value += more;
        }
        self.rest += other.rest;
        self
    }

    fn at(&self, point: Point) -> f64 {
        let [xx, xy, xz, yy, yz, zz] = self.square;
        let [x, y, z] = point;
        let square =
            xx * x * x + yy * y * y + zz * z * z + 2.0 * (xy * x * y + xz * x * z + yz * y * z);
        // Rounding can make it a bit less than nothing.
        (square + 2.0 * dot(self.line, point) + self.rest).max(0.0)
    }

    /// The point where the total is lowest.
    fn lowest(&self) -> Option<Point> {
        let [xx, xy, xz, yy, yz, zz] = self.square;
        let (a, b, c) = ([xx, xy, xz], [xy, yy, yz], [xz, yz, zz]);
        let (bc, ca, ab) = (cross(b, c), cross(c, a), cross(a, b));
        let volume = dot(a, bc);
        let goal = self.line.map(|value| -value);
        let point: Point = std::array::from_fn(|axis| {
            (goal[0] * bc[axis] + goal[1] * ca[axis] + goal[2] * ab[axis]) / volume
        });
        point.iter().all(|value| value.is_finite()).then_some(point)
    }
}

/// An edge that could go, with the least important first in a heap.
#[derive(Clone, Copy)]
struct Candidate {
    cost: f32,
    ends: [u32; 2],
    /// It is out of date if its ends have changed since.
    version: u32,
}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        let order = other.cost.total_cmp(&self.cost);
        order.then_with(|| other.ends.cmp(&self.ends))
    }
}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Candidate {}

/// Pulling two points together.
struct Step {
    cost: f64,
    stays: u32,
    goes: u32,
    to: Point,
}

/// A mesh that is being simplified.
#[derive(Clone)]
struct Work {
    points: Vec<Point>,
    triangles: Vec<[u32; 3]>,
    is_there: Vec<bool>,
    /// How many triangles are there.
    count: usize,
    distances: Vec<Distances>,
    /// How many lines meet at each point. A line is where two colors meet, or
    /// where the surface ends.
    lines: Vec<u8>,
    version: Vec<u32>,
    /// The corners at each point are a chain: `first`, then `next` of that,
    /// and so on until `last`. A corner is a position in the flat list of
    /// triangles.
    first: Vec<u32>,
    last: Vec<u32>,
    next: Vec<u32>,
}

/// Where the points of the old mesh are now.
struct Trail<'a> {
    old: &'a [Point],
    /// The old surface.
    surface: &'a Tree,
    /// How far each triangle is from the old surface, or less.
    away: Vec<f32>,
    limit: f64,
    has_moved: Vec<bool>,
    /// For each triangle, the first of the old points on it. The others follow
    /// in `next`.
    first: Vec<u32>,
    next: Vec<u32>,
    /// The old points on each line.
    on_line: FxHashMap<[u32; 2], Vec<u32>>,
}

/// Lists that are used again for every step.
#[derive(Default)]
struct Lists {
    stays: Vec<u32>,
    goes: Vec<u32>,
    around_stays: Vec<u32>,
    around_goes: Vec<u32>,
    old: Vec<u32>,
    places: Vec<u32>,
    /// The triangles around a step, before and after it.
    now: Vec<(f32, [[f32; 3]; 3])>,
    new: Vec<(u32, [[f32; 3]; 3])>,
    away: Vec<f32>,
}

fn edge(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

fn length(way: Point) -> f64 {
    dot(way, way).sqrt()
}

fn short(point: Point) -> [f32; 3] {
    point.map(|value| value as f32)
}

impl Work {
    fn new(
        mesh: &Mesh,
        paint: Option<&Paint>,
        frame: &Frame,
        progress: &Progress,
    ) -> Result<Self, Cancelled> {
        // Points in the same place must stay together.
        let mut surface = Surface::new(mesh);
        let (mut joints, mut open, mut shared) = surface.join(&progress.part(0.0, 0.4))?;
        if surface.close_narrow_gaps(&open, NARROW, progress)? {
            (joints, open, shared) = surface.join(&progress.part(0.4, 0.6))?;
        }
        let points: Vec<Point> = mesh.points().iter().map(|&p| frame.enter(p)).collect();
        let count = points.len();
        let mut work = Self {
            is_there: (0..surface.triangles.len() as u32)
                .map(|triangle| !surface.is_collapsed(triangle))
                .collect(),
            triangles: surface.triangles,
            count: 0,
            distances: vec![Distances::default(); count],
            lines: vec![0; count],
            version: vec![0; count],
            first: vec![NONE; count],
            last: vec![NONE; count],
            next: vec![NONE; mesh.triangles().len() * 3],
            points,
        };
        work.count = work.is_there.iter().filter(|&&is_there| is_there).count();

        let progress = progress.part(0.6, 1.0);
        for triangle in 0..work.triangles.len() {
            progress.step(triangle, work.triangles.len())?;
            if !work.is_there[triangle] {
                continue;
            }
            let corners = work.triangles[triangle];
            let [a, b, c] = corners.map(|corner| work.points[corner as usize]);
            let across = cross(minus(b, a), minus(c, a));
            let size = length(across);
            let plane = if size > 0.0 {
                let facing = across.map(|value| value / size);
                Distances::to_plane(facing, a, size / 2.0)
            } else {
                Distances::default()
            };
            for (at, corner) in corners.into_iter().enumerate() {
                let side = (triangle * 3 + at) as u32;
                let corner = corner as usize;
                if work.first[corner] == NONE {
                    work.first[corner] = side;
                } else {
                    work.next[work.last[corner] as usize] = side;
                }
                work.last[corner] = side;
                let near = Distances::to_point(work.points[corner], size * SPREAD);
                work.distances[corner] = work.distances[corner].plus(&plane).plus(&near);

                let other = joints[side as usize];
                let color = |triangle| paint.map(|paint| paint.whole()[triangle]);
                if other != NONE && color(triangle) == color(other as usize / 3) {
                    continue;
                }
                // Where the surface ends, only this side knows. Where colors
                // meet, both sides do.
                let ends = [corner, corners[(at + 1) % 3] as usize];
                let is_counted = other == NONE || side < other;
                let way = minus(work.points[ends[1]], work.points[ends[0]]);
                let wall = cross(way, across);
                let wall_size = length(wall);
                for end in ends {
                    if is_counted {
                        work.lines[end] = work.lines[end].saturating_add(1);
                    }
                    if wall_size > 0.0 {
                        let facing = wall.map(|value| value / wall_size);
                        let wall =
                            Distances::to_plane(facing, work.points[ends[0]], dot(way, way) * LINE);
                        work.distances[end] = work.distances[end].plus(&wall);
                    }
                }
            }
            // Its paint only fits this exact triangle.
            if paint.is_some_and(|paint| paint.is_divided(triangle)) {
                for corner in corners {
                    work.lines[corner as usize] = FIXED;
                }
            }
        }
        for end in shared.iter().flat_map(|edge| edge.ends) {
            work.lines[end as usize] = FIXED;
        }
        drop(open);
        Ok(work)
    }

    fn run(
        &mut self,
        paint: Option<&Paint>,
        goal: Goal,
        progress: &Progress,
    ) -> Result<(), Cancelled> {
        let (wanted, limit) = match goal {
            Goal::Triangles(wanted) => (wanted, None),
            Goal::Change(limit) => (0, Some(limit)),
        };
        let old = limit.map(|limit| {
            let surface = Tree::new(&self.placed(), &progress.part(0.0, 0.1))?;
            Ok((self.points.clone(), surface, limit))
        });
        let old = old.transpose()?;
        let mut trail = old.as_ref().map(|(points, surface, limit)| Trail {
            old: points,
            surface,
            away: vec![0.0; self.triangles.len()],
            limit: *limit,
            has_moved: vec![false; points.len()],
            first: vec![NONE; self.triangles.len()],
            next: vec![NONE; points.len()],
            on_line: FxHashMap::default(),
        });
        let mut lists = Lists::default();
        let first_count = self.count;
        // An edge that can't go at first may be able to later.
        for round in 0..4 {
            let before = self.count;
            let mut waiting = self.candidates();
            // Every step puts some more in, so this is a guess.
            let total = waiting.len() * 3;
            let progress = progress.part(round as f32 / (round + 1) as f32, 1.0);
            let mut done = 0;
            while self.count > wanted {
                let Some(next) = waiting.pop() else {
                    break;
                };
                if done % 4096 == 0 {
                    match goal {
                        Goal::Triangles(_) => {
                            progress.at(first_count - self.count, first_count - wanted)?;
                        }
                        Goal::Change(_) => progress.at(done, total)?,
                    }
                }
                done += 1;
                let [a, b] = next.ends;
                let version = self.version[a as usize].wrapping_add(self.version[b as usize]);
                if version != next.version
                    || self.first[a as usize] == NONE
                    || self.first[b as usize] == NONE
                {
                    continue;
                }
                let Some(step) = self.step(a, b) else {
                    continue;
                };
                if self.take(&step, paint, trail.as_mut(), &mut lists) {
                    for &other in &lists.places {
                        waiting.extend(self.candidate(step.stays, other));
                    }
                }
            }
            if self.count <= wanted || (before - self.count) * 50 < before {
                break;
            }
        }
        Ok(())
    }

    fn candidates(&self) -> BinaryHeap<Candidate> {
        let mut edges = Vec::with_capacity(self.count * 3 / 2);
        for (triangle, &[a, b, c]) in self.triangles.iter().enumerate() {
            if !self.is_there[triangle] {
                continue;
            }
            for (from, to) in [(a, b), (b, c), (c, a)] {
                // The other triangle has it the other way round. If there is
                // none, both ends are on a line.
                let is_on_line = |end: u32| self.lines[end as usize] > 0;
                if from < to || is_on_line(from) && is_on_line(to) {
                    edges.extend(self.candidate(from, to));
                }
            }
        }
        edges.into()
    }

    fn candidate(&self, a: u32, b: u32) -> Option<Candidate> {
        let step = self.step(a, b)?;
        Some(Candidate {
            cost: step.cost as f32,
            ends: edge(a, b),
            version: self.version[a as usize].wrapping_add(self.version[b as usize]),
        })
    }

    /// The best way to pull two points together. Points on lines stay on
    /// their line, and points where lines meet stay where they are.
    fn step(&self, a: u32, b: u32) -> Option<Step> {
        let [on_a, on_b] = [a, b].map(|end| self.lines[end as usize]);
        let [at_a, at_b] = [a, b].map(|end| self.points[end as usize]);
        let both = self.distances[a as usize].plus(&self.distances[b as usize]);
        let keep_a = Step {
            cost: both.at(at_a),
            stays: a,
            goes: b,
            to: at_a,
        };
        let keep_b = Step {
            cost: both.at(at_b),
            stays: b,
            goes: a,
            to: at_b,
        };
        let better = |one: Step, other: Step| {
            if one.cost <= other.cost { one } else { other }
        };
        match (on_a, on_b) {
            (0, 0) => {
                let ends = better(keep_a, keep_b);
                // Without a clear answer, it can be very far away.
                let far = 2.0 * length(minus(at_a, at_b));
                let lowest = both.lowest();
                let lowest = lowest.filter(|&to| length(minus(to, ends.to)) <= far);
                Some(match lowest {
                    Some(to) => better(
                        Step {
                            cost: both.at(to),
                            stays: a,
                            goes: b,
                            to,
                        },
                        ends,
                    ),
                    None => ends,
                })
            }
            (_, 0) => Some(keep_a),
            (0, _) => Some(keep_b),
            (2, 2) => Some(better(keep_a, keep_b)),
            (_, 2) => Some(keep_a),
            (2, _) => Some(keep_b),
            _ => None,
        }
    }

    /// Lists the corners at a point, and forgets the ones that are gone.
    fn corners_at(&mut self, point: u32, list: &mut Vec<u32>) {
        list.clear();
        let mut corner = self.first[point as usize];
        while corner != NONE {
            if self.is_there[corner as usize / 3] {
                match list.last() {
                    Some(&before) => self.next[before as usize] = corner,
                    None => self.first[point as usize] = corner,
                }
                list.push(corner);
            }
            corner = self.next[corner as usize];
        }
        if let Some(&last) = list.last() {
            self.next[last as usize] = NONE;
            self.last[point as usize] = last;
        }
    }

    /// The other two corners of a triangle, in order.
    fn others(&self, corner: u32) -> [u32; 2] {
        let triangle = self.triangles[corner as usize / 3];
        let at = corner as usize % 3;
        [triangle[(at + 1) % 3], triangle[(at + 2) % 3]]
    }

    fn around(&self, corners: &[u32], list: &mut Vec<u32>) {
        list.clear();
        list.extend(corners.iter().flat_map(|&corner| self.others(corner)));
        list.sort_unstable();
        list.dedup();
    }

    /// True if two colors meet at the edge from a point to another one, or the
    /// surface ends there.
    fn is_line(&self, corners: &[u32], to: u32, paint: Option<&Paint>) -> bool {
        let mut colors = corners
            .iter()
            .filter(|&&corner| self.others(corner).contains(&to))
            .map(|&corner| paint.map(|paint| paint.whole()[corner as usize / 3]));
        let first = colors.next();
        colors.next() != first
    }

    /// Takes a step, unless it would damage the surface or move it too far.
    /// Then this returns false, and nothing changes. Afterward,
    /// `lists.places` has the points around the one that stays.
    fn take(
        &mut self,
        step: &Step,
        paint: Option<&Paint>,
        trail: Option<&mut Trail<'_>>,
        lists: &mut Lists,
    ) -> bool {
        let &Step {
            stays, goes, to, ..
        } = step;
        self.corners_at(stays, &mut lists.stays);
        self.corners_at(goes, &mut lists.goes);
        self.around(&lists.stays, &mut lists.around_stays);
        self.around(&lists.goes, &mut lists.around_goes);

        // The triangles between the two points disappear. If the points have
        // more in common than those, the surface would touch itself.
        let between = |corner: &u32, other: u32| self.others(*corner).contains(&other);
        let gone = lists.goes.iter().filter(|corner| between(corner, stays));
        let gone_count = gone.clone().count();
        let in_common = lists.around_goes.iter();
        let in_common = in_common.filter(|point| lists.around_stays.binary_search(point).is_ok());
        if gone_count == 0 || gone_count > 2 || in_common.count() != gone_count {
            return false;
        }
        for one in lists.goes.iter().filter(|corner| !between(corner, stays)) {
            let [a, b] = self.others(*one);
            let is_double = |corner: &&u32| {
                let others = self.others(**corner);
                others == [a, b] || others == [b, a]
            };
            if lists.stays.iter().any(|corner| is_double(&corner)) {
                return false;
            }
        }

        let has_lines = |point: u32| self.lines[point as usize] > 0;
        let along_line = has_lines(stays) && has_lines(goes);
        if along_line {
            if !self.is_line(&lists.goes, stays, paint) {
                return false;
            }
            // The last triangle of a color must stay.
            for corner in gone {
                let others = self.others(*corner);
                let third = if others[0] == stays {
                    others[1]
                } else {
                    others[0]
                };
                if self.is_line(&lists.goes, third, paint)
                    && self.is_line(&lists.stays, third, paint)
                {
                    return false;
                }
            }
        }

        for (corners, other) in [(&lists.stays, goes), (&lists.goes, stays)] {
            for corner in corners.iter().filter(|corner| !between(corner, other)) {
                let from = self.triangles[*corner as usize / 3][*corner as usize % 3];
                let from = self.points[from as usize];
                let [b, c] = self
                    .others(*corner)
                    .map(|point| self.points[point as usize]);
                let side = minus(c, b);
                let before = cross(minus(b, from), side);
                let after = cross(minus(b, to), side);
                let [size_before, size_after] = [length(before), length(after)];
                if size_before > 0.0 && dot(before, after) <= TURN * size_before * size_after {
                    return false;
                }
                let longest = |from: Point| {
                    let (b, c) = (minus(b, from), minus(c, from));
                    dot(side, side).max(dot(b, b)).max(dot(c, c))
                };
                if size_after < THIN * longest(to) && size_before >= THIN * longest(from) {
                    return false;
                }
            }
        }

        if let Some(trail) = trail
            && !self.follow(step, along_line, paint, trail, lists)
        {
            return false;
        }

        for &corner in &lists.goes {
            let triangle = corner as usize / 3;
            if self.triangles[triangle].contains(&stays) {
                self.is_there[triangle] = false;
                self.count -= 1;
            } else {
                self.triangles[triangle][corner as usize % 3] = stays;
            }
        }
        // Both have at least one corner, or they would not be joined.
        self.next[self.last[stays as usize] as usize] = self.first[goes as usize];
        self.last[stays as usize] = self.last[goes as usize];
        self.first[goes as usize] = NONE;
        self.points[stays as usize] = to;
        self.distances[stays as usize] =
            self.distances[stays as usize].plus(&self.distances[goes as usize]);
        self.version[stays as usize] = self.version[stays as usize].wrapping_add(1);

        lists.places.clear();
        lists.places.extend(&lists.around_stays);
        lists.places.extend(&lists.around_goes);
        lists.places.sort_unstable();
        lists.places.dedup();
        lists
            .places
            .retain(|&point| point != stays && point != goes);
        true
    }

    /// Finds a new place on the surface for every old point around a step.
    /// Returns false and changes nothing if one is too far away.
    fn follow(
        &self,
        step: &Step,
        along_line: bool,
        paint: Option<&Paint>,
        trail: &mut Trail<'_>,
        lists: &mut Lists,
    ) -> bool {
        let &Step {
            stays, goes, to, ..
        } = step;
        let limit = (trail.limit * trail.limit) as f32;
        let mut new_line = None;
        if along_line {
            let mut others = lists.around_goes.iter().copied();
            let end =
                others.find(|&other| other != stays && self.is_line(&lists.goes, other, paint));
            let Some(end) = end else {
                return false;
            };
            let before = [edge(stays, goes), edge(goes, end)];
            let known = before.iter().filter_map(|line| trail.on_line.get(line));
            let mut all: Vec<u32> = known.flatten().copied().collect();
            all.push(goes);
            let line = [to, self.points[end as usize], to].map(short);
            let is_near = |&old: &u32| apart(&line, short(trail.old[old as usize])) <= limit;
            if !all.iter().all(is_near) {
                return false;
            }
            new_line = Some((before, edge(stays, end), all));
        }

        lists.old.clear();
        for corner in lists.stays.iter().chain(&lists.goes) {
            let triangle = *corner as usize / 3;
            let mut old = trail.first[triangle];
            // The triangles between the points are in both lists.
            let is_second = self.triangles[triangle].contains(&stays)
                && self.triangles[triangle][*corner as usize % 3] == goes;
            while old != NONE && !is_second {
                lists.old.push(old);
                old = trail.next[old as usize];
            }
        }
        for point in [stays, goes] {
            let has_left = self.points[point as usize] != to;
            if has_left && !trail.has_moved[point as usize] {
                lists.old.push(point);
            }
        }
        let new = [(&lists.stays, goes), (&lists.goes, stays)]
            .into_iter()
            .flat_map(|(corners, other)| corners.iter().map(move |corner| (*corner, other)))
            .filter(|&(corner, other)| !self.others(corner).contains(&other))
            .map(|(corner, _)| {
                let [b, c] = self.others(corner).map(|point| self.points[point as usize]);
                (corner / 3, [to, b, c].map(short))
            });
        lists.new.clear();
        lists.new.extend(new);
        // The new triangles must not be far from the old surface either. It is
        // enough to look at the surface as it is now, and how far that is
        // away. Only if the sum is too much, find out exactly.
        let corners = lists.stays.iter().chain(&lists.goes);
        let now = corners.map(|corner| {
            let triangle = *corner as usize / 3;
            let corners = self.triangles[triangle];
            let corners = corners.map(|point| short(self.points[point as usize]));
            (trail.away[triangle], corners)
        });
        lists.now.clear();
        lists.now.extend(now);
        lists.away.clear();
        let most = trail.limit as f32;
        let bound = |spot: [f32; 3]| {
            let mut bound = f32::INFINITY;
            for (away, triangle) in &lists.now {
                bound = bound.min(away + apart(triangle, spot).sqrt());
                if bound < most / 5.0 {
                    return Some(bound);
                }
            }
            if bound > most {
                let nearest = trail.surface.nearest(spot)?;
                bound = apart(&nearest.corners, spot).sqrt();
            }
            (bound <= most).then_some(bound)
        };
        let Some(point_away) = bound(short(to)) else {
            return false;
        };
        for (_, [a, b, c]) in &lists.new {
            // The neighbour has the other side.
            let half = std::array::from_fn(|axis| (a[axis] + b[axis]) / 2.0);
            let middle = std::array::from_fn(|axis| (a[axis] + b[axis] + c[axis]) / 3.0);
            let (Some(half), Some(middle)) = (bound(half), bound(middle)) else {
                return false;
            };
            lists.away.push(point_away.max(half).max(middle));
        }

        lists.places.clear();
        for &old in &lists.old {
            let place = short(trail.old[old as usize]);
            let mut best = (f32::INFINITY, NONE);
            for (triangle, corners) in &lists.new {
                let distance = apart(corners, place);
                if distance < best.0 {
                    best = (distance, *triangle);
                    // It doesn't have to be the nearest.
                    if distance < limit / 16.0 {
                        break;
                    }
                }
            }
            if best.0 > limit {
                return false;
            }
            lists.places.push(best.1);
        }

        for ((triangle, _), away) in lists.new.iter().zip(&lists.away) {
            trail.away[*triangle as usize] = *away;
        }
        for corner in lists.stays.iter().chain(&lists.goes) {
            trail.first[*corner as usize / 3] = NONE;
        }
        for (&old, &triangle) in lists.old.iter().zip(&lists.places) {
            trail.next[old as usize] = trail.first[triangle as usize];
            trail.first[triangle as usize] = old;
        }
        for point in [stays, goes] {
            trail.has_moved[point as usize] |= self.points[point as usize] != to;
        }
        if let Some((before, after, all)) = new_line {
            for line in before {
                trail.on_line.remove(&line);
            }
            trail.on_line.insert(after, all);
        }
        true
    }

    fn placed(&self) -> Vec<[[f32; 3]; 3]> {
        let triangles = self.triangles.iter().zip(&self.is_there);
        triangles
            .filter(|(_, is_there)| **is_there)
            .map(|(corners, _)| corners.map(|corner| short(self.points[corner as usize])))
            .collect()
    }

    /// Every line, as a triangle without width.
    fn placed_lines(&self, paint: Option<&Paint>) -> Vec<[[f32; 3]; 3]> {
        let mut sides: FxHashMap<[u32; 2], (usize, bool)> = FxHashMap::default();
        for (triangle, &[a, b, c]) in self.triangles.iter().enumerate() {
            if !self.is_there[triangle] {
                continue;
            }
            for (from, to) in [(a, b), (b, c), (c, a)] {
                if self.lines[from as usize] == 0 || self.lines[to as usize] == 0 {
                    continue;
                }
                let color = |triangle| paint.map(|paint| paint.whole()[triangle]);
                sides
                    .entry(edge(from, to))
                    .and_modify(|(other, is_line)| *is_line = color(*other) != color(triangle))
                    .or_insert((triangle, true));
            }
        }
        let lines = sides.into_iter().filter(|(_, (_, is_line))| *is_line);
        lines
            .map(|([a, b], _)| [a, b, a].map(|end| short(self.points[end as usize])))
            .collect()
    }

    /// The largest distance between the old and the new surface, and between
    /// the old and new lines.
    fn measure(
        &self,
        old: &Self,
        paint: Option<&Paint>,
        progress: &Progress,
    ) -> Result<f64, Cancelled> {
        let mut largest = 0.0_f32;
        let kinds = [
            (old.placed_lines(paint), self.placed_lines(paint)),
            (old.placed(), self.placed()),
        ];
        for (index, (old, new)) in kinds.into_iter().enumerate() {
            let progress = progress.part(index as f32 / 2.0, (index + 1) as f32 / 2.0);
            let old = Tree::new(&old, &progress.part(0.0, 0.1))?;
            let new = Tree::new(&new, &progress.part(0.1, 0.2))?;
            largest = furthest(&old, &new, largest, &progress.part(0.2, 0.6))?;
            largest = furthest(&new, &old, largest, &progress.part(0.6, 1.0))?;
        }
        Ok(f64::from(largest.sqrt()))
    }

    fn finish(self, mesh: &Mesh, paint: Option<&Paint>, frame: &Frame, moved: f64) -> Simpler {
        // Points that did not move keep their exact place.
        let points = mesh.points().iter().zip(&self.points);
        let points = points.map(|(&old, &new)| {
            if frame.enter(old) == new {
                old
            } else {
                frame.leave(new)
            }
        });
        let triangles = self.triangles.iter().zip(&self.is_there);
        let triangles = triangles.filter_map(|(&corners, &is_there)| is_there.then_some(corners));
        let mesh = Mesh::new(points.collect(), triangles.collect());
        Simpler {
            mesh: mesh.without_loose_points(),
            paint: paint.map(|paint| paint.kept(&self.is_there)),
            moved,
        }
    }
}

/// The square of the largest distance from one surface to another, or `least`
/// if that is more.
fn furthest(from: &Tree, to: &Tree, least: f32, progress: &Progress) -> Result<f32, Cancelled> {
    let from = from.sorted();
    let all = batches_in_parallel(from.len(), progress, |range| {
        let mut furthest = least;
        let mut last: Option<[[f32; 3]; 3]> = None;
        for &[a, b, c] in &from[range] {
            // Neighbours have the other sides.
            let half = std::array::from_fn(|axis| (a[axis] + b[axis]) / 2.0);
            let middle = std::array::from_fn(|axis| (a[axis] + b[axis] + c[axis]) / 3.0);
            for spot in [middle, a, b, c, half] {
                // Most are near the same triangle as the one before. Then
                // there is no need to know exactly.
                let known = last.map_or(f32::INFINITY, |last| apart(&last, spot));
                if known <= furthest {
                    continue;
                }
                let nearest = to.nearest_within(spot, known, furthest);
                let mut distance = known;
                if let Some(nearest) = nearest {
                    distance = apart(&nearest.corners, spot);
                    last = Some(nearest.corners);
                }
                furthest = furthest.max(distance);
            }
        }
        furthest
    })?;
    Ok(all.into_iter().fold(least, f32::max))
}

/// The square of the distance from a spot to a triangle.
fn apart(triangle: &[[f32; 3]; 3], spot: [f32; 3]) -> f32 {
    let way = tree::minus(nearest_on(triangle, spot), spot);
    tree::dot(way, way)
}
