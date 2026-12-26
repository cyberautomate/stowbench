//! Changes to colors: the palette, and filling an area with one filament.

use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::model::{Mesh, Model, Part, Placement};
use crate::paint::{Filament, FilamentNumber, MOST_FILAMENTS, Outline, Paint, Spot};
use crate::progress::{Cancelled, Progress};
use crate::tree::{cross_f64, dot_f64, minus_f64, through};

/// A change to the list of filaments.
#[derive(Clone, Debug, PartialEq)]
pub enum PaletteChange {
    /// Puts filaments at the end of the list. If it was empty, the model has
    /// no colors yet, and all of it gets the first one.
    Add(Vec<Filament>),
    /// Gives a filament another name or color, everywhere it is used.
    Change {
        number: FilamentNumber,
        filament: Filament,
    },
    /// Takes a filament off the list. The ones after it move up. Where it was
    /// used, the replacement takes its place.
    Remove {
        number: FilamentNumber,
        replacement: Option<FilamentNumber>,
    },
}

/// A spot on the surface of a model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// The position in [`Model::parts`].
    pub part: usize,
    /// The position in the triangles of the part's mesh.
    pub triangle: usize,
    /// How far the spot is along the way from the first corner to the second,
    /// and from the first to the third. Both are from 0 to 1.
    pub along: [f32; 2],
}

/// How far a fill goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillArea {
    /// Everything that is connected to the spot and has the same filament.
    #[default]
    Connected,
    /// The whole part, whatever filaments it has.
    Part,
    /// Everything connected to the spot, up to the edges where the surface
    /// bends by more than this many degrees. Whatever filaments it has, and
    /// whole triangles only.
    Edges { degrees: u8 },
}

impl PaletteChange {
    pub(crate) fn run(&self, model: &Model) -> Model {
        let mut model = model.clone();
        match self {
            Self::Add(filaments) => {
                let is_first = model.palette.is_empty();
                let room = usize::from(MOST_FILAMENTS).saturating_sub(model.palette.len());
                let new = filaments.iter().take(room).cloned();
                model.palette.extend(new);
                if is_first && !model.palette.is_empty() {
                    for part in &mut model.parts {
                        part.filament = part.filament.or(Some(FilamentNumber::MIN));
                    }
                }
            }
            Self::Change { number, filament } => {
                if let Some(old) = model.palette.get_mut(position(*number)) {
                    old.clone_from(filament);
                }
            }
            Self::Remove {
                number,
                replacement,
            } => {
                if position(*number) < model.palette.len() {
                    remove(&mut model, *number, *replacement);
                }
            }
        }
        model
    }
}

/// The place of a filament in [`Model::palette`].
fn position(number: FilamentNumber) -> usize {
    usize::from(number.get()) - 1
}

fn remove(model: &mut Model, number: FilamentNumber, replacement: Option<FilamentNumber>) {
    model.palette.remove(position(number));
    let new_number = |old: FilamentNumber| {
        let kept = if old == number { replacement? } else { old };
        if kept > number {
            FilamentNumber::new(kept.get() - 1)
        } else {
            // A filament can't take its own place.
            (kept != number).then_some(kept)
        }
    };
    // Parts that shared their paint still do.
    let mut known: FxHashMap<*const Paint, Option<Arc<Paint>>> = FxHashMap::default();
    for part in &mut model.parts {
        part.filament = part.filament.and_then(new_number);
        let Some(paint) = &part.paint else {
            continue;
        };
        let new = known.entry(Arc::as_ptr(paint)).or_insert_with(|| {
            let is_same = paint.highest().is_none_or(|highest| highest < number);
            if is_same {
                return Some(Arc::clone(paint));
            }
            let new = paint.with_numbers(new_number);
            (!new.is_bare()).then(|| Arc::new(new))
        });
        part.paint = new.clone();
    }
}

impl Model {
    /// True if any spot has this filament.
    pub fn uses(&self, number: FilamentNumber) -> bool {
        self.parts.iter().any(|part| {
            let is_painted = part.paint.as_ref().is_some_and(|paint| paint.uses(number));
            is_painted || part.filament == Some(number)
        })
    }

    /// Finds what a straight line from `start` hits first. The parts that are
    /// not `visible` are left out.
    pub fn first_hit(
        &self,
        start: [f64; 3],
        direction: [f64; 3],
        visible: &[bool],
    ) -> Option<Target> {
        let mut nearest = f64::MAX;
        let mut target = None;
        for (index, part) in self.parts.iter().enumerate() {
            if visible.get(index) == Some(&false) {
                continue;
            }
            // Move the line instead of every point. Distances along it stay
            // the same.
            let Some((start, direction)) = part.placement.inverse_line(start, direction) else {
                continue;
            };
            let points = part.mesh.points();
            for (triangle, corners) in part.mesh.triangles().iter().enumerate() {
                let corners = corners.map(|corner| points[corner as usize].map(f64::from));
                if let Some((distance, along)) = through(corners, start, direction)
                    && distance < nearest
                {
                    nearest = distance;
                    target = Some(Target {
                        part: index,
                        triangle,
                        along: along.map(|value| value as f32),
                    });
                }
            }
        }
        target
    }
}

impl Placement {
    /// Where a line in the model is in the mesh of a part. Returns `None` if
    /// the part is squashed flat.
    pub(crate) fn inverse_line(
        &self,
        start: [f64; 3],
        direction: [f64; 3],
    ) -> Option<([f64; 3], [f64; 3])> {
        let row = |at: usize| [self.0[at][0], self.0[at][1], self.0[at][2]];
        let [x, y, z] = [row(0), row(1), row(2)];
        let volume = dot_f64(x, cross_f64(y, z));
        if volume == 0.0 || !volume.is_finite() {
            return None;
        }
        let columns = [cross_f64(y, z), cross_f64(z, x), cross_f64(x, y)];
        let back = |way: [f64; 3]| {
            std::array::from_fn(|axis| {
                (0..3).map(|i| columns[i][axis] * way[i]).sum::<f64>() / volume
            })
        };
        let moved = minus_f64(start, self.0.map(|row| row[3]));
        Some((back(moved), back(direction)))
    }
}

/// Gives an area one filament. Everything stays shared if it has that
/// filament already.
pub(crate) fn fill(
    model: &Model,
    target: Target,
    filament: FilamentNumber,
    area: FillArea,
    progress: &Progress,
) -> Result<Model, Cancelled> {
    let mut model = model.clone();
    let part = &mut model.parts[target.part];
    match area {
        FillArea::Part => cover(part, filament),
        FillArea::Connected => fill_connected(part, target, filament, progress)?,
        FillArea::Edges { degrees } => {
            let around = Around::new(&part.mesh);
            let area = edge_area(part, target.triangle, degrees, &around, progress)?;
            cover_area(part, &area, filament);
        }
    }
    Ok(model)
}

/// Finds every triangle that can be reached from the first one without
/// crossing an edge where the surface bends by more than `degrees`.
pub(crate) fn edge_area(
    part: &Part,
    first: usize,
    degrees: u8,
    around: &Around,
    progress: &Progress,
) -> Result<Vec<bool>, Cancelled> {
    let mesh = &part.mesh;
    let up = |triangle: usize| -> Option<[f64; 3]> {
        let [a, b, c] = mesh.triangles()[triangle].map(|corner| {
            let point = mesh.points()[corner as usize];
            part.placement.apply(point).map(f64::from)
        });
        let up = cross_f64(minus_f64(b, a), minus_f64(c, a));
        let length = dot_f64(up, up).sqrt();
        (length > 0.0 && length.is_finite()).then(|| up.map(|value| value / length))
    };
    // A little room for numbers that are not exact, so that a flat surface is
    // flat at any angle.
    let least = f64::from(degrees).to_radians().cos() - 1e-9;
    let mut area = vec![false; mesh.triangles().len()];
    area[first] = true;
    let mut waiting: Vec<(usize, [f64; 3])> = up(first).map(|up| (first, up)).into_iter().collect();
    let mut done = 0;
    while let Some((triangle, normal)) = waiting.pop() {
        progress.step(done, area.len())?;
        done += 1;
        let corners = mesh.triangles()[triangle];
        for side in 0..3 {
            let ends = [corners[side], corners[(side + 1) % 3]];
            for (other, _, is_same_way) in around.across(mesh, triangle, ends) {
                if area[other] {
                    continue;
                }
                // A triangle without area has no direction to compare.
                let Some(other_normal) = up(other) else {
                    continue;
                };
                // A side that goes the same way in both means that one of
                // them is flipped.
                let other_normal = if is_same_way {
                    other_normal.map(|value| -value)
                } else {
                    other_normal
                };
                if dot_f64(normal, other_normal) >= least {
                    area[other] = true;
                    waiting.push((other, other_normal));
                }
            }
        }
    }
    Ok(area)
}

/// Gives the marked triangles one filament, as a whole.
pub(crate) fn cover_area(part: &mut Part, area: &[bool], filament: FilamentNumber) {
    let count = part.mesh.triangles().len();
    let paint = part.paint.clone();
    let paint = paint.unwrap_or_else(|| Arc::new(Paint::bare(count)));
    let mut new = paint.filled(area, &FxHashMap::default(), filament);
    for (triangle, _) in area.iter().enumerate().filter(|(_, is_in)| **is_in) {
        if new.is_divided(triangle) {
            new.set(triangle, Spot::Whole(Some(filament)));
        }
    }
    if new.is_all(filament) {
        cover(part, filament);
    } else if new != *paint {
        part.paint = Some(Arc::new(new));
    }
}

/// Gives a whole part one filament.
fn cover(part: &mut Part, filament: FilamentNumber) {
    part.filament = Some(filament);
    part.paint = None;
}

fn fill_connected(
    part: &mut Part,
    target: Target,
    filament: FilamentNumber,
    progress: &Progress,
) -> Result<(), Cancelled> {
    let count = part.mesh.triangles().len();
    let paint = part.paint.clone();
    let paint = paint.unwrap_or_else(|| Arc::new(Paint::bare(count)));
    let mut spread = Spread::new(&part.mesh, &paint, part.filament, target);
    if spread.old == Some(filament) {
        return Ok(());
    }
    spread.run(&Around::new(&part.mesh), progress)?;
    let new = paint.filled(&spread.whole, &spread.divided, filament);
    if new.is_all(filament) {
        cover(part, filament);
    } else {
        part.paint = Some(Arc::new(new));
    }
    Ok(())
}

/// Finds everything that is connected to a spot and has the same filament.
struct Spread<'a> {
    mesh: &'a Mesh,
    paint: &'a Paint,
    /// The filament of every spot that has none of its own.
    own: Option<FilamentNumber>,
    /// The filament that the area has now.
    old: Option<FilamentNumber>,
    /// Whether each triangle that is not divided was reached.
    whole: Vec<bool>,
    /// The divided triangles that were looked at so far.
    divided: FxHashMap<u32, Outline>,
    /// What was reached, but not left yet: a triangle, and one of the areas in
    /// its outline if it is divided.
    waiting: Vec<(usize, u32)>,
}

impl<'a> Spread<'a> {
    fn new(mesh: &'a Mesh, paint: &'a Paint, own: Option<FilamentNumber>, target: Target) -> Self {
        let (piece, old) = paint.piece_at(target.triangle, target.along);
        let mut spread = Self {
            mesh,
            paint,
            own,
            old: old.or(own),
            whole: vec![false; mesh.triangles().len()],
            divided: FxHashMap::default(),
            waiting: Vec::new(),
        };
        spread.reach(target.triangle, |outline| {
            outline.area_of(piece).into_iter().collect()
        });
        spread
    }

    fn run(&mut self, around: &Around, progress: &Progress) -> Result<(), Cancelled> {
        let mut done = 0;
        while let Some((triangle, area)) = self.waiting.pop() {
            progress.step(done, self.whole.len())?;
            done += 1;
            let corners = self.mesh.triangles()[triangle];
            for side in 0..3 {
                let stretches = match self.divided.get(&(triangle as u32)) {
                    Some(outline) => outline.stretches(area, side),
                    None => vec![[0.0, 1.0]],
                };
                if stretches.is_empty() {
                    continue;
                }
                let ends = [corners[side], corners[(side + 1) % 3]];
                for (other, other_side, is_same_way) in around.across(self.mesh, triangle, ends) {
                    self.reach(other, |outline| {
                        let touching = stretches.iter().flat_map(|&[from, to]| {
                            let [from, to] = if is_same_way {
                                [from, to]
                            } else {
                                [1.0 - to, 1.0 - from]
                            };
                            outline.touching(other_side, from, to)
                        });
                        touching.collect()
                    });
                }
            }
        }
        Ok(())
    }

    /// Goes on to a triangle, or to some of the areas in a divided one, unless
    /// that was done before or it has another filament.
    fn reach(&mut self, triangle: usize, areas: impl FnOnce(&Outline) -> Vec<u32>) {
        if !self.paint.is_divided(triangle) {
            let filament = self.paint.whole(triangle).or(self.own);
            if filament == self.old && !self.whole[triangle] {
                self.whole[triangle] = true;
                self.waiting.push((triangle, 0));
            }
            return;
        }
        let (paint, own, old) = (self.paint, self.own, self.old);
        let outline = self
            .divided
            .entry(triangle as u32)
            .or_insert_with(|| paint.outline(triangle, |filament| filament.or(own) == old));
        for area in areas(outline) {
            if outline.reach(area) {
                self.waiting.push((triangle, area));
            }
        }
    }
}

/// The triangles around every point of a mesh.
pub(crate) struct Around {
    /// Where the list of each point starts, and then the end of the last one.
    starts: Vec<u32>,
    triangles: Vec<u32>,
}

impl Around {
    pub fn new(mesh: &Mesh) -> Self {
        let mut starts = vec![0_u32; mesh.points().len() + 1];
        let corners = mesh.triangles().as_flattened();
        for &corner in corners {
            starts[corner as usize] += 1;
        }
        let mut total = 0;
        for start in &mut starts {
            total += *start;
            *start = total;
        }
        // Each start is still the end of its list. Filling the lists from the
        // back moves it to where it belongs.
        let mut triangles = vec![0; corners.len()];
        for (index, &corner) in corners.iter().enumerate().rev() {
            let start = &mut starts[corner as usize];
            *start -= 1;
            triangles[*start as usize] = (index / 3) as u32;
        }
        Self { starts, triangles }
    }

    fn of(&self, point: u32) -> &[u32] {
        let at = point as usize;
        &self.triangles[self.starts[at] as usize..self.starts[at + 1] as usize]
    }

    /// The other triangles at an edge. Each comes with the side that touches
    /// it, and whether that side goes the same way.
    pub fn across<'a>(
        &'a self,
        mesh: &'a Mesh,
        triangle: usize,
        [a, b]: [u32; 2],
    ) -> impl Iterator<Item = (usize, usize, bool)> + 'a {
        // Thousands of triangles can meet at one point, but hardly ever at
        // both ends.
        let (first, second) = (self.of(a), self.of(b));
        let fewest = if first.len() < second.len() {
            first
        } else {
            second
        };
        let others = fewest.iter().map(|&other| other as usize);
        others
            .filter(move |&other| other != triangle && a != b)
            .flat_map(move |other| {
                let corners = mesh.triangles()[other];
                (0..3).filter_map(move |side| {
                    let ends = [corners[side], corners[(side + 1) % 3]];
                    let is_same_way = ends == [a, b];
                    (is_same_way || ends == [b, a]).then_some((other, side, is_same_way))
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::tests::random_paint;

    type Piece = ([[f64; 2]; 3], Option<FilamentNumber>);

    /// True if two pieces touch along a line, and not just at a point.
    fn touch(one: &Piece, other: &Piece) -> bool {
        let sides = |piece: &Piece| [0, 1, 2].map(|i| [piece.0[i], piece.0[(i + 1) % 3]]);
        sides(one).into_iter().any(|[a, b]| {
            sides(other).into_iter().any(|side| {
                let along = [b[0] - a[0], b[1] - a[1]];
                let is_beside = |p: [f64; 2]| along[0] * (p[1] - a[1]) == along[1] * (p[0] - a[0]);
                let far = |p: [f64; 2]| along[0] * (p[0] - a[0]) + along[1] * (p[1] - a[1]);
                let [start, end] = side.map(far);
                side.into_iter().all(is_beside)
                    && start.max(end).min(far(b)) > start.min(end).max(0.0)
            })
        })
    }

    #[test]
    fn a_fill_reaches_exactly_what_is_connected() {
        // A flat sheet of squares, with some triangles facing down.
        let wide = 4;
        let mut triangles = Vec::new();
        let mut points = Vec::new();
        for y in 0..wide {
            for x in 0..wide {
                points.push([x as f32, y as f32, 0.0]);
                if x + 1 < wide && y + 1 < wide {
                    let [a, b, c, d] = [0, 1, wide + 1, wide].map(|step| y * wide + x + step);
                    triangles.push([b, c, a]);
                    triangles.push(if x == 1 { [a, d, c] } else { [a, c, d] });
                }
            }
        }
        let mesh = Mesh::new(points, triangles);
        let count = mesh.triangles().len();
        let mut random = 3;
        let mut tried = 0;
        for round in 0..400 {
            let mut paint = Paint::bare(count);
            for triangle in 0..count {
                paint.set(triangle, random_paint(&mut random, 3));
            }
            let own = FilamentNumber::new(round % 3);
            let pieces_of = |paint: &Paint, own: Option<FilamentNumber>| {
                let mut pieces: Vec<Piece> = Vec::new();
                for (index, corners) in mesh.triangles().iter().enumerate() {
                    let corners = corners.map(|corner| mesh.points()[corner as usize]);
                    paint.pieces(index, corners, |corners, filament| {
                        let flat = corners.map(|[x, y, _]| [x.into(), y.into()]);
                        pieces.push((flat, filament.or(own)));
                    });
                }
                pieces
            };
            let before = pieces_of(&paint, own);
            // In very small pieces, the numbers here are not exact any more.
            let is_tiny = |(corners, _): &Piece| {
                let mut values = corners.as_flattened().iter();
                values.any(|value| (value * 2.0_f64.powi(20)).fract() != 0.0)
            };
            if before.iter().any(is_tiny) {
                continue;
            }
            tried += 1;

            // Start in the middle of any piece.
            let start = random as usize / 7 % count;
            let mut first = 0;
            for triangle in 0..start {
                paint.pieces(triangle, [[0.0; 3]; 3], |_, _| first += 1);
            }
            let corners = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
            let mut middles = Vec::new();
            paint.pieces(start, corners, |[a, b, c], _| {
                middles.push([0, 1].map(|axis| (a[axis] + b[axis] + c[axis]) / 3.0));
            });
            let piece = random as usize / 11 % middles.len();
            let mut expected = before.clone();
            let mut waiting = vec![first + piece];
            let mut is_reached = vec![false; before.len()];
            is_reached[first + piece] = true;
            let new = FilamentNumber::new(9).unwrap();
            while let Some(at) = waiting.pop() {
                expected[at].1 = Some(new);
                for other in 0..before.len() {
                    if !is_reached[other]
                        && before[other].1 == before[at].1
                        && touch(&before[at], &before[other])
                    {
                        is_reached[other] = true;
                        waiting.push(other);
                    }
                }
            }

            let mut part = Part {
                name: String::new(),
                mesh: Arc::new(mesh.clone()),
                placement: Placement::IDENTITY,
                group: 0,
                filament: own,
                paint: Some(Arc::new(paint)),
            };
            let target = Target {
                part: 0,
                triangle: start,
                along: middles[piece],
            };
            fill_connected(&mut part, target, new, &Progress::default()).unwrap();
            let bare = Arc::new(Paint::bare(count));
            let after = pieces_of(part.paint.as_ref().unwrap_or(&bare), part.filament);
            // Triangles that got one filament are not divided any more.
            for (corners, filament) in expected {
                let middle = [0, 1].map(|axis| corners.iter().map(|c| c[axis]).sum::<f64>() / 3.0);
                let is_inside = |piece: &&Piece| {
                    let [a, b, c] = piece.0;
                    let side = |a: [f64; 2], b: [f64; 2]| {
                        (b[0] - a[0]) * (middle[1] - a[1]) - (b[1] - a[1]) * (middle[0] - a[0])
                    };
                    let sides = [side(a, b), side(b, c), side(c, a)];
                    sides.iter().all(|&s| s > 0.0) || sides.iter().all(|&s| s < 0.0)
                };
                let found = after.iter().find(is_inside).unwrap();
                assert_eq!(found.1, filament, "round {round}");
            }
        }
        assert!(tried > 200, "{tried}");
    }
}
