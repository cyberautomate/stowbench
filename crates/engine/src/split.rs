//! Splitting a painted part into one closed part for each color.
//!
//! Paint is only on the surface, so the face between two colors inside the
//! part has to be made up. This makes a "through cut": each edge where one
//! color area meets another is a loop, and a smooth face is stretched across
//! it, like a soap film across a wire loop. The area and its faces make one
//! closed part, and the rest and the same faces turned around make the other.
//! See `docs/research/color-split-prototype.md` for why.

use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

use crate::color::Target;
use crate::model::{Mesh, Model, Part};
use crate::paint::{FilamentNumber, Paint};
use crate::progress::{Cancelled, Progress};

mod shell;

type Point = [f64; 3];
type Color = Option<FilamentNumber>;

/// Why a part could not be split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SplitError {
    /// The part has holes or other problems, so its colors can't be closed.
    NotClosed,
    /// The part has one color only.
    OneColor,
    /// The face inside would come out of the model, or cross another one.
    Crossing,
    Cancelled,
}

impl From<Cancelled> for SplitError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

/// A patch of one color that is too small to print well on its own.
#[derive(Clone, Debug, PartialEq)]
pub struct SmallArea {
    /// The position in [`Model::parts`].
    pub part: usize,
    /// The filament of the patch, or `None` for the part's own.
    pub filament: Option<FilamentNumber>,
    /// In square millimetres.
    pub area: f64,
    /// Its middle, where the model is.
    pub middle: [f32; 3],
}

/// What a split makes parts of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitWhat {
    /// Only the color area at this spot. The rest stays one part.
    Area(Target),
    /// Every color of the parts.
    All,
}

/// How the face between two colors inside a part is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitWay {
    /// A smooth face across the edge of each color area, so that each color
    /// becomes a solid part.
    Through,
    /// Each color area becomes a piece of even thickness that drops into a
    /// pocket. The depth is in millimetres.
    Inlay { depth: f64 },
}

/// The depth of an inlay, in millimetres, where a through cut can't be made.
pub const DEPTH: f64 = 1.0;

/// The way to try when the one asked for can't be used. `depth` is in the
/// part's own units.
fn other_way(way: SplitWay, depth: f64) -> SplitWay {
    match way {
        SplitWay::Through => SplitWay::Inlay { depth },
        SplitWay::Inlay { .. } => SplitWay::Through,
    }
}

/// Patches smaller than this many square millimetres are given the color
/// around them first, unless the person says otherwise. A patch of 1 mm² is
/// about two lines of a 0.4 mm nozzle wide and long.
pub const SMALLEST_AREA: f64 = 1.0;

/// What a split would find before it is done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// The patches smaller than the size asked for, smallest first.
    pub small: Vec<SmallArea>,
    /// The filaments that a through cut would mostly hide inside their part:
    /// the face across their edge is larger than the color itself, as with a
    /// stripe round a ball. An inlay uses far less filament for them.
    pub hidden: Vec<FilamentNumber>,
}

/// Looks at the parts before a split: the patches smaller than `below`
/// square millimetres, and the colors that a through cut would hide. `None`
/// if it was cancelled.
pub fn look(model: &Model, parts: &[usize], below: f64, progress: &Progress) -> Option<Look> {
    find_small_areas(model, parts, below, progress).ok()
}

fn find_small_areas(
    model: &Model,
    parts: &[usize],
    below: f64,
    progress: &Progress,
) -> Result<Look, Cancelled> {
    let mut found = Vec::new();
    let mut hidden = Vec::new();
    for (step, &index) in parts.iter().enumerate() {
        let Some(part) = model.parts.get(index) else {
            continue;
        };
        if !is_painted(part) {
            continue;
        }
        let progress = progress.part(
            step as f32 / parts.len() as f32,
            (step + 1) as f32 / parts.len() as f32,
        );
        let Ok(flat) = Flat::of(part, &progress) else {
            progress.at(0, 1)?;
            continue;
        };
        let mut surface = Surface::new(&flat);
        for area in surface.areas() {
            let size = surface.area(part, &area.triangles);
            if size < below {
                let middle = surface.middle(part, &area.triangles);
                let filament = area.color.filter(|&color| Some(color) != part.filament);
                found.push(SmallArea {
                    part: index,
                    filament,
                    area: size,
                    middle,
                });
            }
        }
        surface.merge_small(part, below);
        for filament in hidden_colors(&flat, &surface) {
            if !hidden.contains(&filament) {
                hidden.push(filament);
            }
        }
    }
    found.sort_by(|a, b| a.area.total_cmp(&b.area));
    hidden.sort();
    Ok(Look {
        small: found,
        hidden,
    })
}

/// The colors, other than the one that covers most, whose loops span more
/// than the color covers. A through cut would make them mostly hidden.
fn hidden_colors(flat: &Flat, surface: &Surface) -> Vec<FilamentNumber> {
    let areas = surface.areas();
    if areas.len() < 2 {
        return Vec::new();
    }
    let solid = Solid::new(flat, &surface.colors, flat.size());
    let corner = |at: u32| solid.points[at as usize];
    let covers = |triangles: &[u32]| -> f64 {
        triangles
            .iter()
            .map(|&at| {
                let [a, b, c] = solid.triangles[at as usize].map(corner);
                length_of(cross(sub(b, a), sub(c, a))) / 2.0
            })
            .sum()
    };
    // Covered and spanned, for each color.
    let mut totals: FxHashMap<Color, (f64, f64)> = FxHashMap::default();
    let mut inside = vec![false; solid.triangles.len()];
    for area in &areas {
        for &at in &area.triangles {
            inside[at as usize] = true;
        }
        let spans: f64 = solid
            .loops(&area.triangles, &inside)
            .iter()
            .map(|ring| {
                let n = ring.len();
                let sum = (0..n).fold([0.0; 3], |sum, k| {
                    add(sum, cross(corner(ring[k]), corner(ring[(k + 1) % n])))
                });
                length_of(sum) / 2.0
            })
            .sum();
        for &at in &area.triangles {
            inside[at as usize] = false;
        }
        let total = totals.entry(area.color).or_default();
        total.0 += covers(&area.triangles);
        total.1 += spans;
    }
    let main = totals
        .iter()
        .max_by(|a, b| a.1.0.total_cmp(&b.1.0))
        .map(|(color, _)| *color)
        .unwrap_or(None);
    totals
        .into_iter()
        .filter(|&(color, (covered, spanned))| color != main && spanned > 1.5 * covered)
        .filter_map(|(color, _)| color)
        .collect()
}

/// True if some spot of the part has a filament of its own.
pub fn is_painted(part: &Part) -> bool {
    part.paint.as_ref().is_some_and(|paint| !paint.is_bare())
}

/// Splits the parts. Patches smaller than `merge_below` square millimetres
/// take the color around them first.
pub(crate) fn split(
    model: &Model,
    what: SplitWhat,
    way: SplitWay,
    parts: &[usize],
    merge_below: f64,
    progress: &Progress,
) -> Result<Model, SplitError> {
    let chosen: Vec<usize> = match what {
        SplitWhat::Area(target) => vec![target.part],
        SplitWhat::All => parts.to_vec(),
    };
    let mut new = model.clone();
    new.parts.clear();
    let mut is_split = false;
    let count = chosen.len().max(1) as f32;
    let mut step = 0;
    for (index, part) in model.parts.iter().enumerate() {
        if !chosen.contains(&index) {
            new.parts.push(part.clone());
            continue;
        }
        let progress = progress.part(step as f32 / count, (step + 1) as f32 / count);
        step += 1;
        if !is_painted(part) {
            continue_or(&mut new, part, matches!(what, SplitWhat::Area(_)))?;
            continue;
        }
        let pieces = split_part(model, part, what, way, merge_below, &progress)?;
        if pieces.len() > 1 {
            is_split = true;
        }
        new.parts.extend(pieces);
    }
    if is_split {
        Ok(new)
    } else {
        Err(SplitError::OneColor)
    }
}

/// A part with one color is left as it is, unless it was the one asked for.
fn continue_or(new: &mut Model, part: &Part, is_asked: bool) -> Result<(), SplitError> {
    if is_asked {
        return Err(SplitError::OneColor);
    }
    new.parts.push(part.clone());
    Ok(())
}

fn split_part(
    model: &Model,
    part: &Part,
    what: SplitWhat,
    way: SplitWay,
    merge_below: f64,
    progress: &Progress,
) -> Result<Vec<Part>, SplitError> {
    // The depth is in millimetres where the part is, and the mesh is in its
    // own units.
    let depth = match way {
        SplitWay::Inlay { depth } => depth,
        SplitWay::Through => DEPTH,
    };
    let [a, b, c] = part.placement.0;
    let det = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
        + a[2] * (b[0] * c[1] - b[1] * c[0]);
    let depth = depth / det.abs().cbrt().max(1e-12);
    let way = match way {
        SplitWay::Inlay { .. } => SplitWay::Inlay { depth },
        SplitWay::Through => SplitWay::Through,
    };
    let flat = Flat::of(part, &progress.part(0.0, 0.3))?;
    let mut surface = Surface::new(&flat);
    surface.merge_small(part, merge_below);
    let areas = surface.areas();
    if areas.len() < 2 {
        return Err(SplitError::OneColor);
    }
    let size = flat.size();
    let mut solid = Solid::new(&flat, &surface.colors, size);
    let whole = solid.volume();
    let mut pieces: Vec<(Color, Vec<[u32; 3]>)> = Vec::new();
    let mut main_color = None;
    match what {
        SplitWhat::Area(target) => {
            let start = flat.triangle_at(part, target).ok_or(SplitError::OneColor)?;
            let area = areas
                .iter()
                .find(|area| area.triangles.contains(&start))
                .ok_or(SplitError::OneColor)?;
            let color = area.color;
            let triangles = solid
                .take(&area.triangles, whole, way)
                .or_else(|_| solid.take(&area.triangles, whole, other_way(way, depth)))?;
            pieces.push((color, triangles));
        }
        SplitWhat::All => {
            // The color that covers most stays as the rest. The others come off
            // smallest first, so that small details are cut from the whole.
            let mut totals: FxHashMap<Color, f64> = FxHashMap::default();
            for area in &areas {
                *totals.entry(area.color).or_default() += surface.area(part, &area.triangles);
            }
            let main = totals
                .iter()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(color, _)| *color)
                .unwrap_or(None);
            main_color = Some(main);
            // All areas of one color come off together, so that loops of
            // different areas can share a face, as round a ring.
            let mut others: Vec<(Color, f64)> = totals
                .iter()
                .filter(|(color, _)| **color != main)
                .map(|(c, a)| (*c, *a))
                .collect();
            others.sort_by(|a, b| a.1.total_cmp(&b.1));
            for (step, (color, _)) in others.iter().enumerate() {
                progress.part(0.3, 1.0).at(step, others.len())?;
                let mut taken = Vec::new();
                let mut left: Vec<&Area> =
                    areas.iter().filter(|area| area.color == *color).collect();
                // An inlay goes area by area. The areas it can't do are cut
                // through below.
                if let SplitWay::Inlay { .. } = way {
                    let mut failed = Vec::new();
                    for area in left {
                        match solid.take(&area.triangles, whole, way) {
                            Ok(found) => taken.extend(found),
                            Err(SplitError::Cancelled) => return Err(SplitError::Cancelled),
                            Err(_) => failed.push(area),
                        }
                    }
                    left = failed;
                }
                let through = SplitWay::Through;
                let together: Vec<u32> = left
                    .iter()
                    .flat_map(|area| area.triangles.iter().copied())
                    .collect();
                if !together.is_empty() {
                    match solid.take(&together, whole, through) {
                        Ok(found) => taken.extend(found),
                        Err(_) => {
                            // Each area on its own, the other way if need be.
                            // An area that can't be split either way keeps
                            // its paint on the rest.
                            for area in left {
                                let found =
                                    solid.take(&area.triangles, whole, through).or_else(|_| {
                                        match way {
                                            SplitWay::Through => solid.take(
                                                &area.triangles,
                                                whole,
                                                other_way(way, depth),
                                            ),
                                            SplitWay::Inlay { .. } => Err(SplitError::Crossing),
                                        }
                                    });
                                match found {
                                    Ok(found) => taken.extend(found),
                                    Err(SplitError::Cancelled) => {
                                        return Err(SplitError::Cancelled);
                                    }
                                    Err(_) => {}
                                }
                            }
                        }
                    }
                }
                if !taken.is_empty() {
                    pieces.push((*color, taken));
                }
            }
        }
    }
    let mut parts = Vec::new();
    let pieces_count = pieces.len();
    for (color, triangles) in pieces {
        parts.push(solid.part(part, model, &triangles, color, None));
    }
    let rest = solid.rest();
    let triangles: Vec<[u32; 3]> = rest
        .iter()
        .map(|&at| solid.triangles[at as usize])
        .collect();
    let colors: Vec<Color> = rest.iter().map(|&at| solid.colors[at as usize]).collect();
    let rest_part = match main_color {
        Some(main) => {
            // Faces inside have the main color too.
            let colors: Vec<Color> = colors.iter().map(|color| color.or(main)).collect();
            if colors.iter().all(|&color| color == main) {
                solid.part(part, model, &triangles, main, None)
            } else {
                let mut kept = part.clone();
                kept.filament = main;
                solid.part(&kept, model, &triangles, main, Some(&colors))
            }
        }
        None => {
            let mut rest_part = solid.part(part, model, &triangles, part.filament, Some(&colors));
            rest_part.name.clone_from(&part.name);
            rest_part
        }
    };
    if pieces_count == 0 {
        return Err(SplitError::Crossing);
    }
    parts.insert(0, rest_part);
    Ok(parts)
}

/// A name for a color.
fn color_name(model: &Model, color: Color) -> String {
    match color {
        None => "no color".to_owned(),
        Some(number) => match model.palette.get(usize::from(number.get()) - 1) {
            Some(filament) => match &filament.name {
                Some(name) => format!("filament {number} ({name})"),
                None => format!("filament {number}"),
            },
            None => format!("filament {number}"),
        },
    }
}

/// A part's surface with every painted piece as a triangle of its own, and
/// points that touch made into one.
struct Flat {
    points: Vec<Point>,
    triangles: Vec<[u32; 3]>,
    colors: Vec<Color>,
    /// The triangle of the part's mesh that each one is part of.
    source: Vec<u32>,
}

impl Flat {
    fn of(part: &Part, progress: &Progress) -> Result<Self, SplitError> {
        let mesh = &part.mesh;
        let mut flat = Flat {
            points: Vec::new(),
            triangles: Vec::new(),
            colors: Vec::new(),
            source: Vec::new(),
        };
        let mut index: FxHashMap<[u32; 3], u32> = FxHashMap::default();
        let mut point = |corner: [f32; 3], points: &mut Vec<Point>| -> u32 {
            // -0 and 0 are the same place.
            let key = corner.map(|value| (value + 0.0).to_bits());
            *index.entry(key).or_insert_with(|| {
                points.push(corner.map(f64::from));
                (points.len() - 1) as u32
            })
        };
        // The corners of the mesh, welded once, for the triangles that are
        // not divided.
        let welded: Vec<u32> = mesh
            .points()
            .iter()
            .map(|&corner| point(corner, &mut flat.points))
            .collect();
        let total = mesh.triangles().len();
        flat.triangles.reserve(total);
        flat.colors.reserve(total);
        flat.source.reserve(total);
        for (at, triangle) in mesh.triangles().iter().enumerate() {
            progress.step(at, total)?;
            let push = |ids: [u32; 3], color: Color, flat: &mut Flat| {
                if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
                    flat.triangles.push(ids);
                    flat.colors.push(color.or(part.filament));
                    flat.source.push(at as u32);
                }
            };
            match &part.paint {
                Some(paint) if paint.is_divided(at) => {
                    let corners = triangle.map(|corner| mesh.points()[corner as usize]);
                    paint.pieces(at, corners, |corners, color| {
                        let ids = corners.map(|corner| point(corner, &mut flat.points));
                        push(ids, color, &mut flat);
                    });
                }
                Some(paint) => {
                    let ids = triangle.map(|corner| welded[corner as usize]);
                    push(ids, paint.whole(at), &mut flat);
                }
                None => push(
                    triangle.map(|corner| welded[corner as usize]),
                    None,
                    &mut flat,
                ),
            }
        }
        if !flat.join_sides() {
            return Err(SplitError::NotClosed);
        }
        Ok(flat)
    }

    /// Pieces of two triangles that are divided differently meet at points
    /// that lie on the side of the other. Those sides are divided there too.
    /// Returns true if the surface is closed then: each side is used once each
    /// way.
    fn join_sides(&mut self) -> bool {
        for _ in 0..8 {
            let edges = edge_counts(&self.triangles);
            let open: Vec<[u32; 2]> = edges
                .keys()
                .copied()
                .filter(|&[a, b]| !edges.contains_key(&[b, a]))
                .collect();
            if open.is_empty() {
                return edges.values().all(|&count| count == 1);
            }
            let length = open
                .iter()
                .map(|&[a, b]| distance(self.points[a as usize], self.points[b as usize]))
                .fold(0.0, f64::max)
                .max(1e-9);
            let cell = |point: Point| point.map(|value| (value / length).floor() as i64);
            // Only the cells that open sides go through.
            let mut grid: FxHashMap<[i64; 3], Vec<u32>> = FxHashMap::default();
            for &[a, b] in &open {
                let [lo, hi] = [cell(self.points[a as usize]), cell(self.points[b as usize])];
                for x in lo[0].min(hi[0])..=lo[0].max(hi[0]) {
                    for y in lo[1].min(hi[1])..=lo[1].max(hi[1]) {
                        for z in lo[2].min(hi[2])..=lo[2].max(hi[2]) {
                            grid.entry([x, y, z]).or_default();
                        }
                    }
                }
            }
            // Any point can be on a side: also one where two other pieces meet.
            let mut is_used = vec![false; self.points.len()];
            for &end in self.triangles.as_flattened() {
                if !std::mem::replace(&mut is_used[end as usize], true)
                    && let Some(list) = grid.get_mut(&cell(self.points[end as usize]))
                {
                    list.push(end);
                }
            }
            // The points on each open side, in order from its start.
            let mut on_side: FxHashMap<[u32; 2], Vec<u32>> = FxHashMap::default();
            for &[a, b] in &open {
                let (pa, pb) = (self.points[a as usize], self.points[b as usize]);
                let [lo, hi] = [cell(pa), cell(pb)];
                let mut found: Vec<(f64, u32)> = Vec::new();
                for x in lo[0].min(hi[0])..=lo[0].max(hi[0]) {
                    for y in lo[1].min(hi[1])..=lo[1].max(hi[1]) {
                        for z in lo[2].min(hi[2])..=lo[2].max(hi[2]) {
                            for &point in grid.get(&[x, y, z]).into_iter().flatten() {
                                if point == a || point == b {
                                    continue;
                                }
                                if let Some(along) = along_side(pa, pb, self.points[point as usize])
                                {
                                    found.push((along, point));
                                }
                            }
                        }
                    }
                }
                if !found.is_empty() {
                    found.sort_by(|x, y| x.0.total_cmp(&y.0));
                    on_side.insert([a, b], found.into_iter().map(|(_, point)| point).collect());
                }
            }
            if on_side.is_empty() {
                return false;
            }
            let mut triangles = Vec::with_capacity(self.triangles.len());
            let mut colors = Vec::with_capacity(self.triangles.len());
            let mut source = Vec::with_capacity(self.triangles.len());
            for (at, &triangle) in self.triangles.iter().enumerate() {
                let mut ring = Vec::new();
                for k in 0..3 {
                    let side = [triangle[k], triangle[(k + 1) % 3]];
                    ring.push(side[0]);
                    if let Some(inside) = on_side.get(&side) {
                        ring.extend(inside);
                    }
                }
                if ring.len() == 3 {
                    triangles.push(triangle);
                    colors.push(self.colors[at]);
                    source.push(self.source[at]);
                    continue;
                }
                for new in fan(&mut self.points, triangle, &ring) {
                    triangles.push(new);
                    colors.push(self.colors[at]);
                    source.push(self.source[at]);
                }
            }
            self.triangles = triangles;
            self.colors = colors;
            self.source = source;
        }
        let edges = edge_counts(&self.triangles);
        edges
            .iter()
            .all(|(&[a, b], &count)| edges.get(&[b, a]) == Some(&count) && count == 1)
    }

    fn size(&self) -> f64 {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for point in &self.points {
            for axis in 0..3 {
                lo[axis] = lo[axis].min(point[axis]);
                hi[axis] = hi[axis].max(point[axis]);
            }
        }
        distance(lo, hi).max(1e-9)
    }

    /// The triangle at a spot on the part's mesh.
    fn triangle_at(&self, part: &Part, target: Target) -> Option<u32> {
        let triangle = part.mesh.triangles().get(target.triangle)?;
        let original = triangle.map(|corner| part.mesh.points()[corner as usize].map(f64::from));
        let [u, v] = target.along.map(f64::from);
        let spot = add(
            original[0],
            add(
                scale(sub(original[1], original[0]), u),
                scale(sub(original[2], original[0]), v),
            ),
        );
        let mut best = None;
        let mut nearest = f64::MAX;
        for at in 0..self.triangles.len() {
            if self.source[at] as usize != target.triangle {
                continue;
            }
            let corners = self.triangles[at].map(|corner| self.points[corner as usize]);
            let gap = outside_by(corners, spot);
            if gap < nearest {
                nearest = gap;
                best = Some(at as u32);
            }
        }
        best
    }
}

/// How many times each side goes from one point to another.
fn edge_counts(triangles: &[[u32; 3]]) -> FxHashMap<[u32; 2], u32> {
    let mut edges: FxHashMap<[u32; 2], u32> =
        FxHashMap::with_capacity_and_hasher(triangles.len() * 3, Default::default());
    for triangle in triangles {
        for k in 0..3 {
            *edges
                .entry([triangle[k], triangle[(k + 1) % 3]])
                .or_default() += 1;
        }
    }
    edges
}

/// How far along the side from `a` to `b` a point is, if it lies on it
/// between the two.
fn along_side(a: Point, b: Point, point: Point) -> Option<f64> {
    let side = sub(b, a);
    let length = dot(side, side);
    let to = sub(point, a);
    let along = dot(to, side) / length;
    if along <= 1e-9 || along >= 1.0 - 1e-9 {
        return None;
    }
    let off = length_of(cross(side, to)) / length.sqrt();
    // Points come from halving sides in single precision, so they can be off
    // the line by a little of their own size.
    let rounding =
        4.0 * f64::from(f32::EPSILON) * a.iter().chain(&b).fold(1.0, |m: f64, v| m.max(v.abs()));
    (off <= 1e-6 * length.sqrt() + rounding).then_some(along)
}

/// Divides a triangle with points along its sides into triangles that meet
/// at its middle, which becomes a new point. The new ones go round the same
/// way.
fn fan(points: &mut Vec<Point>, triangle: [u32; 3], ring: &[u32]) -> Vec<[u32; 3]> {
    let corners = triangle.map(|corner| points[corner as usize]);
    points.push(scale(
        add(add(corners[0], corners[1]), corners[2]),
        1.0 / 3.0,
    ));
    let middle = (points.len() - 1) as u32;
    (0..ring.len())
        .map(|k| [ring[k], ring[(k + 1) % ring.len()], middle])
        .collect()
}

/// Zero for a spot inside the triangle, or more the further outside it is.
fn outside_by(corners: [Point; 3], spot: Point) -> f64 {
    let [a, b, c] = corners;
    let (u, v) = (sub(b, a), sub(c, a));
    let w = sub(spot, a);
    let (uu, uv, vv, wu, wv) = (dot(u, u), dot(u, v), dot(v, v), dot(w, u), dot(w, v));
    let below = (uu * vv - uv * uv).max(1e-30);
    let s = (vv * wu - uv * wv) / below;
    let t = (uu * wv - uv * wu) / below;
    (-s).max(0.0) + (-t).max(0.0) + (s + t - 1.0).max(0.0)
}

/// A color area: triangles of one color that touch along their sides.
struct Area {
    color: Color,
    triangles: Vec<u32>,
}

/// The flat surface with its colors, and which triangles are beside which.
struct Surface<'a> {
    flat: &'a Flat,
    colors: Vec<Color>,
    beside: Vec<[u32; 3]>,
}

impl<'a> Surface<'a> {
    fn new(flat: &'a Flat) -> Self {
        let mut owner: FxHashMap<[u32; 2], u32> = FxHashMap::default();
        for (at, triangle) in flat.triangles.iter().enumerate() {
            for k in 0..3 {
                owner.insert([triangle[k], triangle[(k + 1) % 3]], at as u32);
            }
        }
        let beside = flat
            .triangles
            .iter()
            .map(|triangle| {
                std::array::from_fn(|k| {
                    let [a, b] = [triangle[k], triangle[(k + 1) % 3]];
                    owner.get(&[b, a]).copied().unwrap_or(u32::MAX)
                })
            })
            .collect();
        Self {
            flat,
            colors: flat.colors.clone(),
            beside,
        }
    }

    fn areas(&self) -> Vec<Area> {
        let mut seen = vec![false; self.colors.len()];
        let mut areas = Vec::new();
        for start in 0..self.colors.len() {
            if seen[start] {
                continue;
            }
            seen[start] = true;
            let color = self.colors[start];
            let mut triangles = vec![start as u32];
            let mut waiting = vec![start as u32];
            while let Some(at) = waiting.pop() {
                for &next in &self.beside[at as usize] {
                    if next != u32::MAX
                        && !seen[next as usize]
                        && self.colors[next as usize] == color
                    {
                        seen[next as usize] = true;
                        triangles.push(next);
                        waiting.push(next);
                    }
                }
            }
            areas.push(Area { color, triangles });
        }
        areas
    }

    fn corners(&self, part: &Part, triangle: u32) -> [Point; 3] {
        self.flat.triangles[triangle as usize].map(|corner| {
            let point = self.flat.points[corner as usize].map(|value| value as f32);
            part.placement.apply(point).map(f64::from)
        })
    }

    /// In square millimetres, where the part is.
    fn area(&self, part: &Part, triangles: &[u32]) -> f64 {
        let one = |&triangle: &u32| {
            let [a, b, c] = self.corners(part, triangle);
            length_of(cross(sub(b, a), sub(c, a))) / 2.0
        };
        triangles.iter().map(one).sum()
    }

    fn middle(&self, part: &Part, triangles: &[u32]) -> [f32; 3] {
        let mut sum = [0.0; 3];
        for &triangle in triangles {
            let [a, b, c] = self.corners(part, triangle);
            sum = add(sum, add(add(a, b), c));
        }
        scale(sum, 1.0 / (3 * triangles.len().max(1)) as f64).map(|value| value as f32)
    }

    /// Gives each area smaller than `below` square millimetres the color it
    /// shares the longest edge with.
    fn merge_small(&mut self, part: &Part, below: f64) {
        if below <= 0.0 {
            return;
        }
        let mut areas: Vec<(f64, Area)> = self
            .areas()
            .into_iter()
            .map(|area| (self.area(part, &area.triangles), area))
            .filter(|(size, _)| *size < below)
            .collect();
        areas.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, area) in areas {
            let color = self.colors[area.triangles[0] as usize];
            let mut shared: FxHashMap<Color, f64> = FxHashMap::default();
            for &at in &area.triangles {
                let triangle = self.flat.triangles[at as usize];
                for (k, &next) in self.beside[at as usize].iter().enumerate() {
                    if next == u32::MAX || self.colors[next as usize] == color {
                        continue;
                    }
                    let [a, b] = [triangle[k], triangle[(k + 1) % 3]];
                    let length =
                        distance(self.flat.points[a as usize], self.flat.points[b as usize]);
                    *shared.entry(self.colors[next as usize]).or_default() += length;
                }
            }
            if let Some((&new, _)) = shared.iter().max_by(|a, b| a.1.total_cmp(b.1)) {
                for &at in &area.triangles {
                    self.colors[at as usize] = new;
                }
            }
        }
    }
}

/// The part as it is cut into pieces: areas are taken away, and the faces
/// that close them are added, turned around.
struct Solid {
    points: Vec<Point>,
    triangles: Vec<[u32; 3]>,
    colors: Vec<Color>,
    is_left: Vec<bool>,
    /// The triangle that each side belongs to, going from one point to the
    /// other.
    owner: FxHashMap<[u32; 2], u32>,
    size: f64,
    /// What is left, in cubic units of the part.
    volume: f64,
}

impl Solid {
    fn new(flat: &Flat, colors: &[Color], size: f64) -> Self {
        let mut owner: FxHashMap<[u32; 2], u32> = FxHashMap::default();
        for (at, triangle) in flat.triangles.iter().enumerate() {
            for k in 0..3 {
                owner.insert([triangle[k], triangle[(k + 1) % 3]], at as u32);
            }
        }
        let mut solid = Self {
            points: flat.points.clone(),
            triangles: flat.triangles.clone(),
            colors: colors.to_vec(),
            is_left: vec![true; flat.triangles.len()],
            owner,
            size,
            volume: 0.0,
        };
        solid.volume = volume(&solid.points, &solid.triangles);
        solid
    }

    fn volume(&self) -> f64 {
        self.volume
    }

    /// Takes an area away, and returns it with the faces that close it.
    fn take(
        &mut self,
        area: &[u32],
        whole: f64,
        way: SplitWay,
    ) -> Result<Vec<[u32; 3]>, SplitError> {
        let mut inside = vec![false; self.triangles.len()];
        for &at in area {
            inside[at as usize] = true;
        }
        let loops = self.loops(area, &inside);
        let mut new_points: Vec<Point> = Vec::new();
        let mut faces: Vec<[u32; 3]> = Vec::new();
        match way {
            SplitWay::Through => {
                for group in group_loops(&self.points, &loops, self.size) {
                    let base = (self.points.len() + new_points.len()) as u32;
                    let (points, triangles) = face_across(&self.points, &group, base)
                        .or_else(|| straightened(&self.points, &group, base))
                        .ok_or(SplitError::Crossing)?;
                    new_points.extend(points);
                    faces.extend(triangles);
                }
            }
            SplitWay::Inlay { depth } => {
                // An area that faces mostly one way is moved straight that
                // way, which gives straight walls that are easy to print. If
                // that crosses something, the inside is built from cubes.
                let first = self.points.len();
                if let Some(straight) = self.moved(area, &loops, depth) {
                    self.points.extend(straight.0.iter().copied());
                    let slack = self.slack(&loops);
                    let crosses = self.crosses(&straight.1, &loops, first, slack);
                    self.points.truncate(first);
                    if !crosses {
                        (new_points, faces) = straight;
                    }
                }
                if faces.is_empty() {
                    (new_points, faces) = self.inlay(area, &loops, depth)?;
                }
            }
        }
        let before = self.points.len();
        self.points.extend(new_points);
        let slack = self.slack(&loops);
        let piece: Vec<[u32; 3]> = area
            .iter()
            .map(|&at| self.triangles[at as usize])
            .chain(faces.iter().copied())
            .collect();
        let piece_volume = volume(&self.points, &piece);
        let left = self.volume - piece_volume;
        let tiny = 1e-6 * whole.abs();
        // A face that lies almost on the area itself, as across a flat
        // painted floor, would make a part as thin as paper.
        let surface: f64 = area
            .iter()
            .map(|&at| {
                let [a, b, c] =
                    self.triangles[at as usize].map(|corner| self.points[corner as usize]);
                length_of(cross(sub(b, a), sub(c, a))) / 2.0
            })
            .sum();
        let thin = piece_volume < THINNEST * surface;
        if piece_volume <= tiny
            || thin
            || left <= tiny
            || self.crosses(&faces, &loops, before, slack)
        {
            self.points.truncate(before);
            return Err(SplitError::Crossing);
        }
        for &at in area {
            self.is_left[at as usize] = false;
            let triangle = self.triangles[at as usize];
            for k in 0..3 {
                self.owner.remove(&[triangle[k], triangle[(k + 1) % 3]]);
            }
        }
        for &[a, b, c] in &faces {
            let at = self.triangles.len() as u32;
            let turned = [a, c, b];
            self.triangles.push(turned);
            self.colors.push(None);
            self.is_left.push(true);
            for k in 0..3 {
                self.owner.insert([turned[k], turned[(k + 1) % 3]], at);
            }
        }
        self.volume = left;
        Ok(piece)
    }

    /// How far a face may bend right beside the edge of an area: twice the
    /// length of its sides on average.
    fn slack(&self, loops: &[Vec<u32>]) -> f64 {
        let rims: Vec<f64> = loops
            .iter()
            .flat_map(|ring| {
                (0..ring.len()).map(|k| {
                    distance(
                        self.points[ring[k] as usize],
                        self.points[ring[(k + 1) % ring.len()] as usize],
                    )
                })
            })
            .collect();
        2.0 * rims.iter().sum::<f64>() / rims.len().max(1) as f64
    }

    /// An area that faces mostly one way, copied `depth` inwards the other
    /// way, and joined to the copy by walls along its edges. `None` for an
    /// area that faces many ways, such as a band round a box. The copy can't
    /// fold, but its walls can cross the area where it is steep, so this must
    /// be checked.
    fn moved(
        &self,
        area: &[u32],
        loops: &[Vec<u32>],
        depth: f64,
    ) -> Option<(Vec<Point>, Vec<[u32; 3]>)> {
        let mut facing = [0.0; 3];
        let mut surface = 0.0;
        for &at in area {
            let [a, b, c] = self.triangles[at as usize].map(|corner| self.points[corner as usize]);
            let across = cross(sub(b, a), sub(c, a));
            facing = add(facing, across);
            surface += length_of(across);
        }
        if length_of(facing) < 0.5 * surface {
            return None;
        }
        let inwards = scale(unit(facing), -depth);
        let base = self.points.len() as u32;
        let mut copy_of: FxHashMap<u32, u32> = FxHashMap::default();
        let mut new_points = Vec::new();
        let mut copy = |corner: u32, new_points: &mut Vec<Point>| -> u32 {
            *copy_of.entry(corner).or_insert_with(|| {
                new_points.push(add(self.points[corner as usize], inwards));
                base + new_points.len() as u32 - 1
            })
        };
        let mut faces = Vec::new();
        for &at in area {
            let [a, b, c] = self.triangles[at as usize].map(|corner| copy(corner, &mut new_points));
            faces.push([a, c, b]);
        }
        for ring in loops {
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let (a2, b2) = (copy(a, &mut new_points), copy(b, &mut new_points));
                faces.push([b, a, a2]);
                faces.push([b, a2, b2]);
            }
        }
        Some((new_points, faces))
    }

    /// An inlay: the area made `depth` thick, with an inner side built from a
    /// grid of cubes, which can't fold. Returns the new points and the faces
    /// that close the area.
    fn inlay(
        &self,
        area: &[u32],
        loops: &[Vec<u32>],
        depth: f64,
    ) -> Result<(Vec<Point>, Vec<[u32; 3]>), SplitError> {
        shell::inner_side(
            &self.points,
            &self.triangles,
            &self.is_left,
            area,
            loops,
            depth,
            self.points.len() as u32,
            &Progress::default(),
        )?
        .ok_or(SplitError::Crossing)
    }

    /// The edges of an area, as closed loops that go round it the same way
    /// as its triangles.
    fn loops(&self, area: &[u32], inside: &[bool]) -> Vec<Vec<u32>> {
        let is_inside = |at: u32| inside.get(at as usize).copied().unwrap_or(false);
        let mut done: FxHashSet<[u32; 2]> = FxHashSet::default();
        let mut loops = Vec::new();
        for &start_triangle in area {
            let triangle = self.triangles[start_triangle as usize];
            for k in 0..3 {
                let edge = [triangle[k], triangle[(k + 1) % 3]];
                let other = self.owner.get(&[edge[1], edge[0]]).copied();
                if other.is_some_and(is_inside) || done.contains(&edge) {
                    continue;
                }
                let mut ring = Vec::new();
                let (mut edge, mut at) = (edge, start_triangle);
                loop {
                    done.insert(edge);
                    ring.push(edge[0]);
                    // Turn round the end of the edge, through the area, to
                    // the next edge that has the outside beside it.
                    let end = edge[1];
                    let mut current = at;
                    let next = loop {
                        let corners = self.triangles[current as usize];
                        let k = corners
                            .iter()
                            .position(|&corner| corner == end)
                            .unwrap_or(0);
                        let after = corners[(k + 1) % 3];
                        match self.owner.get(&[after, end]).copied() {
                            Some(beside) if is_inside(beside) => current = beside,
                            _ => break ([end, after], current),
                        }
                    };
                    (edge, at) = next;
                    if done.contains(&edge) || ring.len() > self.triangles.len() {
                        break;
                    }
                }
                loops.push(ring);
            }
        }
        loops
    }

    /// True if a new face goes through the surface, or through itself.
    fn crosses(
        &self,
        faces: &[[u32; 3]],
        loops: &[Vec<u32>],
        first_new: usize,
        slack: f64,
    ) -> bool {
        if faces.is_empty() {
            return false;
        }
        // Points of the edge, and new points right beside it.
        let rim_key = |point: Point| point.map(|value| (value / slack).floor() as i64);
        let mut rim_grid: FxHashSet<[i64; 3]> = FxHashSet::default();
        for &corner in loops.iter().flatten() {
            rim_grid.insert(rim_key(self.points[corner as usize]));
        }
        let near_rim: FxHashSet<u32> = (first_new..self.points.len())
            .filter(|&at| {
                let key = rim_key(self.points[at]);
                (-1..=1).any(|x| {
                    (-1..=1).any(|y| {
                        (-1..=1).any(|z| rim_grid.contains(&[key[0] + x, key[1] + y, key[2] + z]))
                    })
                })
            })
            .map(|at| at as u32)
            .collect();
        let is_rim = |corner: u32| (corner as usize) < first_new || near_rim.contains(&corner);
        let corners = |triangle: &[u32; 3]| triangle.map(|corner| self.points[corner as usize]);
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        let mut edge = 0.0;
        for face in faces {
            let points = corners(face);
            for point in points {
                for axis in 0..3 {
                    lo[axis] = lo[axis].min(point[axis]);
                    hi[axis] = hi[axis].max(point[axis]);
                }
            }
            edge += distance(points[0], points[1]);
        }
        let cell = (edge / faces.len() as f64 * 2.0).max(self.size * 1e-4);
        let key = |point: Point| point.map(|value| (value / cell).floor() as i64);
        let mut grid: FxHashMap<[i64; 3], Vec<u32>> = FxHashMap::default();
        let reach = |points: &[Point; 3]| {
            let lo: [f64; 3] =
                std::array::from_fn(|axis| points.iter().map(|p| p[axis]).fold(f64::MAX, f64::min));
            let hi: [f64; 3] =
                std::array::from_fn(|axis| points.iter().map(|p| p[axis]).fold(f64::MIN, f64::max));
            (key(lo), key(hi))
        };
        for (at, face) in faces.iter().enumerate() {
            let (a, b) = reach(&corners(face));
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        grid.entry([x, y, z]).or_default().push(at as u32);
                    }
                }
            }
        }
        let boxes: Vec<([f64; 3], [f64; 3])> = faces
            .iter()
            .map(|face| {
                let points = corners(face);
                (
                    std::array::from_fn(|axis| {
                        points.iter().map(|p| p[axis]).fold(f64::MAX, f64::min)
                    }),
                    std::array::from_fn(|axis| {
                        points.iter().map(|p| p[axis]).fold(f64::MIN, f64::max)
                    }),
                )
            })
            .collect();
        // Marks the faces tried for the triangle now, by its round.
        let mut tried = vec![0_u32; faces.len()];
        let mut round = 0_u32;
        let mut meets = |triangle: &[u32; 3], skip_below: Option<u32>| {
            let points = corners(triangle);
            let (a, b) = reach(&points);
            let low: [f64; 3] =
                std::array::from_fn(|axis| points.iter().map(|p| p[axis]).fold(f64::MAX, f64::min));
            let high: [f64; 3] =
                std::array::from_fn(|axis| points.iter().map(|p| p[axis]).fold(f64::MIN, f64::max));
            round += 1;
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        for &at in grid.get(&[x, y, z]).into_iter().flatten() {
                            if skip_below.is_some_and(|below| at <= below)
                                || tried[at as usize] == round
                            {
                                continue;
                            }
                            tried[at as usize] = round;
                            let (face_low, face_high) = boxes[at as usize];
                            if (0..3).any(|axis| {
                                face_low[axis] > high[axis] || face_high[axis] < low[axis]
                            }) {
                                continue;
                            }
                            let face = &faces[at as usize];
                            if face.iter().any(|corner| triangle.contains(corner)) {
                                continue;
                            }
                            let Some(spot) = triangles_cross(points, corners(face)) else {
                                continue;
                            };
                            // Right beside the edge of the area, the surface
                            // can bend by a piece of paint. That is too
                            // little to matter.
                            let is_at_edge = face.iter().any(|&corner| {
                                is_rim(corner)
                                    && distance(self.points[corner as usize], spot) < slack
                            });
                            if !is_at_edge {
                                return true;
                            }
                        }
                    }
                }
            }
            false
        };
        for (at, triangle) in self.triangles.iter().enumerate() {
            if !self.is_left[at] {
                continue;
            }
            let points = corners(triangle);
            if (0..3).any(|axis| {
                points.iter().all(|p| p[axis] < lo[axis])
                    || points.iter().all(|p| p[axis] > hi[axis])
            }) {
                continue;
            }
            if meets(triangle, None) {
                return true;
            }
        }
        faces
            .iter()
            .enumerate()
            .any(|(at, face)| meets(face, Some(at as u32)))
    }

    /// The triangles that are left.
    fn rest(&self) -> Vec<u32> {
        (0..self.triangles.len() as u32)
            .filter(|&at| self.is_left[at as usize])
            .collect()
    }

    /// A new part made of some triangles. `colors`, if given, has the color of
    /// each, and `None` for the part's own.
    fn part(
        &self,
        old: &Part,
        model: &Model,
        triangles: &[[u32; 3]],
        color: Color,
        colors: Option<&[Color]>,
    ) -> Part {
        let points = self
            .points
            .iter()
            .map(|point| point.map(|value| value as f32))
            .collect();
        let mesh = Mesh::new(points, triangles.to_vec()).without_loose_points();
        let paint = colors.and_then(|colors| {
            let mut paint = Paint::default();
            for &each in colors {
                paint.push(each.filter(|&each| Some(each) != old.filament));
            }
            (!paint.is_bare()).then(|| Arc::new(paint))
        });
        let filament = if colors.is_some() {
            old.filament
        } else {
            color
        };
        Part {
            name: format!("{} {}", old.name, color_name(model, filament))
                .trim()
                .to_owned(),
            mesh: Arc::new(mesh),
            placement: old.placement,
            group: old.group,
            filament,
            paint,
        }
    }
}

fn volume(points: &[Point], triangles: &[[u32; 3]]) -> f64 {
    triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|corner| points[corner as usize]);
            dot(a, cross(b, c))
        })
        .sum::<f64>()
        / 6.0
}

/// Loops that lie flat in one plane, one inside another, such as the outside
/// and inside of the letter O, share one face. Others get one each. The
/// largest loop of a group comes first.
fn group_loops<'a>(points: &[Point], loops: &'a [Vec<u32>], size: f64) -> Vec<Vec<&'a [u32]>> {
    let info: Vec<(Point, Point, f64, bool, f64)> = loops
        .iter()
        .map(|ring| {
            let at = |k: usize| points[ring[k % ring.len()] as usize];
            let mut up = [0.0; 3];
            for k in 0..ring.len() {
                up = add(up, cross(at(k), at(k + 1)));
            }
            let middle = scale(
                (0..ring.len()).fold([0.0; 3], |sum, k| add(sum, at(k))),
                1.0 / ring.len() as f64,
            );
            let up_unit = unit(up);
            let spread = ring
                .iter()
                .map(|&corner| dot(sub(points[corner as usize], middle), up_unit).abs())
                .fold(0.0, f64::max);
            let area = length_of(up) / 2.0;
            // Paint edges follow the surface to within a little, so a loop
            // that is nearly flat counts as flat.
            let near = 0.01 * area.sqrt() + 1e-6 * size;
            (up_unit, middle, area, spread <= near, near)
        })
        .collect();
    let mut order: Vec<usize> = (0..loops.len()).collect();
    order.sort_by(|a, b| info[*b].2.total_cmp(&info[*a].2));
    let mut taken = vec![false; loops.len()];
    let mut groups = Vec::new();
    for &first in &order {
        if taken[first] {
            continue;
        }
        taken[first] = true;
        let mut group = vec![loops[first].as_slice()];
        let (up, middle, _, is_flat, near) = info[first];
        if is_flat {
            let (u, v) = across(up);
            let flat = |point: Point| {
                let d = sub(point, middle);
                (dot(d, u), dot(d, v))
            };
            let outline: Vec<(f64, f64)> = loops[first]
                .iter()
                .map(|&corner| flat(points[corner as usize]))
                .collect();
            for &other in &order {
                let (other_up, other_middle, _, other_flat, _) = info[other];
                if taken[other]
                    || !other_flat
                    || dot(other_up, up).abs() < 0.999
                    || dot(sub(other_middle, middle), up).abs() > near
                {
                    continue;
                }
                let (x, y) = flat(points[loops[other][0] as usize]);
                if is_inside(&[outline.as_slice()], x, y) {
                    taken[other] = true;
                    group.push(loops[other].as_slice());
                }
            }
        }
        groups.push(group);
    }
    groups
}

/// Two directions at right angles to `up` and to each other.
fn across(up: Point) -> (Point, Point) {
    let helper = if up[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = unit(cross(helper, up));
    (u, cross(up, u))
}

/// Even-odd: inside an odd number of outlines.
fn is_inside(outlines: &[&[(f64, f64)]], x: f64, y: f64) -> bool {
    let mut odd = false;
    for outline in outlines {
        let n = outline.len();
        for k in 0..n {
            let ((x0, y0), (x1, y1)) = (outline[k], outline[(k + 1) % n]);
            if (y0 > y) != (y1 > y) && x < x0 + (y - y0) / (y1 - y0) * (x1 - x0) {
                odd = !odd;
            }
        }
    }
    odd
}

/// Answers [`is_inside`] quickly for many spots: the sides of the outlines
/// are sorted into rows by height, so each spot looks only at the sides in
/// its row.
struct Inside {
    low: f64,
    row_height: f64,
    rows: Vec<Vec<[(f64, f64); 2]>>,
}

impl Inside {
    fn new(outlines: &[&[(f64, f64)]]) -> Self {
        let sides = outlines.iter().map(|outline| outline.len()).sum::<usize>();
        let (low, high) = outlines
            .iter()
            .flat_map(|outline| outline.iter())
            .fold((f64::MAX, f64::MIN), |(low, high), &(_, y)| {
                (low.min(y), high.max(y))
            });
        let count = sides.clamp(1, 4096);
        let row_height = ((high - low) / count as f64).max(1e-12);
        let mut rows = vec![Vec::new(); count];
        for outline in outlines {
            let n = outline.len();
            for k in 0..n {
                let (p, q) = (outline[k], outline[(k + 1) % n]);
                let from = ((p.1.min(q.1) - low) / row_height).floor().max(0.0) as usize;
                let to = ((p.1.max(q.1) - low) / row_height).floor().max(0.0) as usize;
                for row in rows.iter_mut().take(to + 1).skip(from) {
                    row.push([p, q]);
                }
            }
        }
        Self {
            low,
            row_height,
            rows,
        }
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        let row = (y - self.low) / self.row_height;
        if row < 0.0 {
            return false;
        }
        let Some(sides) = self.rows.get(row.floor() as usize) else {
            return false;
        };
        let mut odd = false;
        for &[(x0, y0), (x1, y1)] in sides {
            if (y0 > y) != (y1 > y) && x < x0 + (y - y0) / (y1 - y0) * (x1 - x0) {
                odd = !odd;
            }
        }
        odd
    }
}

/// The least average thickness of a part made by a through cut, in the
/// part's own units, which are millimetres in nearly every file.
const THINNEST: f64 = 0.05;

/// Rounds of smoothing that pull the face towards the smallest surface
/// across its loops.
const SMOOTHING: usize = 3000;

/// A face across one or more loops: the loops are laid flat on the plane that
/// fits the first best, filled with triangles, and smoothed. Its edges go the
/// other way round from the loops, so it closes the area they go round.
/// Returns its new points, which are numbered from `base`, and its triangles.
/// `None` if a loop crosses itself when it is laid flat.
fn face_across(
    points: &[Point],
    loops: &[&[u32]],
    base: u32,
) -> Option<(Vec<Point>, Vec<[u32; 3]>)> {
    let outer = loops[0];
    let count = outer.len();
    let at = |ring: &[u32], k: usize| points[ring[k % ring.len()] as usize];
    let mut up = [0.0; 3];
    for k in 0..count {
        up = add(up, cross(at(outer, k), at(outer, k + 1)));
    }
    let up = unit(up);
    let middle = scale(
        (0..count).fold([0.0; 3], |sum, k| add(sum, at(outer, k))),
        1.0 / count as f64,
    );
    let (u, v) = across(up);
    let flat = |point: Point| {
        let d = sub(point, middle);
        (dot(d, u), dot(d, v))
    };
    let outlines: Vec<Vec<(f64, f64)>> = loops
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|&corner| flat(points[corner as usize]))
                .collect()
        })
        .collect();
    let outline_refs: Vec<&[(f64, f64)]> = outlines.iter().map(Vec::as_slice).collect();
    let inside = Inside::new(&outline_refs);
    let mut flat_face = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
    let mut point_of: FxHashMap<usize, u32> = FxHashMap::default();
    let mut place_of: FxHashMap<u32, (usize, usize)> = FxHashMap::default();
    for (which, ring) in loops.iter().enumerate() {
        let mut handles = Vec::with_capacity(ring.len());
        for (k, &(x, y)) in outlines[which].iter().enumerate() {
            let handle = flat_face.insert(Point2::new(x, y)).ok()?;
            point_of.entry(handle.index()).or_insert(ring[k]);
            place_of.insert(ring[k], (which, k));
            handles.push(handle);
        }
        for k in 0..ring.len() {
            let (a, b) = (handles[k], handles[(k + 1) % ring.len()]);
            if a == b || !flat_face.can_add_constraint(a, b) {
                return None;
            }
            flat_face.add_constraint(a, b);
        }
    }
    // Points inside, on a grid about as fine as the loop.
    let all: Vec<(f64, f64)> = outlines.concat();
    let (lo, hi) = all.iter().fold(
        ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
        |(lo, hi), &(x, y)| ((lo.0.min(x), lo.1.min(y)), (hi.0.max(x), hi.1.max(y))),
    );
    let width = ((hi.0 - lo.0).powi(2) + (hi.1 - lo.1).powi(2)).sqrt();
    let average = (0..count)
        .map(|k| distance(at(outer, k), at(outer, k + 1)))
        .sum::<f64>()
        / count as f64;
    let step = (average * 1.5).max(width / 120.0).max(1e-9);
    let key = |x: f64, y: f64| ((x / step).floor() as i64, (y / step).floor() as i64);
    let mut near: FxHashMap<(i64, i64), Vec<(f64, f64)>> = FxHashMap::default();
    for &(x, y) in &all {
        near.entry(key(x, y)).or_default().push((x, y));
    }
    let mut new_points: Vec<Point> = Vec::new();
    type Flat2 = ConstrainedDelaunayTriangulation<Point2<f64>>;
    let add_point = |x: f64,
                     y: f64,
                     flat_face: &mut Flat2,
                     point_of: &mut FxHashMap<usize, u32>,
                     new_points: &mut Vec<Point>| {
        if let Ok(handle) = flat_face.insert(Point2::new(x, y)) {
            point_of.entry(handle.index()).or_insert_with(|| {
                new_points.push(add(middle, add(scale(u, x), scale(v, y))));
                base + new_points.len() as u32 - 1
            });
        }
    };
    let mut x = lo.0 + step / 2.0;
    while x < hi.0 {
        let mut y = lo.1 + step / 2.0;
        while y < hi.1 {
            let (cx, cy) = key(x, y);
            let is_near = (-1..=1).any(|dx| {
                (-1..=1).any(|dy| {
                    near.get(&(cx + dx, cy + dy)).is_some_and(|list| {
                        list.iter().any(|&(px, py)| {
                            (px - x).powi(2) + (py - y).powi(2) < (0.6 * step).powi(2)
                        })
                    })
                })
            });
            if !is_near && inside.contains(x, y) {
                add_point(x, y, &mut flat_face, &mut point_of, &mut new_points);
            }
            y += step;
        }
        x += step;
    }
    let first = &outlines[0];
    let turn: f64 = (0..count)
        .map(|k| first[k].0 * first[(k + 1) % count].1 - first[(k + 1) % count].0 * first[k].1)
        .sum();
    // Triangles from one loop point to another that is not next to it would
    // join two sides of the area that the mesh already joins. Divide them.
    let mut triangles;
    let mut rounds = 0;
    loop {
        triangles = Vec::new();
        let mut chords = Vec::new();
        for face in flat_face.inner_faces() {
            let handles = face.vertices();
            let spots = handles.map(|handle| {
                let position = handle.position();
                (position.x, position.y)
            });
            let cx = (spots[0].0 + spots[1].0 + spots[2].0) / 3.0;
            let cy = (spots[0].1 + spots[1].1 + spots[2].1) / 3.0;
            if !inside.contains(cx, cy) {
                continue;
            }
            let corners = handles.map(|handle| point_of[&handle.fix().index()]);
            for k in 0..3 {
                let pair = (
                    place_of.get(&corners[k]),
                    place_of.get(&corners[(k + 1) % 3]),
                );
                if let (Some(&(ring_a, a)), Some(&(ring_b, b))) = pair {
                    let n = loops[ring_a].len();
                    let gap = (a + n - b) % n;
                    if ring_a != ring_b || (gap != 1 && gap != n - 1) {
                        let (p, q) = (spots[k], spots[(k + 1) % 3]);
                        chords.push(((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0));
                    }
                }
            }
            let [a, b, c] = corners;
            triangles.push(if turn > 0.0 { [a, c, b] } else { [a, b, c] });
        }
        rounds += 1;
        if chords.is_empty() {
            break;
        }
        if rounds > 8 {
            return None;
        }
        for (x, y) in chords {
            add_point(x, y, &mut flat_face, &mut point_of, &mut new_points);
        }
    }
    // Smooth the points inside towards the average of their neighbors.
    let mut neighbors: Vec<Vec<u32>> = vec![Vec::new(); new_points.len()];
    for triangle in &triangles {
        for k in 0..3 {
            let (a, b) = (triangle[k], triangle[(k + 1) % 3]);
            if a >= base {
                neighbors[(a - base) as usize].push(b);
            }
        }
    }
    // Only the height above the flat layout changes, so that the triangles
    // can't fold over each other: each point's height becomes the average of
    // its neighbors', which makes the face as smooth as it can be.
    let height = |point: Point| dot(sub(point, middle), up);
    let mut heights: Vec<f64> = vec![0.0; new_points.len()];
    let fixed: FxHashMap<u32, f64> = loops
        .iter()
        .flat_map(|ring| ring.iter())
        .map(|&corner| (corner, height(points[corner as usize])))
        .collect();
    let limit = 1e-7 * width.max(1e-9);
    for _ in 0..SMOOTHING {
        let mut change: f64 = 0.0;
        for k in 0..new_points.len() {
            let around = &neighbors[k];
            if around.is_empty() {
                continue;
            }
            let sum: f64 = around
                .iter()
                .map(|&corner| {
                    if corner >= base {
                        heights[(corner - base) as usize]
                    } else {
                        fixed.get(&corner).copied().unwrap_or(0.0)
                    }
                })
                .sum();
            let new = sum / around.len() as f64;
            change = change.max((new - heights[k]).abs());
            heights[k] = new;
        }
        if change < limit {
            break;
        }
    }
    for (point, height) in new_points.iter_mut().zip(heights) {
        *point = add(*point, scale(up, height));
    }
    Some((new_points, triangles))
}

/// Rounds of smoothing that straighten a jagged loop.
const STRAIGHTENING: usize = 8;

/// A face across loops that can't be laid flat as they are: where a painted
/// edge steps up a steep wall, its points land on each other or turn back
/// when seen along the face. The face is built across straightened copies of
/// the loops instead, a little inside them, and a strip joins each loop to
/// its copy. Only the face's own points move; the model's stay where they are.
fn straightened(
    points: &[Point],
    loops: &[&[u32]],
    base: u32,
) -> Option<(Vec<Point>, Vec<[u32; 3]>)> {
    let outer = loops[0];
    let at = |ring: &[u32], k: usize| points[ring[k % ring.len()] as usize];
    let mut up = [0.0; 3];
    for k in 0..outer.len() {
        up = add(up, cross(at(outer, k), at(outer, k + 1)));
    }
    let up = unit(up);
    let middle = scale(
        (0..outer.len()).fold([0.0; 3], |sum, k| add(sum, at(outer, k))),
        1.0 / outer.len() as f64,
    );
    let (u, v) = across(up);
    // Seen along `up`, the loops go round the face anticlockwise, so the
    // face is on their left.
    let mut new_points: Vec<Point> = Vec::new();
    let mut copies: Vec<Vec<u32>> = Vec::new();
    for ring in loops {
        let count = ring.len();
        let average = (0..count)
            .map(|k| distance(at(ring, k), at(ring, k + 1)))
            .sum::<f64>()
            / count.max(1) as f64;
        let mut flat: Vec<Point> = (0..count)
            .map(|k| {
                let d = sub(at(ring, k), middle);
                [dot(d, u), dot(d, v), dot(d, up)]
            })
            .collect();
        for _ in 0..STRAIGHTENING {
            flat = (0..count)
                .map(|k| {
                    let before = flat[(k + count - 1) % count];
                    let after = flat[(k + 1) % count];
                    scale(add(add(before, after), scale(flat[k], 2.0)), 0.25)
                })
                .collect();
        }
        let gap = 0.5 * average;
        let mut kept: Vec<Point> = Vec::new();
        let apart = |a: Point, b: Point| (a[0] - b[0]).hypot(a[1] - b[1]);
        for k in 0..count {
            let way = sub(flat[(k + 1) % count], flat[(k + count - 1) % count]);
            let length = way[0].hypot(way[1]);
            if length == 0.0 {
                continue;
            }
            let left = [-way[1] / length, way[0] / length, 0.0];
            let point = add(flat[k], scale(left, gap));
            if kept.last().is_none_or(|&last| apart(last, point) >= gap) {
                kept.push(point);
            }
        }
        while kept.len() > 3 && apart(kept[0], kept[kept.len() - 1]) < gap {
            kept.pop();
        }
        if kept.len() < 3 {
            return None;
        }
        let mut copy = Vec::with_capacity(kept.len());
        for [x, y, h] in kept {
            copy.push(base + new_points.len() as u32);
            new_points.push(add(
                middle,
                add(add(scale(u, x), scale(v, y)), scale(up, h)),
            ));
        }
        copies.push(copy);
    }
    // Numbered as they will be, after the new points of other faces.
    let mut all = points.to_vec();
    all.resize(base as usize, [0.0; 3]);
    all.extend(new_points.iter().copied());
    let refs: Vec<&[u32]> = copies.iter().map(Vec::as_slice).collect();
    let (face_points, mut faces) = face_across(&all, &refs, base + new_points.len() as u32)?;
    drop(all);
    new_points.extend(face_points);
    let point = |corner: u32| {
        if corner >= base {
            new_points[(corner - base) as usize]
        } else {
            points[corner as usize]
        }
    };
    for (ring, copy) in loops.iter().zip(&copies) {
        faces.extend(shell::strip(ring, copy, &point));
    }
    Some((new_points, faces))
}

/// Where two triangles go through each other, if they do.
pub(crate) fn triangles_cross(a: [Point; 3], b: [Point; 3]) -> Option<Point> {
    (0..3).find_map(|k| {
        side_through(a[k], a[(k + 1) % 3], b).or_else(|| side_through(b[k], b[(k + 1) % 3], a))
    })
}

/// Where the side from `p` to `q` goes through the inside of a triangle.
fn side_through(p: Point, q: Point, triangle: [Point; 3]) -> Option<Point> {
    let e1 = sub(triangle[1], triangle[0]);
    let e2 = sub(triangle[2], triangle[0]);
    let d = sub(q, p);
    let h = cross(d, e2);
    let a = dot(e1, h);
    if a.abs() < 1e-14 * length_of(e1) * length_of(e2) * length_of(d) {
        return None;
    }
    let f = 1.0 / a;
    let s = sub(p, triangle[0]);
    let u = f * dot(s, h);
    if !(1e-9..=1.0 - 1e-9).contains(&u) {
        return None;
    }
    let qv = cross(s, e1);
    let v = f * dot(d, qv);
    if v < 1e-9 || u + v > 1.0 - 1e-9 {
        return None;
    }
    let t = f * dot(e2, qv);
    (1e-9..=1.0 - 1e-9)
        .contains(&t)
        .then(|| add(p, scale(d, t)))
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: Point, by: f64) -> Point {
    [a[0] * by, a[1] * by, a[2] * by]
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

fn length_of(a: Point) -> f64 {
    dot(a, a).sqrt()
}

fn distance(a: Point, b: Point) -> f64 {
    length_of(sub(a, b))
}

fn unit(a: Point) -> Point {
    let length = length_of(a);
    if length > 0.0 {
        scale(a, 1.0 / length)
    } else {
        a
    }
}
