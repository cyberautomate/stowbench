//! Answers questions about a whole surface without looking at every triangle:
//! whether a spot is inside, and what is nearest to it.

use crate::progress::{Cancelled, Progress};

type Point = [f32; 3];
type Triangle = [Point; 3];

/// Groups with this many triangles are not divided further.
const SMALL: usize = 8;
/// A group counts as one far triangle from this many times its own size away.
const FAR: f32 = 2.5;

/// Triangles in groups, in smaller groups inside those, and so on.
pub(crate) struct Tree {
    /// A group comes right before everything inside it.
    groups: Vec<Group>,
    /// Sorted so that each group is one stretch.
    triangles: Vec<Triangle>,
    /// The position that each triangle had in the original list.
    original: Vec<u32>,
}

struct Group {
    min: Point,
    max: Point,
    /// The middle of the surface.
    center: Point,
    /// All its triangles are within this distance from the center.
    radius: f32,
    /// The directions the triangles face, times their areas, added up.
    facing: Point,
    first: u32,
    end: u32,
    /// The next group that is not inside this one.
    next: u32,
}

/// The spot on a surface that is nearest to another spot.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Nearest {
    /// The position of the triangle in the original list.
    pub triangle: u32,
    pub corners: Triangle,
    pub point: Point,
}

impl Tree {
    pub fn new(triangles: &[Triangle], progress: &Progress) -> Result<Self, Cancelled> {
        let mut order: Vec<(u32, Point)> = triangles
            .iter()
            .enumerate()
            .map(|(index, triangle)| (index as u32, middle(triangle)))
            .collect();
        let mut groups: Vec<Group> = Vec::with_capacity(triangles.len() / 2 + 1);
        // Each entry is a stretch that needs a group.
        let mut waiting = vec![(0, order.len())];
        while let Some((first, end)) = waiting.pop() {
            progress.step(groups.len(), triangles.len() / 2)?;
            let members = &mut order[first..end];
            let own = members.iter().map(|&(index, _)| &triangles[index as usize]);
            groups.push(Group::around(own, first as u32, end as u32));
            if members.len() <= SMALL {
                continue;
            }
            // Divide it across its longest side.
            let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
            for (_, point) in members.iter() {
                min = std::array::from_fn(|axis| min[axis].min(point[axis]));
                max = std::array::from_fn(|axis| max[axis].max(point[axis]));
            }
            let size = minus(max, min);
            let axis = (0..3).max_by(|&a, &b| size[a].total_cmp(&size[b]));
            let axis = axis.unwrap_or_default();
            let half = members.len() / 2;
            members.select_nth_unstable_by(half, |a, b| a.1[axis].total_cmp(&b.1[axis]));
            waiting.push((first + half, end));
            waiting.push((first, first + half));
        }
        // Going backward, the groups after a group are known already.
        for index in (0..groups.len()).rev() {
            let is_divided = groups[index].end - groups[index].first > SMALL as u32;
            groups[index].next = if is_divided {
                let second = groups[index + 1].next;
                groups[second as usize].next
            } else {
                index as u32 + 1
            };
        }
        Ok(Self {
            groups,
            triangles: order
                .iter()
                .map(|&(index, _)| triangles[index as usize])
                .collect(),
            original: order.into_iter().map(|(index, _)| index).collect(),
        })
    }

    /// All triangles, with neighbours close to each other.
    pub fn sorted(&self) -> &[Triangle] {
        &self.triangles
    }

    /// How much of the view from a spot is the inside of the surface: 1 if it
    /// is inside a closed surface, and 0 if it is outside.
    ///
    /// With a hole it is something in between. That makes it useful for
    /// damaged models: half is a good place for the missing surface.
    /// See Barill and others, "Fast Winding Numbers for Soups and Clouds".
    pub fn winding(&self, spot: Point) -> f32 {
        let mut total = 0.0_f32;
        let mut index = 0;
        while let Some(group) = self.groups.get(index) {
            let way = minus(group.center, spot);
            let distance = dot(way, way).sqrt();
            if distance > group.radius * FAR {
                if distance > 0.0 {
                    total += dot(group.facing, way) / (distance * distance * distance);
                }
                index = group.next as usize;
                continue;
            }
            if group.end - group.first <= SMALL as u32 {
                for triangle in &self.triangles[group.first as usize..group.end as usize] {
                    total += view(triangle, spot);
                }
            }
            index += 1;
        }
        total / (4.0 * std::f32::consts::PI)
    }

    /// Finds the first triangle that a line goes through, before a distance.
    /// Returns its position in the original list, with how far it is along the
    /// line, and where the line meets it. See [`through`].
    pub fn first_hit(
        &self,
        start: [f64; 3],
        direction: [f64; 3],
        limit: f64,
    ) -> Option<(u32, f64, [f64; 2])> {
        let mut limit = limit;
        let mut best = None;
        // See `nearest_within`.
        let mut waiting = [(0.0, 0); 64];
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let (distance, index) = waiting[count];
            if distance >= limit {
                continue;
            }
            let Some(group) = self.groups.get(index) else {
                continue;
            };
            if group.end - group.first > SMALL as u32 {
                let first = index + 1;
                let second = self.groups[first].next as usize;
                let enter = |at: usize| self.groups[at].enter(start, direction);
                let mut halves = [first, second].map(|at| (enter(at), at));
                if halves[0].0 < halves[1].0 {
                    halves.reverse();
                }
                waiting[count..count + 2].copy_from_slice(&halves);
                count += 2;
                continue;
            }
            for at in group.first as usize..group.end as usize {
                let corners = self.triangles[at].map(|corner| corner.map(f64::from));
                if let Some((distance, along)) = through(corners, start, direction)
                    && distance < limit
                {
                    limit = distance;
                    best = Some((self.original[at], distance, along));
                }
            }
        }
        best
    }

    /// Returns `None` only if there are no triangles.
    pub fn nearest(&self, spot: Point) -> Option<Nearest> {
        self.nearest_within(spot, f32::INFINITY, 0.0)
    }

    /// Looks for something nearer than a distance. Stops early if it finds
    /// something that is near enough. Both are the squares of distances.
    pub fn nearest_within(&self, spot: Point, limit: f32, enough: f32) -> Option<Nearest> {
        let mut best = None;
        let mut limit = limit;
        // The nearer half first, so that most of the other can be skipped.
        // A list of a fixed size, because asking for memory is slow. Every
        // level adds one, and halving gives far fewer levels than this.
        let mut waiting = [(0.0, 0); 64];
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let (distance, index) = waiting[count];
            if distance >= limit {
                continue;
            }
            let Some(group) = self.groups.get(index) else {
                continue;
            };
            if group.end - group.first > SMALL as u32 {
                let first = index + 1;
                let second = self.groups[first].next as usize;
                let mut halves = [first, second].map(|at| (self.groups[at].distance(spot), at));
                if halves[0].0 < halves[1].0 {
                    halves.reverse();
                }
                waiting[count..count + 2].copy_from_slice(&halves);
                count += 2;
                continue;
            }
            for at in group.first as usize..group.end as usize {
                let point = nearest_on(&self.triangles[at], spot);
                let way = minus(point, spot);
                let distance = dot(way, way);
                if distance < limit {
                    limit = distance;
                    best = Some(Nearest {
                        triangle: self.original[at],
                        corners: self.triangles[at],
                        point,
                    });
                    if distance <= enough {
                        return best;
                    }
                }
            }
        }
        best
    }
}

impl Group {
    fn around<'a>(
        triangles: impl Iterator<Item = &'a Triangle> + Clone,
        first: u32,
        end: u32,
    ) -> Self {
        let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
        let mut facing = [0.0_f32; 3];
        let mut center = [0.0_f32; 3];
        let mut area = 0.0_f32;
        for triangle in triangles.clone() {
            let [a, b, c] = *triangle;
            let across = cross(minus(b, a), minus(c, a)).map(|value| value / 2.0);
            let own = dot(across, across).sqrt();
            let middle = middle(triangle);
            area += own;
            for axis in 0..3 {
                facing[axis] += across[axis];
                center[axis] += middle[axis] * own;
                for corner in triangle {
                    min[axis] = min[axis].min(corner[axis]);
                    max[axis] = max[axis].max(corner[axis]);
                }
            }
        }
        let center: Point = std::array::from_fn(|axis| {
            let center = center[axis] / area;
            // Without area, or with a rounding error
            if center >= min[axis] && center <= max[axis] {
                center
            } else {
                min[axis] / 2.0 + max[axis] / 2.0
            }
        });
        let radius = triangles.flatten().map(|&corner| {
            let way = minus(corner, center);
            dot(way, way)
        });
        Self {
            min,
            max,
            center,
            radius: radius.fold(0.0, f32::max).sqrt(),
            facing,
            first,
            end,
            next: 0,
        }
    }

    /// How far along a line it enters the box around the group. This is
    /// infinite if it doesn't.
    fn enter(&self, start: [f64; 3], direction: [f64; 3]) -> f64 {
        let (mut enter, mut leave) = (0.0_f64, f64::INFINITY);
        for axis in 0..3 {
            let (min, max) = (f64::from(self.min[axis]), f64::from(self.max[axis]));
            // A little larger, because of rounding
            let margin = (max.abs() + min.abs()) * 1e-9;
            let (min, max) = (min - margin - start[axis], max + margin - start[axis]);
            if direction[axis] == 0.0 {
                if min > 0.0 || max < 0.0 {
                    return f64::INFINITY;
                }
                continue;
            }
            let (one, other) = (min / direction[axis], max / direction[axis]);
            enter = enter.max(one.min(other));
            leave = leave.min(one.max(other));
        }
        if enter <= leave { enter } else { f64::INFINITY }
    }

    /// The square of the distance to the box around the group.
    fn distance(&self, spot: Point) -> f32 {
        let way: Point = std::array::from_fn(|axis| {
            (self.min[axis] - spot[axis])
                .max(spot[axis] - self.max[axis])
                .max(0.0)
        });
        dot(way, way)
    }
}

/// How large a triangle looks from a spot, as a part of a sphere around it
/// with a radius of one. Negative if its front is seen.
fn view(triangle: &Triangle, spot: Point) -> f32 {
    // Precise, because a rounding error could put the spot on the other side.
    let [a, b, c] = triangle.map(|corner| {
        let way: [f64; 3] =
            std::array::from_fn(|axis| f64::from(corner[axis]) - f64::from(spot[axis]));
        way
    });
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let [la, lb, lc] = [a, b, c].map(|way| dot(way, way).sqrt());
    let volume = a[0] * (b[1] * c[2] - b[2] * c[1])
        + a[1] * (b[2] * c[0] - b[0] * c[2])
        + a[2] * (b[0] * c[1] - b[1] * c[0]);
    let below = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
    (2.0 * volume.atan2(below)) as f32
}

/// Where a line goes through a triangle: how far along the line, and where on
/// the triangle, as in [`crate::color::Target`]. See Möller and Trumbore,
/// "Fast, Minimum Storage Ray/Triangle Intersection".
pub(crate) fn through(
    [a, b, c]: [[f64; 3]; 3],
    start: [f64; 3],
    direction: [f64; 3],
) -> Option<(f64, [f64; 2])> {
    // Without this, a line could slip through between two triangles.
    const MARGIN: f64 = 1e-9;
    let (ab, ac) = (minus_f64(b, a), minus_f64(c, a));
    let across = cross_f64(direction, ac);
    let size = dot_f64(ab, across);
    if size == 0.0 {
        return None;
    }
    let from = minus_f64(start, a);
    let first = dot_f64(from, across) / size;
    if !(-MARGIN..=1.0 + MARGIN).contains(&first) {
        return None;
    }
    let other = cross_f64(from, ab);
    let second = dot_f64(direction, other) / size;
    if second < -MARGIN || first + second > 1.0 + MARGIN {
        return None;
    }
    let distance = dot_f64(ac, other) / size;
    (distance > 0.0).then_some((distance, [first, second]))
}

/// The spot on a triangle that is nearest to another spot.
pub(crate) fn nearest_on(&[a, b, c]: &Triangle, spot: Point) -> Point {
    let (ab, ac) = (minus(b, a), minus(c, a));
    let up = cross(ab, ac);
    let size = dot(up, up);
    let from = minus(spot, a);
    if size > 0.0 {
        let along = dot(cross(from, ac), up) / size;
        let beside = dot(cross(ab, from), up) / size;
        if along >= 0.0 && beside >= 0.0 && along + beside <= 1.0 {
            return std::array::from_fn(|axis| a[axis] + ab[axis] * along + ac[axis] * beside);
        }
    }
    let on_side = |from: Point, to: Point| -> (f32, Point) {
        let way = minus(to, from);
        let length = dot(way, way);
        let share = if length > 0.0 {
            (dot(minus(spot, from), way) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let point = std::array::from_fn(|axis| from[axis] + way[axis] * share);
        let rest = minus(point, spot);
        (dot(rest, rest), point)
    };
    let sides = [on_side(a, b), on_side(b, c), on_side(c, a)];
    let nearest = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
    nearest.map_or(a, |(_, point)| point)
}

fn middle([a, b, c]: &Triangle) -> Point {
    std::array::from_fn(|axis| (a[axis] + b[axis] + c[axis]) / 3.0)
}

pub(crate) fn minus(a: Point, b: Point) -> Point {
    std::array::from_fn(|axis| a[axis] - b[axis])
}

pub(crate) fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn minus_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot_f64(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ball with a radius of one around zero.
    fn ball(steps: usize) -> Vec<Triangle> {
        let at = |ring: usize, step: usize| {
            let down = ring as f32 / steps as f32 * std::f32::consts::PI;
            let around = (step % (2 * steps)) as f32 / steps as f32 * std::f32::consts::PI;
            [
                down.sin() * around.cos(),
                down.sin() * around.sin(),
                down.cos(),
            ]
        };
        let mut triangles = Vec::new();
        for ring in 0..steps {
            for step in 0..2 * steps {
                let (a, b) = (at(ring, step), at(ring + 1, step));
                let (c, d) = (at(ring + 1, step + 1), at(ring, step + 1));
                triangles.extend([[a, b, c], [a, c, d]]);
            }
        }
        triangles
    }

    fn spots() -> impl Iterator<Item = Point> {
        let mut random = 5_u32;
        std::iter::repeat_with(move || {
            [0; 3].map(|_| {
                random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (random >> 16) as f32 / 65536.0 * 3.0 - 1.5
            })
        })
        .take(500)
    }

    #[test]
    fn a_closed_surface_has_a_clear_inside() {
        let tree = Tree::new(&ball(40), &Progress::default()).unwrap();
        for spot in spots() {
            let distance = dot(spot, spot).sqrt();
            if (distance - 1.0).abs() > 0.01 {
                let expected = if distance < 1.0 { 1.0 } else { 0.0 };
                let found = tree.winding(spot);
                assert!((found - expected).abs() < 0.05, "{found} at {distance}");
            }
        }
    }

    #[test]
    fn groups_give_the_same_first_hit_as_all_triangles() {
        let triangles = ball(20);
        let tree = Tree::new(&triangles, &Progress::default()).unwrap();
        let mut hits = 0;
        for (start, end) in spots().zip(spots().skip(7)) {
            let start = start.map(|value| f64::from(value) * 2.0);
            let direction = minus_f64(end.map(f64::from), start);
            let all = triangles.iter().filter_map(|triangle| {
                let corners = triangle.map(|corner| corner.map(f64::from));
                Some(through(corners, start, direction)?.0)
            });
            let found = tree.first_hit(start, direction, f64::INFINITY);
            let expected = all.fold(f64::INFINITY, f64::min);
            assert_eq!(found.map_or(f64::INFINITY, |(_, far, _)| far), expected);
            hits += usize::from(found.is_some());
        }
        assert!((50..450).contains(&hits), "{hits}");
    }

    #[test]
    fn groups_give_the_same_nearest_spot_as_all_triangles() {
        let triangles = ball(20);
        let tree = Tree::new(&triangles, &Progress::default()).unwrap();
        for spot in spots() {
            let length = |point| {
                let way = minus(point, spot);
                dot(way, way)
            };
            let found = length(tree.nearest(spot).unwrap().point);
            let all = triangles.iter().map(|t| length(nearest_on(t, spot)));
            assert_eq!(found, all.fold(f32::MAX, f32::min));
        }
    }
}
