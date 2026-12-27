//! The inside of an inlay, built from a grid of small cubes.
//!
//! The inlay is the colored skin of a part, made `depth` thick. Its inner
//! side is the surface that lies `depth` under the whole outside of the part,
//! where the nearest spot on the outside is painted. That surface is found
//! the way Rebuild finds a surface: the space under the area is divided into
//! cubes, each corner of a cube is nearer or farther than the depth, each
//! cube that has both kinds gets one point, and the points of the four cubes
//! round each side that goes from near to far make a square. Squares built
//! like that can't fold over each other, wherever the outside has sharp or
//! jagged corners. A strip joins the edge of the area to the edge of the inner
//! side. See Gibson, "Constrained Elastic Surface Nets", for the points.

use rustc_hash::FxHashMap;

use super::{Point, add, distance, scale, sub};
use crate::parallel::in_parallel;
use crate::progress::{Cancelled, Progress};
use crate::tree::Tree;

/// The most cube corners looked at. More would take too long and use too
/// much memory; the cubes get larger instead.
const MOST_CORNERS: usize = 6_000_000;
/// How many cubes fit across the depth.
const ACROSS: f64 = 3.0;
/// Cubes larger than this share of the depth would make the inlay too rough.
const ROUGHEST: f64 = 0.7;
/// Points stay this share of a cube away from its sides.
const EDGE: f64 = 0.02;

/// New points, and faces that use them.
type Closing = (Vec<Point>, Vec<[u32; 3]>);

/// The grid of corners under an area.
struct Grid {
    origin: Point,
    step: f64,
    count: [usize; 3],
}

impl Grid {
    fn strides(&self) -> [usize; 3] {
        [1, self.count[0], self.count[0] * self.count[1]]
    }

    fn total(&self) -> usize {
        self.count.iter().product()
    }

    fn place(&self, index: usize) -> [usize; 3] {
        let x = index % self.count[0];
        let y = index / self.count[0] % self.count[1];
        let z = index / (self.count[0] * self.count[1]);
        [x, y, z]
    }

    /// Where a corner is, from the origin.
    fn spot(&self, index: usize) -> Point {
        self.place(index).map(|at| at as f64 * self.step)
    }
}

/// The points and faces that close an inlay: the inner side, and a strip from
/// the edge of the area to its edge. They face out of the inlay. `loops` are
/// the edges of the area, going round it the same way as its triangles. New
/// points are numbered from `base`. Returns `None` if the inner side can't be
/// joined to the edges, as when the part is thinner than twice the depth.
#[allow(clippy::too_many_arguments)]
pub(super) fn inner_side(
    points: &[Point],
    triangles: &[[u32; 3]],
    is_left: &[bool],
    area: &[u32],
    loops: &[Vec<u32>],
    depth: f64,
    base: u32,
    progress: &Progress,
) -> Result<Option<Closing>, Cancelled> {
    if area.is_empty() || loops.is_empty() || depth <= 0.0 {
        return Ok(None);
    }
    // The cubes reach a bit further than the depth round the area.
    let (mut low, mut high) = ([f64::MAX; 3], [f64::MIN; 3]);
    for &at in area {
        for corner in triangles[at as usize] {
            let point = points[corner as usize];
            for axis in 0..3 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
    }
    let mut step = depth / ACROSS;
    let corners_for = |step: f64| -> [usize; 3] {
        std::array::from_fn(|axis| {
            ((high[axis] - low[axis] + 2.0 * (depth + 3.0 * step)) / step).ceil() as usize + 1
        })
    };
    let mut count = corners_for(step);
    while count.iter().product::<usize>() > MOST_CORNERS {
        step *= 1.2;
        count = corners_for(step);
    }
    if step > ROUGHEST * depth {
        return Ok(None);
    }
    let grid = Grid {
        origin: low.map(|value| value - depth - 3.0 * step),
        step,
        count,
    };
    // Near the grid, in single precision, from its origin.
    let near = |point: Point| sub(point, grid.origin).map(|value| value as f32);
    let mut list: Vec<[[f32; 3]; 3]> = Vec::new();
    let mut is_painted: Vec<bool> = Vec::new();
    let mut in_area = vec![false; triangles.len()];
    for &at in area {
        in_area[at as usize] = true;
    }
    let mut area_list = Vec::new();
    for (at, triangle) in triangles.iter().enumerate() {
        if !is_left[at] {
            continue;
        }
        let corners = triangle.map(|corner| near(points[corner as usize]));
        list.push(corners);
        is_painted.push(in_area[at]);
        if in_area[at] {
            area_list.push(corners);
        }
    }
    let whole = Tree::new(&list, &progress.part(0.0, 0.2))?;
    let painted = Tree::new(&area_list, &progress.part(0.2, 0.25))?;
    drop(list);
    drop(area_list);

    // How far each corner is under the depth: below zero between the outside
    // and the depth, or outside the part; above zero deeper inside. Corners
    // that are far from the area aren't needed.
    let reach = (depth + 2.0 * step) as f32;
    let depth32 = depth as f32;
    let values = in_parallel(grid.total(), &progress.part(0.25, 0.85), |index| {
        let spot = grid.spot(index).map(|value| value as f32);
        if painted.nearest_within(spot, reach * reach, 0.0).is_none() {
            return f32::NAN;
        }
        let Some(nearest) = whole.nearest(spot) else {
            return f32::NAN;
        };
        let way = [
            nearest.point[0] - spot[0],
            nearest.point[1] - spot[1],
            nearest.point[2] - spot[2],
        ];
        let far = (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt();
        // Only a corner as deep as the depth needs to know whether it is
        // inside, which takes longer to find out.
        if far < depth32 || whole.winding(spot) > 0.5 {
            far - depth32
        } else {
            -(far + depth32)
        }
    })?;
    progress.part(0.85, 0.9).at(0, 1)?;

    // Every side of a cube where the corners change, with the spot where the
    // value is zero along it.
    let strides = grid.strides();
    let cells_of = |corner: usize, axis: usize| -> Option<[usize; 4]> {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let place = grid.place(corner);
        if place[u] == 0 || place[v] == 0 {
            return None;
        }
        Some([
            corner,
            corner - strides[u],
            corner - strides[u] - strides[v],
            corner - strides[v],
        ])
    };
    let mut sums: FxHashMap<usize, (Point, f64)> = FxHashMap::default();
    // Sides that become squares: the corner, the direction, and whether the
    // deeper end is the far one.
    let mut squares: Vec<(usize, usize, bool)> = Vec::new();
    for corner in 0..grid.total() {
        let here = values[corner];
        if here.is_nan() {
            continue;
        }
        let place = grid.place(corner);
        for axis in 0..3 {
            if place[axis] + 1 >= grid.count[axis] {
                continue;
            }
            let there = values[corner + strides[axis]];
            if there.is_nan() || (here >= 0.0) == (there >= 0.0) {
                continue;
            }
            let Some(cells) = cells_of(corner, axis) else {
                continue;
            };
            let share = f64::from(here / (here - there));
            let mut spot = grid.spot(corner);
            spot[axis] += share * grid.step;
            for cell in cells {
                let sum = sums.entry(cell).or_insert(([0.0; 3], 0.0));
                sum.0 = add(sum.0, spot);
                sum.1 += 1.0;
            }
            let spot = spot.map(|value| value as f32);
            let is_under_area = whole
                .nearest(spot)
                .is_some_and(|nearest| is_painted[nearest.triangle as usize]);
            if is_under_area {
                squares.push((corner, axis, there >= 0.0));
            }
        }
    }
    if squares.is_empty() {
        return Ok(None);
    }

    // One point for each cube, where the spots on its sides are on average,
    // kept inside the cube.
    let mut number: FxHashMap<usize, u32> = FxHashMap::default();
    let mut new_points: Vec<Point> = Vec::new();
    let mut point_of = |cell: usize, new_points: &mut Vec<Point>| -> u32 {
        *number.entry(cell).or_insert_with(|| {
            let (sum, count) = sums[&cell];
            let start = grid.spot(cell);
            let average = scale(sum, 1.0 / count);
            let kept: Point = std::array::from_fn(|axis| {
                average[axis].clamp(
                    start[axis] + EDGE * grid.step,
                    start[axis] + (1.0 - EDGE) * grid.step,
                )
            });
            new_points.push(add(kept, grid.origin));
            base + new_points.len() as u32 - 1
        })
    };
    let mut faces: Vec<[u32; 3]> = Vec::new();
    for &(corner, axis, deeper_ahead) in &squares {
        let Some(cells) = cells_of(corner, axis) else {
            continue;
        };
        let mut ring = cells.map(|cell| point_of(cell, &mut new_points));
        // Round the side this way, the square faces along it.
        if !deeper_ahead {
            ring.reverse();
        }
        let at = |corner: u32| new_points[(corner - base) as usize];
        // Two triangles, across the shorter middle.
        if distance(at(ring[0]), at(ring[2])) <= distance(at(ring[1]), at(ring[3])) {
            faces.push([ring[0], ring[1], ring[2]]);
            faces.push([ring[0], ring[2], ring[3]]);
        } else {
            faces.push([ring[1], ring[2], ring[3]]);
            faces.push([ring[1], ring[3], ring[0]]);
        }
    }

    // The edges of the inner side, turned round so that they go the same way
    // as the edges of the area.
    let Some(edges) = edges_of(&faces) else {
        return Ok(None);
    };
    if edges.len() != loops.len() {
        return Ok(None);
    }
    let at = |corner: u32| -> Point {
        if corner >= base {
            new_points[(corner - base) as usize]
        } else {
            points[corner as usize]
        }
    };
    // Each edge of the area goes with the inner edge nearest to it.
    let mut taken = vec![false; edges.len()];
    for ring in loops {
        let samples: Vec<Point> = ring
            .iter()
            .step_by((ring.len() / 32).max(1))
            .map(|&corner| at(corner))
            .collect();
        let gap = |edge: &[u32]| -> f64 {
            samples
                .iter()
                .map(|&sample| {
                    edge.iter()
                        .map(|&corner| distance(sample, at(corner)))
                        .fold(f64::MAX, f64::min)
                })
                .sum::<f64>()
        };
        let best = (0..edges.len())
            .filter(|&k| !taken[k])
            .min_by(|&a, &b| gap(&edges[a]).total_cmp(&gap(&edges[b])));
        let Some(best) = best else {
            return Ok(None);
        };
        taken[best] = true;
        faces.extend(strip(ring, &edges[best], &at));
    }
    Ok(Some((new_points, faces)))
}

/// The edges of a surface as closed loops, each going round the other way to
/// its triangles. `None` if the surface isn't a clean sheet, as where three
/// triangles share a side or two edges touch at a point.
fn edges_of(faces: &[[u32; 3]]) -> Option<Vec<Vec<u32>>> {
    let mut sides: FxHashMap<[u32; 2], u32> = FxHashMap::default();
    for face in faces {
        if face[0] == face[1] || face[1] == face[2] || face[2] == face[0] {
            return None;
        }
        for k in 0..3 {
            let side = [face[k], face[(k + 1) % 3]];
            if sides.insert(side, 1).is_some() {
                return None;
            }
        }
    }
    // Each edge side, from its end to its start, keyed by the end.
    let mut next: FxHashMap<u32, u32> = FxHashMap::default();
    for &[a, b] in sides.keys() {
        if sides.contains_key(&[b, a]) {
            continue;
        }
        if next.insert(b, a).is_some() {
            return None;
        }
    }
    let mut loops = Vec::new();
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut done: FxHashMap<u32, ()> = FxHashMap::default();
    for start in starts {
        if done.contains_key(&start) {
            continue;
        }
        let mut ring = Vec::new();
        let mut at = start;
        loop {
            if done.insert(at, ()).is_some() {
                return None;
            }
            ring.push(at);
            at = *next.get(&at)?;
            if at == start {
                break;
            }
        }
        loops.push(ring);
    }
    Some(loops)
}

/// Triangles between an edge of an area and an inner edge that goes the same
/// way, facing out of the piece that the area belongs to. Each step goes on along the edge whose next
/// point makes the shorter side.
pub(super) fn strip(outer: &[u32], inner: &[u32], at: &impl Fn(u32) -> Point) -> Vec<[u32; 3]> {
    let (m, n) = (outer.len(), inner.len());
    let start = (0..n)
        .min_by(|&a, &b| {
            distance(at(outer[0]), at(inner[a])).total_cmp(&distance(at(outer[0]), at(inner[b])))
        })
        .unwrap_or(0);
    let outer_at = |i: usize| outer[i % m];
    let inner_at = |j: usize| inner[(start + j) % n];
    let mut faces = Vec::with_capacity(m + n);
    let (mut i, mut j) = (0, 0);
    while i < m || j < n {
        let go_outer = if i == m {
            false
        } else if j == n {
            true
        } else {
            distance(at(outer_at(i + 1)), at(inner_at(j)))
                <= distance(at(outer_at(i)), at(inner_at(j + 1)))
        };
        if go_outer {
            faces.push([outer_at(i + 1), outer_at(i), inner_at(j)]);
            i += 1;
        } else {
            faces.push([outer_at(i), inner_at(j), inner_at(j + 1)]);
            j += 1;
        }
    }
    faces
}
