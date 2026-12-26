//! Replaces a mesh with a new closed one that closely follows it.
//!
//! The space around the mesh is divided into cubes. Every corner of a cube is
//! inside or outside. Each cube with both kinds gets one point of the new
//! surface, and wherever a side of a cube goes from inside to outside, the
//! four cubes around it are joined by two triangles. That is always closed.
//! See Ju and others, "Dual Contouring of Hermite Data".

use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use rustc_hash::FxHashMap;

use crate::check::Joined;
use crate::model::{Mesh, Placement};
use crate::paint::{FilamentNumber, Paint};
use crate::progress::{Cancelled, Progress};
use crate::tree::{Tree, cross, dot, minus, nearest_on};

/// Empty cubes on every side.
const MARGIN: usize = 2;
/// Points stay this far from the sides of their cube, so that no two are in
/// the same place.
const EDGE: f32 = 0.01;
/// A direction in which the surface bends less than this counts as flat.
const FLAT: f32 = 0.05;
/// How much work a thread takes at a time.
const BATCH: usize = 1 << 12;

/// The cubes around a mesh. They are cubes in the model, but can be stretched
/// before the part is placed there.
pub(crate) struct Grid {
    /// How many corners there are in each direction.
    count: [usize; 3],
    origin: [f64; 3],
    size: [f64; 3],
}

/// What a rebuild takes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Estimate {
    /// About how many triangles the new meshes have together.
    pub triangles: usize,
    /// The memory it needs, a bit on the high side.
    pub bytes: usize,
}

/// A place where the old surface passes through a side of a cube.
#[derive(Clone, Copy)]
struct Crossing {
    /// The corner where the side starts, times three, plus its direction.
    side: u64,
    /// How far along the side it is, from 0 to 1.
    share: f32,
    triangle: u32,
}

const UNKNOWN: u8 = 0;
const OUTSIDE: u8 = 1;
const INSIDE: u8 = 2;

impl Grid {
    /// Returns `None` if there would be more corners than a mesh can have, or
    /// no mesh to put them around.
    pub fn new(mesh: &Mesh, placement: &Placement, cube: f64) -> Option<Self> {
        let bounds = mesh.bounds()?;
        let mut grid = Self {
            count: [0; 3],
            origin: [0.0; 3],
            size: [0.0; 3],
        };
        for axis in 0..3 {
            let [x, y, z] = placement.0.map(|row| row[axis]);
            let stretch = (x * x + y * y + z * z).sqrt();
            let length = f64::from(bounds.max[axis]) - f64::from(bounds.min[axis]);
            let cubes = (length * stretch / cube).ceil().max(1.0);
            if !cubes.is_finite() || cubes > 1e6 {
                return None;
            }
            // The outermost parts of the mesh are often flat. They are in the
            // middle of a cube, because the corners there would be neither
            // inside nor outside.
            let size = if length > 0.0 {
                length / cubes
            } else {
                cube / stretch
            };
            grid.size[axis] = size;
            grid.origin[axis] = f64::from(bounds.min[axis]) - size * (MARGIN as f64 - 0.5);
            grid.count[axis] = cubes as usize + 2 * MARGIN;
        }
        let total = grid.count.iter().map(|&count| count as f64);
        (total.product::<f64>() < f64::from(u32::MAX)).then_some(grid)
    }

    /// Two grids around the same mesh are the same if this is.
    pub fn key(&self) -> [u64; 3] {
        self.size.map(f64::to_bits)
    }

    fn total(&self) -> usize {
        self.count.iter().product()
    }

    /// How far it is to the next corner in each direction, in the list of all
    /// corners.
    fn strides(&self) -> [usize; 3] {
        [1, self.count[0], self.count[0] * self.count[1]]
    }

    fn position(&self, corner: usize) -> [usize; 3] {
        let [x, y, _] = self.count;
        [corner % x, corner / x % y, corner / (x * y)]
    }

    fn spot(&self, corner: usize) -> [f32; 3] {
        self.position(corner).map(|at| at as f32)
    }

    /// The outermost corners are always outside.
    fn is_border(&self, corner: usize) -> bool {
        let position = self.position(corner);
        (0..3).any(|axis| position[axis] == 0 || position[axis] + 1 == self.count[axis])
    }

    fn enter(&self, point: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|axis| {
            ((f64::from(point[axis]) - self.origin[axis]) / self.size[axis]) as f32
        })
    }

    fn leave(&self, spot: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|axis| {
            (f64::from(spot[axis]) * self.size[axis] + self.origin[axis]) as f32
        })
    }

    fn triangles(&self, mesh: &Mesh) -> Vec<[[f32; 3]; 3]> {
        let points: Vec<_> = mesh.points().iter().map(|&p| self.enter(p)).collect();
        let triangles = mesh.triangles().iter();
        triangles
            .map(|corners| corners.map(|corner| points[corner as usize]))
            .collect()
    }

    pub fn estimate(&self, mesh: &Mesh) -> Estimate {
        // A flat surface passes through as many sides as the area it has when
        // it is seen along those sides.
        let mut sides = 0.0;
        for corners in mesh.triangles() {
            let [a, b, c] = corners.map(|at| self.enter(mesh.points()[at as usize]));
            let across = cross(minus(b, a), minus(c, a));
            sides += across.iter().map(|v| f64::from(v.abs())).sum::<f64>() / 2.0;
        }
        let bytes =
            2.0 * self.total() as f64 + 350.0 * sides + 250.0 * mesh.triangles().len() as f64;
        Estimate {
            triangles: (sides * 2.0) as usize,
            bytes: bytes as usize,
        }
    }

    /// The four cubes around a side, in the order that makes them face along
    /// it.
    fn around(&self, corner: usize, axis: usize) -> [usize; 4] {
        let strides = self.strides();
        let (u, v) = (strides[(axis + 1) % 3], strides[(axis + 2) % 3]);
        [corner - u - v, corner - v, corner, corner - u]
    }
}

/// The corners of a cube, counted from the first: each bit is one direction.
fn corners_of(cube: usize, strides: [usize; 3]) -> [usize; 8] {
    std::array::from_fn(|at| {
        let steps = (0..3).filter(|axis| at >> axis & 1 == 1);
        cube + steps.map(|axis| strides[axis]).sum::<usize>()
    })
}

/// Makes the new mesh. Returns `None` if nothing is inside the old one.
pub(crate) fn rebuild(
    mesh: &Mesh,
    paint: Option<&Paint>,
    grid: &Grid,
    progress: &Progress,
) -> Result<Option<(Mesh, Option<Paint>)>, Cancelled> {
    let triangles = grid.triangles(mesh);
    let crossings = crossings(grid, &triangles, &progress.part(0.0, 0.2))?;
    let mut space = Space {
        grid,
        inside: Inside::new(grid, mesh, &triangles, &progress.part(0.2, 0.4))?,
        corners: vec![UNKNOWN; grid.total()],
        cubes: FxHashMap::default(),
    };
    space.explore(&crossings, &progress.part(0.4, 0.6))?;
    space.thicken();
    let new = space.surface(&triangles, &crossings, &progress.part(0.6, 0.75))?;
    drop(space);
    if new.triangles().is_empty() {
        return Ok(None);
    }
    let paint = match paint {
        None => None,
        Some(paint) => {
            let old = Old {
                tree: Tree::new(&triangles, &progress.part(0.75, 0.8))?,
                triangles: &triangles,
                paint,
            };
            let progress = progress.part(0.8, 1.0);
            let colors = in_parallel(new.triangles().len(), &progress, |index| {
                let corners = new.triangles()[index];
                let [a, b, c] = corners.map(|corner| new.points()[corner as usize]);
                old.color(std::array::from_fn(|axis| {
                    (a[axis] + b[axis] + c[axis]) / 3.0
                }))
            })?;
            let mut paint = Paint::default();
            for color in colors {
                paint.push(color);
            }
            Some(paint)
        }
    };
    Ok(Some((new.moved(|spot| grid.leave(spot)), paint)))
}

/// Finds every place where the surface passes through a side of a cube.
fn crossings(
    grid: &Grid,
    triangles: &[[[f32; 3]; 3]],
    progress: &Progress,
) -> Result<Vec<Crossing>, Cancelled> {
    /// Two triangles that meet at a side could both miss it by a rounding
    /// error. Finding both does no harm.
    const SLACK: f64 = 1e-4;
    let whole = |from: f64, to: f64, count: usize| -> Range<usize> {
        let first = (from - SLACK).ceil().max(0.0) as usize;
        let last = (to + SLACK).floor();
        if last < 0.0 {
            return 0..0;
        }
        first..(last as usize + 1).min(count)
    };
    let strides = grid.strides();
    let mut found = Vec::new();
    for (index, triangle) in triangles.iter().enumerate() {
        progress.step(index, triangles.len())?;
        let corners = triangle.map(|corner| corner.map(f64::from));
        for axis in 0..3 {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            // Seen along the axis, the triangle is flat. Go through its rows.
            let [a, b, c] = corners.map(|corner| [corner[u], corner[v], corner[axis]]);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if area.abs() < 1e-12 {
                continue;
            }
            let low = a[1].min(b[1]).min(c[1]);
            let high = a[1].max(b[1]).max(c[1]);
            let heights = [a[2], b[2], c[2]];
            let lowest = heights.into_iter().fold(f64::MAX, f64::min);
            let highest = heights.into_iter().fold(f64::MIN, f64::max);
            for row in whole(low, high, grid.count[v]) {
                let y = (row as f64).clamp(low, high);
                let (mut left, mut right) = (f64::MAX, f64::MIN);
                for (from, to) in [(a, b), (b, c), (c, a)] {
                    if (from[1] - y) * (to[1] - y) > 0.0 {
                        continue;
                    }
                    let height = to[1] - from[1];
                    let ends = if height == 0.0 {
                        [from[0], to[0]]
                    } else {
                        [from[0] + (to[0] - from[0]) * (y - from[1]) / height; 2]
                    };
                    for x in ends {
                        left = left.min(x);
                        right = right.max(x);
                    }
                }
                for column in whole(left, right, grid.count[u]) {
                    let (x, y) = (column as f64 - a[0], row as f64 - a[1]);
                    let along = (x * (c[1] - a[1]) - y * (c[0] - a[0])) / area;
                    let beside = (y * (b[0] - a[0]) - x * (b[1] - a[1])) / area;
                    let height = a[2] + along * (b[2] - a[2]) + beside * (c[2] - a[2]);
                    // Steep triangles make rounding errors large.
                    let height = height.clamp(lowest, highest);
                    let from = (height.max(0.0) as usize).min(grid.count[axis] - 2);
                    let corner = column * strides[u] + row * strides[v] + from * strides[axis];
                    found.push(Crossing {
                        side: (corner * 3 + axis) as u64,
                        share: (height - from as f64).clamp(0.0, 1.0) as f32,
                        triangle: index as u32,
                    });
                }
            }
        }
    }
    found.sort_unstable_by(|a, b| {
        let order = a.side.cmp(&b.side);
        order.then(a.share.total_cmp(&b.share))
    });
    Ok(found)
}

/// Knows how far inside the old surface every corner is.
///
/// For a closed surface, that takes counting: go up from the corner, and see
/// how often you go out more than in. A damaged surface is closed first, with
/// lids that don't have to be in a good place. What the lids add is taken off
/// again. See [`Tree::winding`] for what is left then.
struct Inside {
    /// The count for every corner, with the lids in place.
    counts: Vec<i8>,
    lids: Option<Tree>,
}

impl Inside {
    fn new(
        grid: &Grid,
        mesh: &Mesh,
        triangles: &[[[f32; 3]; 3]],
        progress: &Progress,
    ) -> Result<Self, Cancelled> {
        let mut counts = vec![0_i8; grid.total()];
        let lids = lids(grid, mesh);
        let total = triangles.len() + lids.len();
        for (index, triangle) in triangles.iter().chain(&lids).enumerate() {
            progress.step(index, total)?;
            count_below(grid, triangle, &mut counts);
        }
        // So far each change is only at the highest corner that it is for.
        let layer = grid.strides()[2];
        for corner in (0..counts.len() - layer).rev() {
            counts[corner] = counts[corner].wrapping_add(counts[corner + layer]);
        }
        let lids = if lids.is_empty() {
            None
        } else {
            Some(Tree::new(&lids, progress)?)
        };
        Ok(Self { counts, lids })
    }

    /// One or more inside, and zero outside. In between near a hole.
    fn at(&self, grid: &Grid, corner: usize) -> f32 {
        let lids = self.lids.as_ref();
        let lids = lids.map_or(0.0, |lids| lids.winding(grid.spot(corner)));
        // An inside-out part gives negative numbers.
        (f32::from(self.counts[corner]) - lids).abs()
    }
}

/// Finds triangles that close a surface, whatever is wrong with it. They go
/// from its open edges to one point for each group of edges.
fn lids(grid: &Grid, mesh: &Mesh) -> Vec<[[f32; 3]; 3]> {
    // Each edge once for every triangle, with its direction in the last bit
    let mut edges: Vec<(u64, bool)> = Vec::with_capacity(mesh.triangles().len() * 3);
    for &[a, b, c] in mesh.triangles() {
        for (from, to) in [(a, b), (b, c), (c, a)] {
            let (low, high) = (from.min(to), from.max(to));
            edges.push((u64::from(low) << 32 | u64::from(high), from < to));
        }
    }
    edges.sort_unstable();
    let mut open: Vec<[u32; 2]> = Vec::new();
    for same in edges.chunk_by(|a, b| a.0 == b.0) {
        let (low, high) = ((same[0].0 >> 32) as u32, same[0].0 as u32);
        let forward = same.iter().filter(|(_, is_forward)| *is_forward).count();
        let backward = same.len() - forward;
        let edge = if forward > backward {
            [low, high]
        } else {
            [high, low]
        };
        open.extend(std::iter::repeat_n(edge, forward.abs_diff(backward)));
    }
    drop(edges);
    let mut number: FxHashMap<u32, u32> = FxHashMap::default();
    for &corner in open.as_flattened() {
        let next = number.len() as u32;
        number.entry(corner).or_insert(next);
    }
    let mut groups = Joined::new(number.len());
    for [from, to] in &open {
        groups.join(number[from], number[to]);
    }
    let place = |corner: u32| grid.enter(mesh.points()[corner as usize]);
    let mut middle: FxHashMap<u32, [f32; 3]> = FxHashMap::default();
    let mut lids = Vec::with_capacity(open.len());
    for [from, to] in open {
        let group = groups.root(number[&from]);
        let (from, to) = (place(from), place(to));
        // Any point will do. This one is a bit to the side, because a corner
        // of a cube that is exactly on a lid would be on neither side of it.
        let middle =
            *middle
                .entry(group)
                .or_insert([from[0] + 0.0613, from[1] + 0.0417, from[2] + 0.0791]);
        lids.push([to, from, middle]);
    }
    lids
}

/// Adds a triangle to the counts of the corners below it, but only at the
/// highest of those.
fn count_below(grid: &Grid, triangle: &[[f32; 3]; 3], counts: &mut [i8]) {
    let strides = grid.strides();
    let [a, b, c] = triangle.map(|corner| corner.map(f64::from));
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let lowest = a[2].min(b[2]).min(c[2]);
    let highest = a[2].max(b[2]).max(c[2]);
    let first = a[1].min(b[1]).min(c[1]).ceil() as usize;
    let last = a[1].max(b[1]).max(c[1]).ceil() as usize;
    for row in first..last {
        let y = row as f64;
        // Where each side is in this row: it counts for the corners to the
        // left of it. The neighbour has the same side the other way round, so
        // it must find exactly the same place. Then nothing is counted twice
        // or missed.
        let sides = [(a, b), (b, c), (c, a)].map(|(from, to)| {
            let is_up = from[1] < to[1];
            let (low, high) = if is_up { (from, to) } else { (to, from) };
            if !(low[1] <= y && y < high[1]) {
                return (0.0, 0);
            }
            let x = low[0] + (high[0] - low[0]) * ((y - low[1]) / (high[1] - low[1]));
            (x, if is_up { 1 } else { -1 })
        });
        let used = || sides.iter().filter(|side| side.1 != 0).map(|side| side.0);
        let left = used().fold(f64::MAX, f64::min).ceil().max(0.0) as usize;
        let right = used().fold(0.0, f64::max).ceil() as usize;
        for column in left..right.min(grid.count[0]) {
            let x = column as f64;
            let passes = sides.iter().filter(|side| side.0 > x).map(|side| side.1);
            let passes: i8 = passes.sum();
            if passes == 0 {
                continue;
            }
            let (x, y) = (x - a[0], y - a[1]);
            let along = (x * (c[1] - a[1]) - y * (c[0] - a[0])) / area;
            let beside = (y * (b[0] - a[0]) - x * (b[1] - a[1])) / area;
            let height = a[2] + along * (b[2] - a[2]) + beside * (c[2] - a[2]);
            // Steep triangles make rounding errors large.
            let height = height.max(lowest).min(highest);
            let below = height.ceil() as usize - 1;
            let count = &mut counts[column + row * strides[1] + below * strides[2]];
            *count = count.wrapping_add(passes);
        }
    }
}

/// What is known about the cubes.
struct Space<'a> {
    grid: &'a Grid,
    inside: Inside,
    /// Whether each corner is inside. Most are far from the surface and stay
    /// unknown.
    corners: Vec<u8>,
    /// The cubes that the new surface goes through, with their points.
    cubes: FxHashMap<usize, u32>,
}

impl Space<'_> {
    /// Finds out about all of these corners that are not known.
    fn look(&mut self, mut wanted: Vec<usize>, progress: &Progress) -> Result<(), Cancelled> {
        wanted.retain(|&corner| self.corners[corner] == UNKNOWN);
        wanted.sort_unstable();
        wanted.dedup();
        let found = in_parallel(wanted.len(), progress, |index| {
            self.is_inside(wanted[index])
        })?;
        for (corner, is_inside) in wanted.into_iter().zip(found) {
            self.corners[corner] = if is_inside { INSIDE } else { OUTSIDE };
        }
        Ok(())
    }

    fn is_inside(&self, corner: usize) -> bool {
        !self.grid.is_border(corner) && self.inside.at(self.grid, corner) > 0.5
    }

    /// Follows the border between inside and outside, starting from the old
    /// surface. It also goes across holes. Any part of the border is joined to
    /// the old surface, so this finds all of it.
    fn explore(&mut self, crossings: &[Crossing], progress: &Progress) -> Result<(), Cancelled> {
        let strides = self.grid.strides();
        let ends = crossings.iter().flat_map(|crossing| {
            let corner = (crossing.side / 3) as usize;
            [corner, corner + strides[(crossing.side % 3) as usize]]
        });
        self.look(ends.collect(), &progress.part(0.0, 0.5))?;
        let mut new: Vec<usize> = Vec::new();
        for crossing in crossings {
            let (corner, axis) = ((crossing.side / 3) as usize, (crossing.side % 3) as usize);
            if self.corners[corner] != self.corners[corner + strides[axis]] {
                new.extend(self.grid.around(corner, axis));
            }
        }
        // The first round finds nearly everything. The others are for holes.
        let mut progress = progress.part(0.5, 0.95);
        while !new.is_empty() {
            new.retain(|&cube| self.cubes.insert(cube, 0).is_none());
            let corners = new.iter().flat_map(|&cube| corners_of(cube, strides));
            self.look(corners.collect(), &progress)?;
            progress = progress.part(1.0, 1.0);
            let mut next = Vec::new();
            for &cube in &new {
                self.sides(cube, |corner, axis, is_border| {
                    if is_border {
                        let around = self.grid.around(corner, axis);
                        next.extend(around.iter().filter(|cube| !self.cubes.contains_key(cube)));
                    }
                });
            }
            new = next;
        }
        Ok(())
    }

    /// Calls `each` with every side of a cube: where it starts, its direction,
    /// and whether it goes from inside to outside or back.
    fn sides(&self, cube: usize, mut each: impl FnMut(usize, usize, bool)) {
        let strides = self.grid.strides();
        let corners = corners_of(cube, strides);
        for axis in 0..3 {
            for at in (0..8).filter(|at| at >> axis & 1 == 0) {
                let (from, to) = (corners[at], corners[at | 1 << axis]);
                each(from, axis, self.corners[from] != self.corners[to]);
            }
        }
    }

    /// Where the inside touches itself only along a line or at a corner, puts
    /// a bit more inside. Otherwise the new surface would touch itself there.
    fn thicken(&mut self) {
        let strides = self.grid.strides();
        let mut waiting: Vec<usize> = self.cubes.keys().copied().collect();
        // In a fixed order, so the same model always gives the same result.
        waiting.sort_unstable();
        while let Some(cube) = waiting.pop() {
            let corners = corners_of(cube, strides);
            for corner in corners {
                if self.corners[corner] == UNKNOWN {
                    let is_inside = self.is_inside(corner);
                    self.corners[corner] = if is_inside { INSIDE } else { OUTSIDE };
                }
            }
            let is_inside = corners.map(|corner| self.corners[corner] == INSIDE);
            if is_inside.iter().any(|&inside| inside != is_inside[0]) {
                self.cubes.entry(cube).or_insert(0);
            } else {
                self.cubes.remove(&cube);
            }
            let Some(at) = touching(is_inside) else {
                continue;
            };
            let corner = corners[at];
            if self.grid.is_border(corner) {
                continue;
            }
            self.corners[corner] = INSIDE;
            // All cubes around the corner are different now.
            let first = corner - strides.iter().sum::<usize>();
            waiting.extend(corners_of(first, strides));
        }
    }

    /// Makes the new mesh, measured in cubes.
    fn surface(
        &mut self,
        triangles: &[[[f32; 3]; 3]],
        crossings: &[Crossing],
        progress: &Progress,
    ) -> Result<Mesh, Cancelled> {
        let strides = self.grid.strides();
        let mut cubes: Vec<usize> = self.cubes.keys().copied().collect();
        cubes.sort_unstable();
        for (index, cube) in cubes.iter().enumerate() {
            self.cubes.insert(*cube, index as u32);
        }
        let find = |corner: usize, axis: usize| self.crossing(corner, axis, triangles, crossings);
        let points = in_parallel(cubes.len(), &progress.part(0.0, 0.7), |index| {
            let mut found = Found::default();
            self.sides(cubes[index], |corner, axis, is_border| {
                if is_border {
                    let (share, facing) = find(corner, axis);
                    let mut spot = self.grid.spot(corner);
                    spot[axis] += share;
                    found.add(spot, facing);
                }
            });
            found.point(self.grid.spot(cubes[index]))
        })?;

        // Every side belongs to the cube that starts at the same corner. That
        // cube has a point, because the side is one of its own.
        let quads = in_parallel(cubes.len(), &progress.part(0.7, 1.0), |index| {
            let corner = cubes[index];
            [0, 1, 2].map(|axis| {
                let end = corner + strides[axis];
                if self.corners[corner] == self.corners[end] {
                    return None;
                }
                let mut around = self.grid.around(corner, axis).map(|cube| self.cubes[&cube]);
                let (_, facing) = find(corner, axis);
                if self.corners[end] == INSIDE {
                    around.reverse();
                }
                Some(divide(around, &points, facing))
            })
        })?;
        let new = quads.into_iter().flatten().flatten().flatten().collect();
        Ok(Mesh::new(points, new))
    }

    /// How far along a side the surface is, and which way it faces there. Zero
    /// if there is no old surface.
    fn crossing(
        &self,
        corner: usize,
        axis: usize,
        triangles: &[[[f32; 3]; 3]],
        crossings: &[Crossing],
    ) -> (f32, [f32; 3]) {
        let side = (corner * 3 + axis) as u64;
        let first = crossings.partition_point(|crossing| crossing.side < side);
        let own = crossings[first..].iter();
        let mut own = own.take_while(|crossing| crossing.side == side);
        // If there are more, the outermost one counts.
        let is_start_inside = self.corners[corner] == INSIDE;
        let outermost = if is_start_inside {
            own.last()
        } else {
            own.next()
        };
        if let Some(crossing) = outermost {
            let [a, b, c] = triangles[crossing.triangle as usize];
            let facing = cross(minus(b, a), minus(c, a));
            let length = dot(facing, facing).sqrt();
            let is_backward = (facing[axis] > 0.0) != is_start_inside;
            let length = if is_backward { -length } else { length };
            return (crossing.share, facing.map(|value| value / length));
        }
        let end = corner + self.grid.strides()[axis];
        let [from, to] = [corner, end].map(|corner| self.inside.at(self.grid, corner));
        let share = (0.5 - from) / (to - from);
        let share = if (0.0..=1.0).contains(&share) {
            share
        } else {
            0.5
        };
        (share, [0.0; 3])
    }
}

/// Finds where the inside of a cube touches itself without being joined, and
/// returns a corner that joins it.
fn touching(is_inside: [bool; 8]) -> Option<usize> {
    for axis in 0..3 {
        let (u, v) = (1 << ((axis + 1) % 3), 1 << ((axis + 2) % 3));
        for start in [0, 1 << axis] {
            let face = [start, start | u, start | u | v, start | v];
            let [a, b, c, d] = face.map(|at| is_inside[at]);
            if a == c && b == d && a != b {
                return Some(if a { face[1] } else { face[0] });
            }
        }
    }
    // Two corners straight across the cube, that differ from all others
    let count = is_inside.iter().filter(|&&inside| inside).count();
    let is_across = |kind| (0..4).any(|at| is_inside[at] == kind && is_inside[7 - at] == kind);
    if (count == 2 && is_across(true)) || (count == 6 && is_across(false)) {
        return is_inside.iter().position(|&inside| !inside);
    }
    None
}

/// The places where the surface enters and leaves a cube.
#[derive(Default)]
struct Found {
    spots: [[f32; 3]; 12],
    facing: [[f32; 3]; 12],
    count: usize,
}

impl Found {
    fn add(&mut self, spot: [f32; 3], facing: [f32; 3]) {
        self.spots[self.count] = spot;
        self.facing[self.count] = facing;
        self.count += 1;
    }

    /// The point that fits best: on all of the flat surfaces that pass through
    /// the cube. At a sharp edge or corner that is where they meet.
    fn point(&self, cube: [f32; 3]) -> [f32; 3] {
        let spots = &self.spots[..self.count];
        let middle: [f32; 3] = std::array::from_fn(|axis| {
            spots.iter().map(|spot| spot[axis]).sum::<f32>() / self.count as f32
        });
        let mut square = [[0.0_f32; 3]; 3];
        let mut goal = [0.0_f32; 3];
        for (&spot, facing) in spots.iter().zip(&self.facing) {
            let distance = dot(*facing, minus(spot, middle));
            for row in 0..3 {
                goal[row] += facing[row] * distance;
                for column in 0..3 {
                    square[row][column] += facing[row] * facing[column];
                }
            }
        }
        let (sizes, ways) = main_directions(square);
        let largest = sizes.into_iter().fold(0.0, f32::max);
        let mut step = [0.0; 3];
        for (size, way) in sizes.into_iter().zip(ways) {
            if size > largest * FLAT && size > 0.0 {
                let length = dot(way, goal) / size;
                step = std::array::from_fn(|axis| step[axis] + way[axis] * length);
            }
        }
        // Go no further than the side of the cube.
        let mut share = 1.0_f32;
        for axis in 0..3 {
            let (low, high) = (cube[axis] + EDGE, cube[axis] + 1.0 - EDGE);
            let end = middle[axis] + step[axis];
            let limit = if end < low {
                low
            } else if end > high {
                high
            } else {
                continue;
            };
            share = share.min(((limit - middle[axis]) / step[axis]).max(0.0));
        }
        std::array::from_fn(|axis| {
            let at = middle[axis] + step[axis] * share;
            at.clamp(cube[axis] + EDGE, cube[axis] + 1.0 - EDGE)
        })
    }
}

/// The directions in which a symmetric matrix only stretches, and by how much.
fn main_directions(mut matrix: [[f32; 3]; 3]) -> ([f32; 3], [[f32; 3]; 3]) {
    let mut ways = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    // Turning two directions at a time makes the rest smaller very quickly.
    for _ in 0..5 {
        for (a, b) in [(0, 1), (0, 2), (1, 2)] {
            if matrix[a][b].abs() < 1e-9 {
                continue;
            }
            let half = (matrix[b][b] - matrix[a][a]) / (2.0 * matrix[a][b]);
            let tan = half.signum() / (half.abs() + (half * half + 1.0).sqrt());
            let cos = 1.0 / (tan * tan + 1.0).sqrt();
            let sin = tan * cos;
            for row in &mut matrix {
                (row[a], row[b]) = (cos * row[a] - sin * row[b], sin * row[a] + cos * row[b]);
            }
            for column in 0..3 {
                let (x, y) = (matrix[a][column], matrix[b][column]);
                (matrix[a][column], matrix[b][column]) = (cos * x - sin * y, sin * x + cos * y);
                let (x, y) = (ways[a][column], ways[b][column]);
                (ways[a][column], ways[b][column]) = (cos * x - sin * y, sin * x + cos * y);
            }
        }
    }
    ([matrix[0][0], matrix[1][1], matrix[2][2]], ways)
}

/// Divides four corners into two triangles, along the line that follows the
/// old surface best.
fn divide([a, b, c, d]: [u32; 4], points: &[[f32; 3]], facing: [f32; 3]) -> [[u32; 3]; 2] {
    let worst = |triangles: [[u32; 3]; 2]| {
        let fits = triangles.map(|triangle| {
            let [a, b, c] = triangle.map(|corner| points[corner as usize]);
            let across = cross(minus(b, a), minus(c, a));
            let length = dot(across, across).sqrt();
            if length < 1e-6 {
                return -1.0;
            }
            dot(across, facing) / length
        });
        fits[0].min(fits[1])
    };
    let length = |a: u32, b: u32| {
        let way = minus(points[a as usize], points[b as usize]);
        dot(way, way)
    };
    let one = [[a, b, c], [a, c, d]];
    let other = [[b, c, d], [b, d, a]];
    let difference = worst(one) - worst(other);
    let is_one_better = if difference.abs() < 1e-3 {
        length(a, c) <= length(b, d)
    } else {
        difference > 0.0
    };
    if is_one_better { one } else { other }
}

/// The surface that the colors come from.
struct Old<'a> {
    tree: Tree,
    triangles: &'a [[[f32; 3]; 3]],
    paint: &'a Paint,
}

impl Old<'_> {
    /// The color of the nearest spot.
    fn color(&self, spot: [f32; 3]) -> Option<FilamentNumber> {
        let nearest = self.tree.nearest(spot)?;
        let triangle = nearest.triangle as usize;
        if !self.paint.is_divided(triangle) {
            return self.paint.whole()[triangle];
        }
        let mut best = (f32::INFINITY, None);
        self.paint
            .pieces(triangle, self.triangles[triangle], |piece, filament| {
                let way = minus(nearest_on(&piece, nearest.point), nearest.point);
                let distance = dot(way, way);
                if distance < best.0 {
                    best = (distance, filament);
                }
            });
        best.1
    }
}

/// Works out something for every number below `count`, on all processor cores.
fn in_parallel<T: Send>(
    count: usize,
    progress: &Progress,
    work: impl Fn(usize) -> T + Sync,
) -> Result<Vec<T>, Cancelled> {
    let batches = count.div_ceil(BATCH);
    let next = AtomicUsize::new(0);
    let run = || {
        let mut done = Vec::new();
        loop {
            let batch = next.fetch_add(1, Ordering::Relaxed);
            if batch >= batches {
                return Ok(done);
            }
            progress.at(batch, batches)?;
            let range = batch * BATCH..((batch + 1) * BATCH).min(count);
            done.push((batch, range.map(&work).collect::<Vec<T>>()));
        }
    };
    let cores = thread::available_parallelism().map_or(1, usize::from);
    let mut done = thread::scope(|scope| {
        let others: Vec<_> = (1..cores.min(batches)).map(|_| scope.spawn(run)).collect();
        let mut all = run()?;
        for other in others {
            match other.join() {
                Ok(done) => all.extend(done?),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        Ok(all)
    })?;
    done.sort_unstable_by_key(|(batch, _)| *batch);
    let mut all = Vec::with_capacity(count);
    for (_, batch) in done {
        all.extend(batch);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counting with lids must give the same answer as looking at every
    /// triangle.
    #[test]
    fn counting_agrees_with_the_view_from_each_corner() {
        let mut random = 11_u32;
        let mut next = |limit: u32| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (random >> 16) % limit
        };
        for _ in 0..20 {
            // Whole numbers put many points and edges right on the grid lines.
            let points: Vec<_> = (0..12).map(|_| [0; 3].map(|_| next(7) as f32)).collect();
            let triangles: Vec<_> = (0..20).map(|_| [0; 3].map(|_| next(12))).collect();
            let mesh = Mesh::new(points, triangles);
            let grid = Grid::new(&mesh, &Placement::IDENTITY, 0.8).unwrap();
            let triangles = grid.triangles(&mesh);
            let progress = Progress::default();
            let inside = Inside::new(&grid, &mesh, &triangles, &progress).unwrap();
            for corner in 0..grid.total() {
                let spot = grid.spot(corner);
                let nearest = triangles.iter().map(|triangle| {
                    let way = minus(nearest_on(triangle, spot), spot);
                    dot(way, way)
                });
                if nearest.fold(f32::MAX, f32::min) < 1e-4 {
                    continue;
                }
                let every = triangles.iter().map(|triangle| {
                    let one = std::slice::from_ref(triangle);
                    Tree::new(one, &progress).unwrap().winding(spot)
                });
                let expected = every.sum::<f32>().abs();
                let found = inside.at(&grid, corner);
                assert!((found - expected).abs() < 0.1, "{found} {expected}");
            }
        }
    }
}
