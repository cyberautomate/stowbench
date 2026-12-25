//! Closes the outline of a hole with triangles.

use crate::check::{cross, dot, minus};

type Point = [f64; 3];

/// Outlines with more corners than this take a quicker way that looks for less.
const MOST_FOR_BEST: usize = 250;

/// How to close an outline. The numbers are positions in it.
#[derive(Debug, PartialEq)]
pub(crate) enum Fill {
    Triangles(Vec<[usize; 3]>),
    /// Join every side to a new point in the middle.
    Middle,
}

/// Closes an outline with triangles that go around it in the same direction.
/// `is_taken` says whether two of its corners are joined by an edge already. A
/// new edge there would be shared by too many triangles.
pub(crate) fn fill(outline: &[Point], is_taken: impl Fn(usize, usize) -> bool) -> Fill {
    let triangles = if outline.len() <= MOST_FOR_BEST {
        smallest(outline, is_taken)
    } else {
        cut_corners(outline, is_taken)
    };
    triangles.map_or(Fill::Middle, Fill::Triangles)
}

/// Twice the area of a triangle, as a direction.
fn facing(a: Point, b: Point, c: Point) -> Point {
    cross(minus(b, a), minus(c, a))
}

/// Finds the triangles with the smallest total area. For a flat outline, those
/// never overlap or stick out.
fn smallest(outline: &[Point], is_taken: impl Fn(usize, usize) -> bool) -> Option<Vec<[usize; 3]>> {
    let count = outline.len();
    let size = outline
        .iter()
        .map(|&point| minus(point, outline[0]))
        .map(|way| dot(way, way))
        .fold(0.0, f64::max);
    let cost = |i: usize, k: usize, j: usize| {
        let [a, b, c] = [i, k, j].map(|at| outline[at]);
        let area = dot(facing(a, b, c), facing(a, b, c)).sqrt();
        let sides = [minus(b, a), minus(c, b), minus(a, c)].map(|side| dot(side, side));
        // Prefer short edges if the area is the same. A triangle without area
        // is a last resort.
        let flat = if area > 0.0 { 0.0 } else { size * 1e3 };
        area + sides.iter().sum::<f64>() * 1e-6 + flat
    };
    // The best way to close the outline between two corners, and the third
    // corner of the triangle on the line between them.
    let mut best = vec![(0.0, 0); count * count];
    for length in 2..count {
        for i in 0..count - length {
            let j = i + length;
            let is_side = i == 0 && j == count - 1;
            best[i * count + j] = if !is_side && is_taken(i, j) {
                (f64::INFINITY, 0)
            } else {
                (i + 1..j)
                    .map(|k| {
                        let rest = best[i * count + k].0 + best[k * count + j].0;
                        (rest + cost(i, k, j), k)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))?
            };
        }
    }
    if !best[count - 1].0.is_finite() {
        return None;
    }
    let mut triangles = Vec::with_capacity(count - 2);
    let mut waiting = vec![(0, count - 1)];
    while let Some((i, j)) = waiting.pop() {
        if j - i < 2 {
            continue;
        }
        let k = best[i * count + j].1;
        triangles.push([i, k, j]);
        waiting.extend([(i, k), (k, j)]);
    }
    Some(triangles)
}

/// Looks at the outline from the front, and cuts off one corner after another.
fn cut_corners(
    outline: &[Point],
    is_taken: impl Fn(usize, usize) -> bool,
) -> Option<Vec<[usize; 3]>> {
    let front =
        outline
            .iter()
            .zip(outline.iter().cycle().skip(1))
            .fold([0.0; 3], |sum, (&a, &b)| {
                let part = cross(minus(a, outline[0]), minus(b, outline[0]));
                std::array::from_fn(|axis| sum[axis] + part[axis])
            });
    // Leave out the direction that it faces most.
    let away = (0..3).max_by(|&a, &b| front[a].abs().total_cmp(&front[b].abs()))?;
    let (x, y) = ((away + 1) % 3, (away + 2) % 3);
    let turn = front[away].signum();
    let flat: Vec<[f64; 2]> = outline.iter().map(|p| [p[x], p[y]]).collect();
    // Above zero if the way from a to b to c turns the same way as the whole.
    let bend = |a: usize, b: usize, c: usize| {
        let [a, b, c] = [a, b, c].map(|at| flat[at]);
        turn * ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
    };

    let count = outline.len();
    let mut next: Vec<usize> = (1..=count).map(|at| at % count).collect();
    let mut last: Vec<usize> = (0..count).map(|at| (at + count - 1) % count).collect();
    // Only corners that bend inward can be in the way, and cutting others off
    // never makes one of those.
    let mut inward: Vec<usize> = (0..count)
        .filter(|&at| bend(last[at], at, next[at]) <= 0.0)
        .collect();
    let mut triangles = Vec::with_capacity(count - 2);
    let mut left = count;
    let mut at = 0;
    let mut misses = 0;
    while left > 3 {
        if misses > left {
            return None;
        }
        let (a, c) = (last[at], next[at]);
        let is_free = bend(a, at, c) > 0.0
            && !is_taken(a, c)
            && !inward.iter().any(|&other| {
                other != a
                    && other != at
                    && other != c
                    && bend(a, at, other) >= 0.0
                    && bend(at, c, other) >= 0.0
                    && bend(c, a, other) >= 0.0
            });
        if !is_free {
            misses += 1;
            at = c;
            continue;
        }
        misses = 0;
        triangles.push([a, at, c]);
        next[a] = c;
        last[c] = a;
        left -= 1;
        inward.retain(|&other| {
            other != at
                && (other != a && other != c || bend(last[other], other, next[other]) <= 0.0)
        });
        // Skip one, so that the triangles don't all meet at one corner.
        at = next[c];
    }
    triangles.push([last[at], at, next[at]]);
    Some(triangles)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(outline: &[Point], triangles: &[[usize; 3]]) -> f64 {
        // Only the part that faces up counts, so an overlap makes it larger.
        let areas = triangles
            .iter()
            .map(|t| facing(outline[t[0]], outline[t[1]], outline[t[2]])[2]);
        areas.map(f64::abs).sum::<f64>() / 2.0
    }

    /// A star with this many points, so half of its corners bend inward.
    fn star(points: usize) -> (Vec<Point>, f64) {
        let outline: Vec<Point> = (0..points * 2)
            .map(|at| {
                let angle = at as f64 / points as f64 * std::f64::consts::PI;
                let reach = if at % 2 == 0 { 10.0 } else { 4.0 };
                [reach * angle.cos(), reach * angle.sin(), 0.0]
            })
            .collect();
        let piece = 40.0 * (std::f64::consts::PI / points as f64).sin() / 2.0;
        (outline, piece * points as f64 * 2.0)
    }

    #[test]
    fn stays_inside_an_outline_with_dents() {
        for points in [5, 40, 400] {
            let (outline, expected) = star(points);
            let Fill::Triangles(triangles) = fill(&outline, |_, _| false) else {
                panic!("a star can be closed");
            };
            assert_eq!(triangles.len(), outline.len() - 2);
            let found = area(&outline, &triangles);
            assert!((found - expected).abs() < 1e-6, "{found} {expected}");
            // The same direction as the outline.
            for [a, b, c] in triangles {
                assert!(facing(outline[a], outline[b], outline[c])[2] > 0.0);
            }
        }
    }

    #[test]
    fn avoids_edges_that_are_there_already() {
        let square = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let is = |i: usize, j: usize, a, b| (i.min(j), i.max(j)) == (a, b);
        let Fill::Triangles(triangles) = fill(&square, |i, j| is(i, j, 0, 2)) else {
            panic!("the other way is free");
        };
        assert!(triangles.iter().all(|t| t.contains(&1) && t.contains(&3)));
        let both = fill(&square, |i, j| is(i, j, 0, 2) || is(i, j, 1, 3));
        assert_eq!(both, Fill::Middle);
    }
}
