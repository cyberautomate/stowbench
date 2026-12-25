//! Finds what is wrong with a mesh, and where.
//!
//! Points in the same place count as one point here, even if the file lists
//! them separately. The same goes for the edges of a gap that is far too narrow
//! to print, because rounding in other programs leaves many of those.

use rustc_hash::FxHashMap;

use crate::model::{Bounds, Mesh};
use crate::progress::{Cancelled, Progress, expect_memory};

/// The result of checking a [`Mesh`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshCheck {
    /// One for each kind that was found, in the order of [`ProblemKind::ALL`].
    pub problems: Vec<MeshProblem>,
}

/// Every problem of one kind.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshProblem {
    pub kind: ProblemKind,
    /// How many holes, faces, edges or pieces there are.
    pub count: usize,
    /// Where they are. Faces or edges that touch share one place.
    pub places: Vec<Place>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProblemKind {
    /// Triangles are missing.
    Hole,
    /// A triangle faces inward.
    FlippedFace,
    /// More than two triangles meet at one edge.
    SharedEdge,
    /// A triangle has no area.
    EmptyFace,
    /// A section that is not joined to the largest one.
    LoosePiece,
}

/// One spot on a mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    /// Positions in [`Mesh::triangles`].
    pub triangles: Vec<u32>,
    /// Pairs of positions in [`Mesh::points`].
    pub edges: Vec<[u32; 2]>,
    /// The direction to look from to see it, or zero if none is better.
    pub facing: [f32; 3],
}

impl ProblemKind {
    /// The most serious first.
    pub const ALL: [Self; 5] = [
        Self::Hole,
        Self::FlippedFace,
        Self::SharedEdge,
        Self::EmptyFace,
        Self::LoosePiece,
    ];

    /// True if a slicer may print the model wrongly because of it.
    pub fn is_serious(self) -> bool {
        match self {
            Self::Hole | Self::FlippedFace | Self::SharedEdge => true,
            Self::EmptyFace | Self::LoosePiece => false,
        }
    }
}

impl Place {
    /// The box around it, before the part is placed in the model.
    pub fn bounds(&self, mesh: &Mesh) -> Option<Bounds> {
        let corners = self
            .triangles
            .iter()
            .flat_map(|&triangle| mesh.triangles()[triangle as usize]);
        let ends = self.edges.iter().copied().flatten();
        Bounds::around(
            corners
                .chain(ends)
                .map(|point| mesh.points()[point as usize]),
        )
    }
}

/// Why there is no result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckError {
    /// The person asked to stop.
    Cancelled,
    OutOfMemory,
}

/// A little more than the check needs for a model without many problems.
const BYTES_FOR_EACH_TRIANGLE: usize = 80;

impl MeshCheck {
    pub fn of(mesh: &Mesh) -> Result<Self, CheckError> {
        Self::of_with(mesh, &Progress::default())
    }

    /// Does the same as [`MeshCheck::of`], but says how far it is and can be
    /// cancelled.
    pub fn of_with(mesh: &Mesh, progress: &Progress) -> Result<Self, CheckError> {
        expect_memory(
            mesh.triangles()
                .len()
                .saturating_mul(BYTES_FOR_EACH_TRIANGLE),
        )
        .map_err(|_| CheckError::OutOfMemory)?;
        Self::find(mesh, progress).map_err(|Cancelled| CheckError::Cancelled)
    }

    fn find(mesh: &Mesh, progress: &Progress) -> Result<Self, Cancelled> {
        let mut surface = Surface::new(mesh);
        progress.at(15, 100)?;
        // Closing gaps can flatten a tiny triangle, which is no fault of the
        // file, so look for empty faces first.
        let empty: Vec<u32> = (0..surface.triangles.len() as u32)
            .filter(|&triangle| surface.is_empty(triangle))
            .collect();
        let (mut joints, mut open_edges, mut shared_edges) =
            surface.join(&progress.part(0.2, 0.5))?;
        if surface.close_narrow_gaps(&open_edges, NARROW, &progress.part(0.5, 0.6))? {
            (joints, open_edges, shared_edges) = surface.join(&progress.part(0.6, 0.7))?;
        }
        let shells = surface.shells(&joints, &progress.part(0.7, 0.85))?;
        let mut problems = Vec::new();
        let mut found = |kind, count, places: Vec<Place>| {
            if count > 0 {
                problems.push(MeshProblem {
                    kind,
                    count,
                    places,
                });
            }
        };

        let holes = surface.holes(&open_edges, progress)?;
        found(ProblemKind::Hole, holes.len(), holes);
        progress.at(85, 100)?;

        let flipped = shells.flipped;
        let places = surface.places_of_triangles(&flipped);
        found(ProblemKind::FlippedFace, flipped.len(), places);
        progress.at(85, 100)?;

        let places = surface.places_of_edges(&shared_edges);
        found(ProblemKind::SharedEdge, shared_edges.len(), places);
        progress.at(85, 100)?;

        let places = surface.places_of_triangles(&empty);
        found(ProblemKind::EmptyFace, empty.len(), places);

        let pieces = surface.loose_pieces(&shells.cavities, &progress.part(0.85, 1.0))?;
        found(ProblemKind::LoosePiece, pieces.len(), pieces);
        Ok(Self { problems })
    }

    /// True if nothing was found that can make a print go wrong.
    pub fn is_printable(&self) -> bool {
        !self.problems.iter().any(|found| found.kind.is_serious())
    }
}

/// Gaps narrower than the size of the mesh times this are closed. That is a
/// thousandth of a millimetre for a model of 10 cm.
pub(crate) const NARROW: f64 = 1e-5;

/// No other side.
pub(crate) const NONE: u32 = u32::MAX;

/// A mesh in which each place has only one point.
pub(crate) struct Surface<'a> {
    mesh: &'a Mesh,
    /// The corners of every triangle. The side at position `3 * t + i` runs
    /// from corner `i` of triangle `t` to the next corner.
    pub(crate) triangles: Vec<[u32; 3]>,
}

/// The side across every side, the sides that have none, and the edges with
/// too many.
pub(crate) type Joints = (Vec<u32>, Vec<[u32; 2]>, Vec<SharedEdge>);

pub(crate) struct SharedEdge {
    pub(crate) ends: [u32; 2],
    /// The directions that its triangles face, added up.
    facing: [f64; 3],
}

pub(crate) struct Shells {
    /// Triangles that face the wrong way.
    pub(crate) flipped: Vec<u32>,
    /// One triangle of each hollow space. Those are meant to face inward.
    cavities: Vec<u32>,
}

/// Triangles joined side by side, without crossing an open or shared edge.
struct Shell {
    /// Its place in the list of all triangles, in the order they were reached.
    range: std::ops::Range<usize>,
    /// True if most triangles face the other way than the first one.
    first_is_odd: bool,
    is_inward: bool,
}

impl<'a> Surface<'a> {
    pub(crate) fn new(mesh: &'a Mesh) -> Self {
        let mut first_at: FxHashMap<[u32; 3], u32> =
            FxHashMap::with_capacity_and_hasher(mesh.points().len(), Default::default());
        let same: Vec<u32> = mesh
            .points()
            .iter()
            .enumerate()
            .map(|(index, point)| {
                // Adding zero turns -0.0 into 0.0.
                let place = point.map(|value| (value + 0.0).to_bits());
                *first_at.entry(place).or_insert(index as u32)
            })
            .collect();
        let triangles = mesh.triangles().iter();
        Self {
            mesh,
            triangles: triangles
                .map(|corners| corners.map(|corner| same[corner as usize]))
                .collect(),
        }
    }

    pub(crate) fn point(&self, index: u32) -> [f64; 3] {
        self.mesh.points()[index as usize].map(f64::from)
    }

    fn corners(&self, triangle: u32) -> [[f64; 3]; 3] {
        self.triangles[triangle as usize].map(|corner| self.point(corner))
    }

    /// The start and end of a side.
    pub(crate) fn side(&self, side: u32) -> [u32; 2] {
        let corners = self.triangles[side as usize / 3];
        let at = side as usize % 3;
        [corners[at], corners[(at + 1) % 3]]
    }

    /// The direction a triangle faces. Its length is twice the area.
    pub(crate) fn facing(&self, triangle: u32) -> [f64; 3] {
        let [a, b, c] = self.corners(triangle);
        cross(minus(b, a), minus(c, a))
    }

    /// Two corners are the same point. Such a triangle joins nothing.
    pub(crate) fn is_collapsed(&self, triangle: u32) -> bool {
        let [a, b, c] = self.triangles[triangle as usize];
        a == b || b == c || c == a
    }

    pub(crate) fn is_empty(&self, triangle: u32) -> bool {
        self.is_collapsed(triangle) || self.facing(triangle) == [0.0; 3]
    }

    /// Finds the triangle on the other side of every edge. Returns those, the
    /// sides that have none, and the edges with too many.
    pub(crate) fn join(&self, progress: &Progress) -> Result<Joints, Cancelled> {
        let count = self.triangles.len() as u32;
        let sides = || {
            (0..count)
                .filter(|&triangle| !self.is_collapsed(triangle))
                .flat_map(|triangle| 3 * triangle..3 * triangle + 3)
        };
        // Put the sides in groups by their lowest point. Each group is small,
        // which is much faster than sorting all sides at once.
        let mut starts = vec![0u32; self.mesh.points().len() + 1];
        for side in sides() {
            let [a, b] = self.side(side);
            starts[a.min(b) as usize + 1] += 1;
        }
        progress.at(1, 6)?;
        for index in 1..starts.len() {
            starts[index] += starts[index - 1];
        }
        let mut next = starts.clone();
        let mut grouped = vec![(0u32, 0u32); starts[starts.len() - 1] as usize];
        for side in sides() {
            let [a, b] = self.side(side);
            let place = &mut next[a.min(b) as usize];
            grouped[*place as usize] = (a.max(b), side);
            *place += 1;
        }
        progress.at(3, 6)?;

        let mut joints = vec![NONE; self.triangles.len() * 3];
        let mut open = Vec::new();
        let mut shared = Vec::new();
        let progress = progress.part(0.5, 1.0);
        for (low, range) in starts.windows(2).enumerate() {
            progress.step(low, starts.len())?;
            let group = &mut grouped[range[0] as usize..range[1] as usize];
            group.sort_unstable();
            for edge in group.chunk_by(|a, b| a.0 == b.0) {
                match *edge {
                    [(_, side)] => open.push(self.side(side)),
                    [(_, a), (_, b)] => {
                        joints[a as usize] = b;
                        joints[b as usize] = a;
                    }
                    _ => {
                        let facing = edge
                            .iter()
                            .fold([0.0; 3], |sum, &(_, side)| plus(sum, self.facing(side / 3)));
                        shared.push(SharedEdge {
                            ends: [low as u32, edge[0].0],
                            facing,
                        });
                    }
                }
            }
        }
        Ok((joints, open, shared))
    }

    /// Joins the ends of open edges that are almost in the same place: closer
    /// than the size of the mesh times `narrow`. Returns false if there are none.
    pub(crate) fn close_narrow_gaps(
        &mut self,
        open: &[[u32; 2]],
        narrow: f64,
        progress: &Progress,
    ) -> Result<bool, Cancelled> {
        let Some(bounds) = self.mesh.bounds() else {
            return Ok(false);
        };
        let size = bounds.size().map(f64::from);
        let narrow = dot(size, size).sqrt() * narrow;
        if narrow <= 0.0 {
            return Ok(false);
        }
        let mut ends = open.as_flattened().to_vec();
        ends.sort_unstable();
        ends.dedup();
        // Divide space into boxes, so that only a few points have to be
        // compared with each other.
        let mut in_box: FxHashMap<[i64; 3], usize> = FxHashMap::default();
        let mut joined = Joined::new(ends.len());
        let mut is_changed = false;
        for (index, &end) in ends.iter().enumerate() {
            progress.step(index, ends.len())?;
            let point = self.point(end);
            let home = point.map(|value| (value / narrow).floor() as i64);
            for step in 0..27 {
                let near = [
                    home[0] + step % 3 - 1,
                    home[1] + step / 3 % 3 - 1,
                    home[2] + step / 9 - 1,
                ];
                if let Some(&other) = in_box.get(&near) {
                    let apart = minus(point, self.point(ends[other]));
                    if dot(apart, apart) <= narrow * narrow {
                        joined.join(other as u32, index as u32);
                        is_changed = true;
                    }
                }
            }
            in_box.entry(home).or_insert(index);
        }
        if is_changed {
            let same: FxHashMap<u32, u32> = (0..ends.len())
                .map(|index| (ends[index], ends[joined.root(index as u32) as usize]))
                .collect();
            for corner in self.triangles.as_flattened_mut() {
                *corner = *same.get(corner).unwrap_or(corner);
            }
        }
        Ok(is_changed)
    }

    /// Follows the open edges around each hole.
    pub(crate) fn holes(
        &self,
        edges: &[[u32; 2]],
        progress: &Progress,
    ) -> Result<Vec<Place>, Cancelled> {
        // Every edge from both of its ends. Edges that start at a point come
        // before those that end there, so that they are followed first.
        let mut ends: Vec<(u32, bool, u32)> = edges
            .iter()
            .enumerate()
            .flat_map(|(index, &[a, b])| [(a, false, index as u32), (b, true, index as u32)])
            .collect();
        ends.sort_unstable();
        // For the first entry of every point: how many of its edges are used.
        let mut skip = vec![0u32; ends.len()];
        let mut is_used = vec![false; edges.len()];
        let mut next_from = |point: u32| {
            let first = ends.partition_point(|end| end.0 < point);
            loop {
                let end = ends.get(first + skip[first] as usize)?;
                if end.0 != point {
                    return None;
                }
                skip[first] += 1;
                if !std::mem::replace(&mut is_used[end.2 as usize], true) {
                    return Some(end.2);
                }
            }
        };

        let mut holes = Vec::new();
        let mut path: Vec<u32> = Vec::new();
        let mut position: FxHashMap<u32, usize> = FxHashMap::default();
        for (index, &[start, _]) in edges.iter().enumerate() {
            // How many there are says little about the time that is left.
            if index.is_multiple_of(1 << 14) {
                progress.at(0, 1)?;
            }
            let mut point = start;
            position.insert(point, 0);
            while let Some(edge) = next_from(point) {
                path.push(edge);
                let [a, b] = edges[edge as usize];
                point = if point == a { b } else { a };
                // Back at a point on the path: what lies between is one hole.
                // Holes that touch at a corner are told apart this way.
                if let Some(&from) = position.get(&point) {
                    let around = path.split_off(from);
                    for &edge in &around {
                        for end in edges[edge as usize] {
                            if end != point {
                                position.remove(&end);
                            }
                        }
                    }
                    holes.push(self.hole(edges, &around));
                } else {
                    position.insert(point, path.len());
                }
            }
            // Shared edges can cut a path short.
            if !path.is_empty() {
                holes.push(self.hole(edges, &path));
                path.clear();
            }
            position.clear();
        }
        Ok(holes)
    }

    fn hole(&self, edges: &[[u32; 2]], around: &[u32]) -> Place {
        let edges: Vec<_> = around.iter().map(|&edge| edges[edge as usize]).collect();
        // The triangles next to a hole go around it the other way than the
        // missing ones would.
        let middle = self.point(edges[0][0]);
        let facing = direction(edges.iter().map(|&[a, b]| {
            let ends = [b, a].map(|end| minus(self.point(end), middle));
            cross(ends[0], ends[1])
        }));
        Place {
            triangles: Vec::new(),
            facing,
            edges,
        }
    }

    /// Finds which triangles face the wrong way.
    pub(crate) fn shells(&self, joints: &[u32], progress: &Progress) -> Result<Shells, Cancelled> {
        // Go from each triangle to its neighbours, and note which of them face
        // the other way than the first.
        let count = self.triangles.len();
        let mut is_odd = vec![false; count];
        let mut is_reached = vec![false; count];
        let mut order: Vec<u32> = Vec::with_capacity(count);
        let mut shells = Vec::new();
        let mut flipped = Vec::new();
        for first in 0..count as u32 {
            if is_reached[first as usize] || self.is_collapsed(first) {
                continue;
            }
            let start = order.len();
            is_reached[first as usize] = true;
            order.push(first);
            let mut at = start;
            let mut is_closed = true;
            let mut is_twisted = false;
            while let Some(&triangle) = order.get(at) {
                progress.step(at, count)?;
                at += 1;
                for side in 3 * triangle..3 * triangle + 3 {
                    let other = joints[side as usize];
                    if other == NONE {
                        is_closed = false;
                        continue;
                    }
                    let neighbour = (other / 3) as usize;
                    // Two triangles that agree use their edge in opposite
                    // directions.
                    let agrees = self.side(side)[0] != self.side(other)[0];
                    let is_neighbour_odd = is_odd[triangle as usize] == agrees;
                    if !is_reached[neighbour] {
                        is_reached[neighbour] = true;
                        is_odd[neighbour] = is_neighbour_odd;
                        order.push(neighbour as u32);
                    } else if is_odd[neighbour] != is_neighbour_odd {
                        is_twisted = true;
                    }
                }
            }
            let range = start..order.len();
            let odd = order[range.clone()]
                .iter()
                .filter(|&&triangle| is_odd[triangle as usize])
                .count();
            let first_is_odd = odd * 2 > range.len();
            let is_inward = self.is_inward(&order[range.clone()], &is_odd, first_is_odd, is_closed);
            if is_twisted && odd == 0 {
                // A band with one twist has no right way to face.
                flipped.push(first);
            }
            shells.push(Shell {
                range,
                first_is_odd,
                is_inward,
            });
        }

        let is_hollow = self.are_hollows(&shells, &order, progress)?;
        let mut cavities = Vec::new();
        for (index, shell) in shells.iter().enumerate() {
            if is_hollow.contains(&index) {
                cavities.push(order[shell.range.start]);
            }
            let most_are_wrong = shell.is_inward && !is_hollow.contains(&index);
            let wrong = order[shell.range.clone()].iter().filter(|&&triangle| {
                let is_minority = is_odd[triangle as usize] != shell.first_is_odd;
                is_minority != most_are_wrong
            });
            flipped.extend(wrong);
        }
        flipped.sort_unstable();
        flipped.dedup();
        Ok(Shells { flipped, cavities })
    }

    /// True if most triangles of a shell face its inside.
    fn is_inward(
        &self,
        shell: &[u32],
        is_odd: &[bool],
        first_is_odd: bool,
        is_closed: bool,
    ) -> bool {
        let corners = shell.iter().flat_map(|&t| self.triangles[t as usize]);
        let points = corners.map(|corner| self.mesh.points()[corner as usize]);
        let Some(bounds) = Bounds::around(points) else {
            return false;
        };
        // Measure from the middle of the surface. A flat piece then has no
        // volume, and so no inside.
        let mut middle = [0.0; 3];
        let mut total = 0.0;
        for &triangle in shell {
            let facing = self.facing(triangle);
            let area = dot(facing, facing).sqrt();
            let sum = self.corners(triangle).into_iter().fold([0.0; 3], plus);
            middle = plus(middle, sum.map(|value| value / 3.0 * area));
            total += area;
        }
        if total <= 0.0 {
            return false;
        }
        middle = middle.map(|value| value / total);
        // The volume is negative if the shell is inside out.
        let volume: f64 = shell
            .iter()
            .map(|&triangle| {
                let [a, b, c] = self.corners(triangle).map(|corner| minus(corner, middle));
                let volume = dot(a, cross(b, c)) / 6.0;
                if is_odd[triangle as usize] == first_is_odd {
                    volume
                } else {
                    -volume
                }
            })
            .sum();
        let around: f64 = bounds.size().iter().map(|&size| f64::from(size)).product();
        // With triangles missing, the volume is only a good guess.
        let least = if is_closed { 1e-9 } else { 0.05 };
        volume < -least * around
    }

    /// Which of the inward shells are hollow spaces inside another shell. Those
    /// face the right way.
    fn are_hollows(
        &self,
        shells: &[Shell],
        order: &[u32],
        progress: &Progress,
    ) -> Result<rustc_hash::FxHashSet<usize>, Cancelled> {
        // Look straight up from a point on each shell, and count how often
        // that enters and leaves the others.
        struct Look {
            from: [f64; 3],
            shell: usize,
            turns: i64,
        }
        let mut looks: Vec<Look> = Vec::new();
        for (index, shell) in shells.iter().enumerate() {
            if shell.is_inward {
                let [a, b, c] = self.corners(order[shell.range.start]);
                looks.push(Look {
                    // An odd spot, so that it is not right under an edge.
                    from: std::array::from_fn(|i| a[i] * 0.4142 + b[i] * 0.3173 + c[i] * 0.2685),
                    shell: index,
                    turns: 0,
                });
            }
        }
        if looks.is_empty() || shells.len() == 1 {
            return Ok(Default::default());
        }
        looks.sort_by(|a, b| a.from[0].total_cmp(&b.from[0]));
        for (index, shell) in shells.iter().enumerate() {
            for at in shell.range.clone() {
                progress.step(at, order.len())?;
                let corners = self.corners(order[at]);
                let low = corners.iter().map(|c| c[0]).fold(f64::MAX, f64::min);
                let high = corners.iter().map(|c| c[0]).fold(f64::MIN, f64::max);
                let first = looks.partition_point(|look| look.from[0] < low);
                for look in &mut looks[first..] {
                    if look.from[0] > high {
                        break;
                    }
                    if look.shell != index {
                        look.turns += turn_above(look.from, corners);
                    }
                }
            }
        }
        let hollows = looks.iter().filter(|look| look.turns != 0);
        Ok(hollows.map(|look| look.shell).collect())
    }

    /// Every section that is not joined to the largest one, not even at a
    /// point.
    fn loose_pieces(&self, cavities: &[u32], progress: &Progress) -> Result<Vec<Place>, Cancelled> {
        let count = self.triangles.len();
        let mut joined = Joined::new(self.mesh.points().len());
        for (index, &[a, b, c]) in self.triangles.iter().enumerate() {
            progress.step(index, 2 * count)?;
            if !self.is_collapsed(index as u32) {
                joined.join(a, b);
                joined.join(b, c);
            }
        }
        struct Piece {
            triangles: Vec<u32>,
            is_hollow: bool,
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let mut piece_of: FxHashMap<u32, usize> = FxHashMap::default();
        for index in 0..count as u32 {
            progress.step(count + index as usize, 2 * count)?;
            if self.is_empty(index) {
                continue;
            }
            let root = joined.root(self.triangles[index as usize][0]);
            let piece = *piece_of.entry(root).or_insert_with(|| {
                pieces.push(Piece {
                    triangles: Vec::new(),
                    is_hollow: false,
                });
                pieces.len() - 1
            });
            pieces[piece].triangles.push(index);
        }
        for &triangle in cavities {
            let root = joined.root(self.triangles[triangle as usize][0]);
            if let Some(&piece) = piece_of.get(&root) {
                pieces[piece].is_hollow = true;
            }
        }
        let mut places: Vec<Place> = pieces
            .into_iter()
            .filter(|piece| !piece.is_hollow)
            .map(|piece| Place {
                triangles: piece.triangles,
                ..Default::default()
            })
            .collect();
        let length = |place: &Place| {
            let size = place
                .bounds(self.mesh)
                .map_or([0.0; 3], |bounds| bounds.size());
            let size = size.map(f64::from);
            dot(size, size)
        };
        let lengths: Vec<f64> = places.iter().map(length).collect();
        let largest = (0..places.len()).reduce(|best, index| {
            if lengths[index] > lengths[best] {
                index
            } else {
                best
            }
        });
        if let Some(largest) = largest {
            places.remove(largest);
        }
        Ok(places)
    }

    /// Puts triangles that touch in one place.
    fn places_of_triangles(&self, triangles: &[u32]) -> Vec<Place> {
        let corners = triangles
            .iter()
            .map(|&triangle| self.triangles[triangle as usize]);
        let groups = group_by_point(corners);
        let mut places = Vec::new();
        for group in groups {
            let triangles: Vec<u32> = group.into_iter().map(|index| triangles[index]).collect();
            // Only flipped faces have a direction here, so turn it around.
            let facing = triangles.iter().map(|&t| minus([0.0; 3], self.facing(t)));
            let facing = direction(facing);
            places.push(Place {
                triangles,
                edges: Vec::new(),
                facing,
            });
        }
        places
    }

    /// Puts edges that touch in one place.
    fn places_of_edges(&self, edges: &[SharedEdge]) -> Vec<Place> {
        let groups = group_by_point(edges.iter().map(|edge| edge.ends));
        let mut places = Vec::new();
        for group in groups {
            places.push(Place {
                triangles: Vec::new(),
                edges: group.iter().map(|&index| edges[index].ends).collect(),
                facing: direction(group.iter().map(|&index| edges[index].facing)),
            });
        }
        places
    }
}

/// Which things are joined, directly or through others.
pub(crate) struct Joined(Vec<u32>);

impl Joined {
    pub(crate) fn new(count: usize) -> Self {
        Self((0..count as u32).collect())
    }

    pub(crate) fn root(&mut self, mut index: u32) -> u32 {
        while self.0[index as usize] != index {
            let above = self.0[self.0[index as usize] as usize];
            self.0[index as usize] = above;
            index = above;
        }
        index
    }

    pub(crate) fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        // The lowest one leads, so that the order never changes.
        self.0[a.max(b) as usize] = a.min(b);
    }
}

/// Groups things that have a point in common. Returns their positions.
fn group_by_point<const N: usize>(things: impl Iterator<Item = [u32; N]>) -> Vec<Vec<usize>> {
    let mut first_at: FxHashMap<u32, u32> = FxHashMap::default();
    let mut joined = Joined::new(0);
    for (index, points) in things.enumerate() {
        joined.0.push(index as u32);
        for point in points {
            let first = *first_at.entry(point).or_insert(index as u32);
            joined.join(first, index as u32);
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut group_of: FxHashMap<u32, usize> = FxHashMap::default();
    for index in 0..joined.0.len() {
        let group = *group_of
            .entry(joined.root(index as u32))
            .or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
        groups[group].push(index);
    }
    groups
}

/// 1 if going straight up from a point leaves through the triangle, -1 if it
/// enters there, and 0 if it misses.
fn turn_above(from: [f64; 3], corners: [[f64; 3]; 3]) -> i64 {
    let [a, b, c] = corners.map(|corner| minus(corner, from));
    // Twice the area of the triangle with these two ends and the point, seen
    // from above.
    let side = |p: [f64; 3], q: [f64; 3]| p[0] * q[1] - p[1] * q[0];
    let sides = [side(b, c), side(c, a), side(a, b)];
    let total: f64 = sides.iter().sum();
    let is_hit = sides.iter().all(|&s| s > 0.0) || sides.iter().all(|&s| s < 0.0);
    let height = sides[0] * a[2] + sides[1] * b[2] + sides[2] * c[2];
    if !is_hit || height / total <= 0.0 {
        0
    } else if total > 0.0 {
        1
    } else {
        -1
    }
}

fn plus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}

pub(crate) fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The direction that most of these have in common, with a length of one. Zero
/// if they cancel each other out.
fn direction(all: impl Iterator<Item = [f64; 3]>) -> [f32; 3] {
    let length = |of: [f64; 3]| dot(of, of).sqrt();
    let (sum, total) = all.fold(([0.0; 3], 0.0), |(sum, total), one| {
        (plus(sum, one), total + length(one))
    });
    if length(sum) > 0.05 * total {
        sum.map(|value| (value / length(sum)) as f32)
    } else {
        [0.0; 3]
    }
}
