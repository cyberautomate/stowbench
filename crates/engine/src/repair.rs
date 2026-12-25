//! Fixes the problems that the mesh check finds, close to where they are.

use rustc_hash::{FxHashMap, FxHashSet};

use crate::check::{Joined, NARROW, NONE, Surface, dot, minus};
use crate::fill::{Fill, fill};
use crate::model::Mesh;
use crate::paint::{FilamentNumber, Paint};
use crate::progress::{Cancelled, Progress};

/// Corners at the edge of a hole that are closer than the size of the mesh
/// times this are joined. That is a hundredth of a millimetre for a model of
/// 10 cm.
const JOIN: f64 = 1e-4;
/// A sheet that sticks out of the surface is removed if it is a smaller part
/// of the surface than this.
const SMALL_FLAP: f64 = 0.01;
/// Fixing one thing can uncover another.
const MOST_ROUNDS: usize = 3;

/// A mesh that is being repaired.
struct Work {
    mesh: Mesh,
    paint: Option<Paint>,
    is_changed: bool,
}

/// An edge without its direction.
fn edge([a, b]: [u32; 2]) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

fn sides([a, b, c]: [u32; 3]) -> [[u32; 2]; 3] {
    [[a, b], [b, c], [c, a]]
}

/// Takes a triangle out of the lists for its edges.
fn forget(at_edge: &mut FxHashMap<[u32; 2], Vec<u32>>, triangles: &[[u32; 3]], index: u32) {
    for side in sides(triangles[index as usize]) {
        if let Some(there) = at_edge.get_mut(&edge(side)) {
            there.retain(|&other| other != index);
        }
    }
}

/// Repairs a mesh, after leaving out some of its triangles. Returns `None` if
/// there was nothing to do.
pub(crate) fn repair(
    mesh: &Mesh,
    paint: Option<&Paint>,
    leave_out: &[u32],
    progress: &Progress,
) -> Result<Option<(Mesh, Option<Paint>)>, Cancelled> {
    let mut work = Work {
        mesh: mesh.clone(),
        paint: paint.cloned(),
        is_changed: false,
    };
    if !leave_out.is_empty() {
        let mut keep = vec![true; mesh.triangles().len()];
        for &triangle in leave_out {
            keep[triangle as usize] = false;
        }
        work.keep(&keep);
    }
    for round in 0..MOST_ROUNDS {
        let share = |step: usize| (round * 6 + step) as f32 / (MOST_ROUNDS * 6) as f32;
        let step = |at: usize| progress.part(share(at), share(at + 1));
        work.join_corners(&step(0))?;
        work.remove_extra(&step(1))?;
        work.remove_empty(&step(2))?;
        work.turn(&step(3))?;
        if !work.close_holes(&step(4))? {
            break;
        }
        // An outline with three corners in a row gets a triangle without area.
        work.remove_empty(&step(5))?;
        work.turn(&step(5))?;
    }
    if !work.is_changed || work.mesh.triangles().is_empty() {
        return Ok(None);
    }
    Ok(Some((work.mesh.without_loose_points(), work.paint)))
}

impl Work {
    /// Leaves out the triangles that are marked as false.
    fn keep(&mut self, keep: &[bool]) {
        if keep.iter().all(|&is_kept| is_kept) {
            return;
        }
        let triangles = self.mesh.triangles().iter().zip(keep);
        let triangles = triangles.filter_map(|(&triangle, &is_kept)| is_kept.then_some(triangle));
        self.mesh = self.mesh.with_triangles(triangles.collect());
        self.paint = self.paint.as_ref().map(|paint| paint.kept(keep));
        self.is_changed = true;
    }

    /// Makes corners that should meet the same point.
    fn join_corners(&mut self, progress: &Progress) -> Result<(), Cancelled> {
        let mut surface = Surface::new(&self.mesh);
        let (_, open, _) = surface.join(progress)?;
        // Stay well below the length of the edges, or the edges themselves
        // would disappear.
        let length = |&[a, b]: &[u32; 2]| {
            let way = minus(surface.point(a), surface.point(b));
            dot(way, way).sqrt()
        };
        let shortest = open.iter().map(length).fold(f64::MAX, f64::min);
        let size = self.mesh.bounds().map_or([0.0; 3], |bounds| bounds.size());
        let size = size.map(f64::from);
        let narrow = (shortest / 4.0 / dot(size, size).sqrt()).clamp(NARROW, JOIN);
        surface.close_narrow_gaps(&open, narrow, progress)?;
        let triangles = surface.triangles;
        if triangles != self.mesh.triangles() {
            self.mesh = self.mesh.with_triangles(triangles);
            self.is_changed = true;
        }
        // A triangle with two corners in one place joins nothing.
        let is_whole = |&[a, b, c]: &[u32; 3]| a != b && b != c && c != a;
        let keep: Vec<bool> = self.mesh.triangles().iter().map(is_whole).collect();
        self.keep(&keep);
        Ok(())
    }

    /// Where too many triangles share an edge, removes the ones that are there
    /// twice, and small sheets that stick out.
    fn remove_extra(&mut self, progress: &Progress) -> Result<(), Cancelled> {
        let surface = Surface::new(&self.mesh);
        let (_, _, shared) = surface.join(progress)?;
        if shared.is_empty() {
            return self.remove_flaps(progress);
        }
        let ends: FxHashSet<u32> = shared.iter().flat_map(|edge| edge.ends).collect();
        let mut same: FxHashMap<[u32; 3], Vec<u32>> = FxHashMap::default();
        for (index, &corners) in surface.triangles.iter().enumerate() {
            if corners
                .iter()
                .filter(|corner| ends.contains(corner))
                .count()
                >= 2
            {
                let mut sorted = corners;
                sorted.sort_unstable();
                same.entry(sorted).or_default().push(index as u32);
            }
        }
        let mut keep = vec![true; surface.triangles.len()];
        for (sorted, group) in same {
            // Two that face each other are a wall inside the model, so both
            // can go. Otherwise one stays.
            let is_forward = |&triangle: &u32| {
                let corners = surface.triangles[triangle as usize];
                (0..3).any(|turn| {
                    let turned: [u32; 3] = std::array::from_fn(|at| corners[(at + turn) % 3]);
                    turned == sorted
                })
            };
            let (forward, backward): (Vec<u32>, Vec<u32>) =
                group.iter().partition(|t| is_forward(t));
            if group.len() < 2 {
                continue;
            }
            for triangle in group {
                keep[triangle as usize] = false;
            }
            let stays = match forward.len().cmp(&backward.len()) {
                std::cmp::Ordering::Less => backward.first(),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => forward.first(),
            };
            if let Some(&triangle) = stays {
                keep[triangle as usize] = true;
            }
        }
        self.keep(&keep);
        self.remove_flaps(progress)
    }

    /// Removes small sheets that stick out of the surface, and flat ones that
    /// only hang on by a corner. Those are often left behind in a hole.
    fn remove_flaps(&mut self, progress: &Progress) -> Result<(), Cancelled> {
        let surface = Surface::new(&self.mesh);
        let (joints, open, _) = surface.join(progress)?;
        if open.is_empty() {
            return Ok(());
        }
        let open: FxHashSet<[u32; 2]> = open.into_iter().map(edge).collect();
        let mut sheets = joined_triangles(&joints);
        let is_flat = flat_sheets(&surface, &joints);
        #[derive(Default)]
        struct Sheet {
            area: f64,
            is_open: bool,
            is_flat: bool,
            shared: Vec<[u32; 2]>,
        }
        let mut found: FxHashMap<u32, Sheet> = FxHashMap::default();
        // How many triangles meet at each shared edge.
        let mut meet: FxHashMap<[u32; 2], usize> = FxHashMap::default();
        let mut total = 0.0;
        for triangle in 0..surface.triangles.len() as u32 {
            let sheet = found.entry(sheets.root(triangle)).or_default();
            let facing = surface.facing(triangle);
            let area = dot(facing, facing).sqrt();
            sheet.area += area;
            sheet.is_flat = is_flat[triangle as usize];
            total += area;
            for side in 3 * triangle..3 * triangle + 3 {
                if joints[side as usize] != NONE {
                    continue;
                }
                let edge = edge(surface.side(side));
                if open.contains(&edge) {
                    sheet.is_open = true;
                } else {
                    sheet.shared.push(edge);
                    *meet.entry(edge).or_default() += 1;
                }
            }
        }
        let mut flaps: Vec<(u32, Sheet)> = found
            .into_iter()
            .filter(|(_, sheet)| {
                let is_flap = !sheet.shared.is_empty() || sheet.is_flat;
                sheet.is_open && is_flap && sheet.area < SMALL_FLAP * total
            })
            .collect();
        // The sheets at each corner of those that hang on by a corner.
        let hanging: FxHashSet<u32> = flaps
            .iter()
            .filter(|(_, sheet)| sheet.shared.is_empty())
            .map(|(root, _)| *root)
            .collect();
        let mut corners: FxHashMap<u32, Vec<u32>> = FxHashMap::default();
        for is_first in [true, false] {
            for (index, triangle) in surface.triangles.iter().enumerate() {
                let root = sheets.root(index as u32);
                for &corner in triangle {
                    if is_first && hanging.contains(&root) {
                        corners.entry(corner).or_default();
                    }
                    if !is_first
                        && let Some(there) = corners.get_mut(&corner)
                        && !there.contains(&root)
                    {
                        there.push(root);
                    }
                }
            }
        }
        let touching: FxHashSet<u32> = corners
            .into_values()
            .filter(|there| there.len() > 1)
            .flatten()
            .collect();
        flaps.retain(|(root, sheet)| !sheet.shared.is_empty() || touching.contains(root));
        // The smallest first, and always in the same order.
        flaps.sort_by(|a, b| a.1.area.total_cmp(&b.1.area).then(a.0.cmp(&b.0)));
        let mut gone: FxHashSet<u32> = FxHashSet::default();
        for (root, sheet) in flaps {
            // What stays must be joined well without it.
            if sheet.shared.iter().all(|edge| meet[edge] == 3) {
                for edge in &sheet.shared {
                    if let Some(count) = meet.get_mut(edge) {
                        *count -= 1;
                    }
                }
                gone.insert(root);
            }
        }
        let count = surface.triangles.len() as u32;
        let keep: Vec<bool> = (0..count)
            .map(|triangle| !gone.contains(&sheets.root(triangle)))
            .collect();
        self.keep(&keep);
        Ok(())
    }

    /// Removes triangles without area. Three corners in a row still join their
    /// neighbours, so the neighbour on the long side gets the middle corner.
    fn remove_empty(&mut self, progress: &Progress) -> Result<(), Cancelled> {
        progress.at(0, 1)?;
        let surface = Surface::new(&self.mesh);
        let count = surface.triangles.len() as u32;
        let mut waiting: Vec<u32> = (0..count)
            .filter(|&triangle| surface.is_empty(triangle))
            .collect();
        if waiting.is_empty() {
            return Ok(());
        }
        let mut triangles = self.mesh.triangles().to_vec();
        let mut keep = vec![true; triangles.len()];
        let involved: FxHashSet<u32> = waiting
            .iter()
            .flat_map(|&triangle| triangles[triangle as usize])
            .collect();
        let mut at_edge: FxHashMap<[u32; 2], Vec<u32>> = FxHashMap::default();
        for (index, &corners) in triangles.iter().enumerate() {
            if corners.iter().any(|corner| involved.contains(corner)) {
                for side in sides(corners) {
                    at_edge.entry(edge(side)).or_default().push(index as u32);
                }
            }
        }
        let facing = |corners: [u32; 3]| {
            let [a, b, c] = corners.map(|corner| surface.point(corner));
            crate::check::cross(minus(b, a), minus(c, a))
        };
        // Each one takes one step, or a few if several lie side by side.
        let mut steps_left = waiting.len() * 10 + 100;
        while let Some(empty) = waiting.pop() {
            // Nobody knows how many there will be.
            progress.step(steps_left, usize::MAX)?;
            let corners = triangles[empty as usize];
            if !keep[empty as usize] || facing(corners) != [0.0; 3] || steps_left == 0 {
                continue;
            }
            steps_left -= 1;
            // The long side is the one opposite the middle corner.
            let long = (0..3)
                .map(|at| [corners[at], corners[(at + 1) % 3], corners[(at + 2) % 3]])
                .max_by(|a, b| {
                    let length = |side: &[u32; 3]| {
                        let way = minus(surface.point(side[0]), surface.point(side[1]));
                        dot(way, way)
                    };
                    length(a).total_cmp(&length(b))
                });
            let Some([a, b, middle]) = long else {
                continue;
            };
            let others: Vec<u32> = at_edge[&edge([a, b])]
                .iter()
                .copied()
                .filter(|&other| other != empty)
                .collect();
            match *others {
                [] => {
                    forget(&mut at_edge, &triangles, empty);
                    keep[empty as usize] = false;
                }
                [other] => {
                    let theirs = triangles[other as usize];
                    let Some(turn) = (0..3).find(|&at| edge(sides(theirs)[at]) == edge([a, b]))
                    else {
                        continue;
                    };
                    let [p, q, far]: [u32; 3] = std::array::from_fn(|at| theirs[(at + turn) % 3]);
                    if far == middle {
                        // The same three points again, so both can go.
                        for index in [empty, other] {
                            forget(&mut at_edge, &triangles, index);
                            keep[index as usize] = false;
                        }
                        continue;
                    }
                    let is_taken = at_edge
                        .get(&edge([middle, far]))
                        .is_some_and(|there| !there.is_empty());
                    if is_taken {
                        continue;
                    }
                    forget(&mut at_edge, &triangles, empty);
                    forget(&mut at_edge, &triangles, other);
                    triangles[empty as usize] = [p, middle, far];
                    triangles[other as usize] = [middle, q, far];
                    for index in [empty, other] {
                        for side in sides(triangles[index as usize]) {
                            at_edge.entry(edge(side)).or_default().push(index);
                        }
                        waiting.push(index);
                    }
                    if let Some(paint) = &mut self.paint {
                        let filament = paint.spot(other as usize).main_filament();
                        for index in [empty, other] {
                            paint.set(index as usize, crate::paint::Spot::Whole(filament));
                        }
                    }
                    self.is_changed = true;
                }
                // Too many triangles meet here to know which one to change.
                _ => {}
            }
        }
        self.mesh = self.mesh.with_triangles(triangles);
        self.keep(&keep);
        Ok(())
    }

    /// Turns the triangles that face the wrong way.
    fn turn(&mut self, progress: &Progress) -> Result<(), Cancelled> {
        let surface = Surface::new(&self.mesh);
        let (joints, _, _) = surface.join(&progress.part(0.0, 0.5))?;
        let flipped = surface.shells(&joints, &progress.part(0.5, 1.0))?.flipped;
        if flipped.is_empty() {
            return Ok(());
        }
        let mut triangles = self.mesh.triangles().to_vec();
        for index in flipped {
            triangles[index as usize].swap(1, 2);
            if let Some(paint) = &mut self.paint {
                let spot = paint.spot(index as usize).turned_around();
                paint.set(index as usize, spot);
            }
        }
        self.mesh = self.mesh.with_triangles(triangles);
        self.is_changed = true;
        Ok(())
    }

    /// Returns true if any hole was closed.
    fn close_holes(&mut self, progress: &Progress) -> Result<bool, Cancelled> {
        let surface = Surface::new(&self.mesh);
        let (joints, open, _) = surface.join(&progress.part(0.0, 0.3))?;
        if open.is_empty() {
            return Ok(false);
        }
        let holes = surface.holes(&open, &progress.part(0.3, 0.4))?;
        let is_at_hole: FxHashSet<u32> = open.iter().flatten().copied().collect();
        // Edges between corners of holes. A new edge can't be in the same place.
        let mut taken: FxHashSet<[u32; 2]> = FxHashSet::default();
        // The triangle beside each edge of a hole.
        let mut beside: FxHashMap<[u32; 2], u32> = FxHashMap::default();
        for (index, &corners) in surface.triangles.iter().enumerate() {
            for (at, side) in sides(corners).into_iter().enumerate() {
                if side.iter().all(|end| is_at_hole.contains(end)) {
                    taken.insert(edge(side));
                    if joints[index * 3 + at] == NONE {
                        beside.insert(edge(side), index as u32);
                    }
                }
            }
        }
        let is_flat = flat_sheets(&surface, &joints);

        let mut points = self.mesh.points().to_vec();
        let mut triangles = self.mesh.triangles().to_vec();
        let before = triangles.len();
        let total = holes.len();
        for (index, hole) in holes.into_iter().enumerate() {
            progress.part(0.5, 1.0).at(index, total)?;
            let Some(outline) = outline(&hole.edges) else {
                continue;
            };
            // Closing a flat sheet would only add the same sheet again.
            if beside
                .get(&edge(hole.edges[0]))
                .is_some_and(|&t| is_flat[t as usize])
            {
                continue;
            }
            let places: Vec<[f64; 3]> = outline.iter().map(|&point| surface.point(point)).collect();
            let fill = fill(&places, |i, j| {
                taken.contains(&edge([outline[i], outline[j]]))
            });
            let new: Vec<[u32; 3]> = match fill {
                Fill::Triangles(new) => new.iter().map(|t| t.map(|at| outline[at])).collect(),
                Fill::Middle => {
                    let sum = places.iter().fold([0.0; 3], |sum, place| {
                        std::array::from_fn(|axis| sum[axis] + place[axis])
                    });
                    let middle = points.len() as u32;
                    points.push(sum.map(|value| (value / places.len() as f64) as f32));
                    let next = outline.iter().cycle().skip(1);
                    let around = outline.iter().zip(next);
                    around.map(|(&a, &b)| [a, b, middle]).collect()
                }
            };
            taken.extend(new.iter().flat_map(|&t| sides(t)).map(edge));
            if let Some(paint) = &mut self.paint {
                let color = |side: [u32; 2]| {
                    let triangle = *beside.get(&edge(side))?;
                    Some(paint.spot(triangle as usize).main_filament())
                };
                let usual = most_common(hole.edges.iter().filter_map(|&side| color(side)));
                let colors: Vec<_> = new
                    .iter()
                    .map(|&t| {
                        // Follow the neighbours, unless they disagree.
                        let mut near = sides(t).into_iter().filter_map(color);
                        let first = near.next().unwrap_or(usual);
                        if near.all(|other| other == first) {
                            first
                        } else {
                            usual
                        }
                    })
                    .collect();
                for filament in colors {
                    paint.push(filament);
                }
            }
            triangles.extend(new);
        }
        let is_closed = triangles.len() > before;
        self.mesh = Mesh::new(points, triangles);
        self.is_changed |= is_closed;
        Ok(is_closed)
    }
}

/// Which triangles are joined side by side, without crossing an open or shared
/// edge.
fn joined_triangles(joints: &[u32]) -> Joined {
    let mut joined = Joined::new(joints.len() / 3);
    for (side, &other) in joints.iter().enumerate() {
        if other != NONE {
            joined.join(side as u32 / 3, other / 3);
        }
    }
    joined
}

/// For each triangle, whether everything it is joined to lies in one plane.
fn flat_sheets(surface: &Surface<'_>, joints: &[u32]) -> Vec<bool> {
    let mut sheets = joined_triangles(joints);
    let count = surface.triangles.len() as u32;
    let mut first: FxHashMap<u32, ([f64; 3], bool)> = FxHashMap::default();
    for triangle in 0..count {
        let facing = surface.facing(triangle);
        let length = dot(facing, facing).sqrt();
        if length > 0.0 {
            let facing = facing.map(|value| value / length);
            let sheet = first.entry(sheets.root(triangle)).or_insert((facing, true));
            sheet.1 &= dot(sheet.0, facing).abs() > 1.0 - 1e-6;
        }
    }
    (0..count)
        .map(|triangle| {
            first
                .get(&sheets.root(triangle))
                .is_none_or(|sheet| sheet.1)
        })
        .collect()
}

/// The corners of a hole in the order that new triangles have to go around it,
/// or `None` if the edges don't make a closed line.
fn outline(edges: &[[u32; 2]]) -> Option<Vec<u32>> {
    if edges.len() < 3 {
        return None;
    }
    let mut points = Vec::with_capacity(edges.len());
    let mut at = *edges[0].iter().find(|end| !edges[1].contains(end))?;
    let start = at;
    let mut along = 0;
    for &[a, b] in edges {
        points.push(at);
        if at == a {
            along += 1;
            at = b;
        } else if at == b {
            at = a;
        } else {
            return None;
        }
    }
    if at != start {
        return None;
    }
    // The triangles beside an edge use it in the opposite direction.
    if along * 2 > edges.len() {
        points.reverse();
    }
    Some(points)
}

fn most_common(filaments: impl Iterator<Item = Option<FilamentNumber>>) -> Option<FilamentNumber> {
    let mut counts: Vec<(Option<FilamentNumber>, usize)> = Vec::new();
    for filament in filaments {
        match counts.iter_mut().find(|(known, _)| *known == filament) {
            Some((_, count)) => *count += 1,
            None => counts.push((filament, 1)),
        }
    }
    counts.into_iter().max_by_key(|&(_, count)| count)?.0
}
