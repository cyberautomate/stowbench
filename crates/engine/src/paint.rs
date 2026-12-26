//! Which filament covers each spot on a part.

use std::num::NonZeroU16;
use std::ops::Range;

use rustc_hash::FxHashMap;

/// One entry in the model's palette.
#[derive(Clone, Debug, PartialEq)]
pub struct Filament {
    pub name: Option<String>,
    /// The full name of the profile in Bambu Studio or OrcaSlicer, which can
    /// include the printer it is for.
    pub profile: Option<String>,
    /// Red, green and blue.
    pub color: [u8; 3],
}

/// A place in the palette, counted from 1 as slicers do.
pub type FilamentNumber = NonZeroU16;

/// Which filament covers each triangle of a mesh, in the same order.
///
/// A spot without a filament of its own has the filament of its part. A
/// triangle can be divided into smaller ones that have different filaments.
/// The mesh itself does not change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paint {
    /// For divided triangles, this is `None`.
    whole: Vec<Option<FilamentNumber>>,
    divided: FxHashMap<u32, Divided>,
}

/// How one triangle is divided into smaller ones.
///
/// This lists a triangle, then everything inside its last piece, then the
/// piece before that, and so on. It is the order that slicers use, so paint
/// can be saved again without any change.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Divided(Box<[Step]>);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Covered(Option<FilamentNumber>),
    /// New corners are put in the middle of one, two or three sides. `first`
    /// is the corner to start counting from.
    Split {
        sides: u8,
        first: u8,
    },
}

/// The paint on one triangle.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Spot {
    Whole(Option<FilamentNumber>),
    Divided(Divided),
}

type Corners = [[f32; 3]; 3];

impl Paint {
    /// The filament on a triangle, or `None` if it has none of its own or is
    /// divided.
    pub fn whole(&self) -> &[Option<FilamentNumber>] {
        &self.whole
    }

    pub fn is_divided(&self, triangle: usize) -> bool {
        self.divided.contains_key(&(triangle as u32))
    }

    /// Calls `each` with every piece of a triangle and the filament on it. A
    /// triangle that is not divided is a single piece.
    pub fn pieces(
        &self,
        triangle: usize,
        corners: Corners,
        mut each: impl FnMut(Corners, Option<FilamentNumber>),
    ) {
        match self.divided.get(&(triangle as u32)) {
            None => each(corners, self.whole[triangle]),
            Some(divided) => divided.pieces(corners, each),
        }
    }

    /// True if no spot has a filament of its own.
    pub(crate) fn is_bare(&self) -> bool {
        self.divided.is_empty() && self.whole.iter().all(Option::is_none)
    }

    pub(crate) fn bare(triangles: usize) -> Self {
        Self {
            whole: vec![None; triangles],
            divided: FxHashMap::default(),
        }
    }

    pub(crate) fn set(&mut self, triangle: usize, spot: Spot) {
        let index = triangle as u32;
        self.divided.remove(&index);
        self.whole[triangle] = match spot {
            Spot::Whole(filament) => filament,
            Spot::Divided(divided) => {
                self.divided.insert(index, divided);
                None
            }
        };
    }

    /// The paint on some of the triangles.
    pub(crate) fn part_of(&self, range: Range<usize>) -> Self {
        let first = range.start as u32;
        Self {
            divided: self
                .divided
                .iter()
                .filter(|(index, _)| range.contains(&(**index as usize)))
                .map(|(index, divided)| (index - first, divided.clone()))
                .collect(),
            whole: self.whole[range].to_vec(),
        }
    }

    /// The paint on the triangles that are marked as true.
    pub(crate) fn kept(&self, keep: &[bool]) -> Self {
        let mut next = 0;
        let mut kept = Self::default();
        for (index, &is_kept) in keep.iter().enumerate() {
            if !is_kept {
                continue;
            }
            kept.whole.push(self.whole[index]);
            if let Some(divided) = self.divided.get(&(index as u32)) {
                kept.divided.insert(next, divided.clone());
            }
            next += 1;
        }
        kept
    }

    /// Adds the paint on one more triangle.
    pub(crate) fn push(&mut self, filament: Option<FilamentNumber>) {
        self.whole.push(filament);
    }

    pub(crate) fn spot(&self, triangle: usize) -> Spot {
        match self.divided.get(&(triangle as u32)) {
            None => Spot::Whole(self.whole[triangle]),
            Some(divided) => Spot::Divided(divided.clone()),
        }
    }

    /// True if any triangle is divided.
    pub(crate) fn has_divided(&self) -> bool {
        !self.divided.is_empty()
    }

    pub(crate) fn uses(&self, number: FilamentNumber) -> bool {
        let mut divided = self.divided.values().flat_map(|divided| &divided.0);
        self.whole.contains(&Some(number))
            || divided.any(|&step| step == Step::Covered(Some(number)))
    }

    /// The same paint with other filaments.
    pub(crate) fn with_numbers(
        &self,
        new: impl Fn(FilamentNumber) -> Option<FilamentNumber>,
    ) -> Self {
        let mut all = Self {
            whole: self.whole.iter().map(|old| old.and_then(&new)).collect(),
            divided: FxHashMap::default(),
        };
        for (&triangle, divided) in &self.divided {
            let spot = divided.with_filaments(|_, old| old.and_then(&new));
            all.set(triangle as usize, spot);
        }
        all
    }

    /// True if every spot has this filament.
    pub(crate) fn is_all(&self, filament: FilamentNumber) -> bool {
        self.divided.is_empty() && self.whole.iter().all(|&own| own == Some(filament))
    }

    /// Finds the piece of a triangle at a spot, and the filament on it. The
    /// spot is given as in [`crate::color::Target`]. Pieces are counted in the
    /// order of [`Paint::pieces`].
    pub(crate) fn piece_at(
        &self,
        triangle: usize,
        [x, y]: [f32; 2],
    ) -> (usize, Option<FilamentNumber>) {
        let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let mut best = (f32::MIN, 0, None);
        let mut count = 0;
        self.pieces(triangle, corners, |[a, b, c], filament| {
            let side = |a: [f32; 3], b: [f32; 3]| {
                let (along, up) = (b[0] - a[0], b[1] - a[1]);
                (along * (y - a[1]) - up * (x - a[0])) / along.hypot(up)
            };
            // How far the spot is inside, or outside if this is negative. A
            // spot on the line between two pieces can seem to be in neither.
            let depth = side(a, b).min(side(b, c)).min(side(c, a));
            if depth > best.0 {
                best = (depth, count, filament);
            }
            count += 1;
        });
        (best.1, best.2)
    }

    /// Finds the connected areas in a divided triangle that have a wanted
    /// filament.
    pub(crate) fn outline(
        &self,
        triangle: usize,
        is_wanted: impl Fn(Option<FilamentNumber>) -> bool,
    ) -> Outline {
        self.divided[&(triangle as u32)].outline(is_wanted)
    }

    /// The same paint, with a filament on the triangles that are marked, and
    /// on the areas that were reached in divided ones.
    pub(crate) fn filled(
        &self,
        whole: &[bool],
        divided: &FxHashMap<u32, Outline>,
        filament: FilamentNumber,
    ) -> Self {
        let mut new = self.clone();
        for (spot, &is_marked) in new.whole.iter_mut().zip(whole) {
            if is_marked {
                *spot = Some(filament);
            }
        }
        for (&triangle, outline) in divided {
            let spot = self.divided[&triangle].with_filaments(|piece, old| {
                let area = outline.area_of(piece);
                let is_reached = area.is_some_and(|area| outline.reached[area as usize]);
                if is_reached { Some(filament) } else { old }
            });
            new.set(triangle as usize, spot);
        }
        new
    }

    /// The highest filament number in use.
    pub(crate) fn highest(&self) -> Option<FilamentNumber> {
        let divided = self.divided.values().flat_map(|divided| &divided.0);
        let inside = divided.filter_map(|step| match step {
            Step::Covered(filament) => *filament,
            Step::Split { .. } => None,
        });
        self.whole.iter().copied().flatten().chain(inside).max()
    }
}

impl Spot {
    /// Reads paint as slicers store it. Returns `None` if it makes no sense.
    ///
    /// The text is a list of 4-bit numbers in hexadecimal, last one first. The
    /// low two bits of a number say how many sides are split. If none are, the
    /// high two bits are the filament, where 0 means not painted and 3 means
    /// that the numbers after it hold the rest. Otherwise the high two bits
    /// say which corner to start from, and the pieces follow.
    pub(crate) fn from_slicer(text: &str) -> Option<Self> {
        let mut numbers = text.bytes().rev().map(|digit| match digit {
            b'0'..=b'9' => Some(digit - b'0'),
            b'A'..=b'F' => Some(digit - b'A' + 10),
            b'a'..=b'f' => Some(digit - b'a' + 10),
            _ => None,
        });
        let mut next = || numbers.next().flatten();
        let mut steps = Vec::new();
        let mut waiting = 1_usize;
        while waiting > 0 {
            waiting -= 1;
            let number = next()?;
            let (sides, high) = (number & 3, number >> 2);
            if sides > 0 {
                if high > 2 {
                    return None;
                }
                steps.push(Step::Split { sides, first: high });
                waiting += usize::from(sides) + 1;
                continue;
            }
            let mut filament = u16::from(high);
            if high == 3 {
                loop {
                    let more = next()?;
                    filament = filament.checked_add(more.into())?;
                    if more < 15 {
                        break;
                    }
                }
            }
            if filament > MOST_FILAMENTS {
                return None;
            }
            steps.push(Step::Covered(FilamentNumber::new(filament)));
        }
        Some(match steps[..] {
            [Step::Covered(filament)] => Self::Whole(filament),
            _ => Self::Divided(Divided(steps.into())),
        })
    }
}

impl Spot {
    /// Writes paint as slicers store it, or `None` if there is nothing to
    /// write. This is the opposite of [`Spot::from_slicer`].
    pub(crate) fn to_slicer(&self) -> Option<String> {
        let mut numbers = Vec::new();
        let covered = |filament: Option<FilamentNumber>, numbers: &mut Vec<u8>| {
            let filament = filament.map_or(0, FilamentNumber::get);
            if filament < 3 {
                numbers.push((filament as u8) << 2);
                return;
            }
            numbers.push(3 << 2);
            let mut rest = filament - 3;
            while rest >= 15 {
                numbers.push(15);
                rest -= 15;
            }
            numbers.push(rest as u8);
        };
        match self {
            Self::Whole(None) => return None,
            Self::Whole(filament) => covered(*filament, &mut numbers),
            Self::Divided(Divided(steps)) => {
                for step in steps {
                    match *step {
                        Step::Covered(filament) => covered(filament, &mut numbers),
                        Step::Split { sides, first } => numbers.push(sides | first << 2),
                    }
                }
            }
        }
        let digits = numbers.iter().rev();
        Some(
            digits
                .map(|&number| char::from(b"0123456789ABCDEF"[usize::from(number)]))
                .collect(),
        )
    }

    /// The filament that covers the largest area.
    pub(crate) fn main_filament(&self) -> Option<FilamentNumber> {
        let divided = match self {
            Self::Whole(filament) => return *filament,
            Self::Divided(divided) => divided,
        };
        let mut areas: Vec<(Option<FilamentNumber>, f32)> = Vec::new();
        // Halves are halves in any triangle, so any one will do.
        let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        divided.pieces(corners, |[a, b, c], filament| {
            let area = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
            match areas.iter_mut().find(|(known, _)| *known == filament) {
                Some((_, total)) => *total += area,
                None => areas.push((filament, area)),
            }
        });
        let largest = areas.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
        largest.and_then(|(filament, _)| filament)
    }

    /// The same paint on a triangle whose second and third corner trade
    /// places.
    pub(crate) fn turned_around(&self) -> Self {
        match self {
            Self::Whole(filament) => Self::Whole(*filament),
            Self::Divided(divided) => Self::Divided(divided.turned_around()),
        }
    }
}

/// More than any printer has. A higher number is a sign of damage.
pub(crate) const MOST_FILAMENTS: u16 = 1000;

impl Divided {
    fn pieces(&self, corners: Corners, mut each: impl FnMut(Corners, Option<FilamentNumber>)) {
        let mut waiting = vec![corners];
        for step in &self.0 {
            // There is a triangle for every step, because reading checks that.
            let Some(corners) = waiting.pop() else {
                return;
            };
            match *step {
                Step::Covered(filament) => each(corners, filament),
                // The last piece comes first in the list, and `pop` takes the
                // last one too.
                Step::Split { sides, first } => {
                    let [a, b, c] = [0, 1, 2].map(|i| corners[(usize::from(first) + i) % 3]);
                    match sides {
                        1 => {
                            let bc = middle(b, c);
                            waiting.extend([[a, b, bc], [bc, c, a]]);
                        }
                        2 => {
                            let (ab, ca) = (middle(a, b), middle(c, a));
                            waiting.extend([[a, ab, ca], [ab, b, ca], [b, c, ca]]);
                        }
                        _ => {
                            let (ab, bc, ca) = (middle(a, b), middle(b, c), middle(c, a));
                            waiting.extend([[a, ab, ca], [ab, b, bc], [bc, c, ca], [ab, bc, ca]]);
                        }
                    }
                }
            }
        }
    }
}

impl Divided {
    /// The same pieces with other filaments. `new` gets the number of each
    /// piece and what it has now. If all get the same one, the triangle is
    /// whole again.
    fn with_filaments(
        &self,
        new: impl Fn(usize, Option<FilamentNumber>) -> Option<FilamentNumber>,
    ) -> Spot {
        let mut steps = self.0.clone();
        let covered = steps.iter_mut().filter_map(|step| match step {
            Step::Covered(filament) => Some(filament),
            Step::Split { .. } => None,
        });
        let mut first = None;
        let mut is_same = true;
        for (piece, filament) in covered.enumerate() {
            *filament = new(piece, *filament);
            is_same &= *first.get_or_insert(*filament) == *filament;
        }
        match first {
            Some(filament) if is_same => Spot::Whole(filament),
            _ => Spot::Divided(Self(steps)),
        }
    }

    fn outline(&self, is_wanted: impl Fn(Option<FilamentNumber>) -> bool) -> Outline {
        let is_covered = |step: &&Step| matches!(step, Step::Covered(_));
        let count = self.0.iter().filter(is_covered).count();
        // Joined pieces point to each other, and in the end to the same one.
        let mut joined: Vec<u32> = (0..count as u32).collect();
        let mut wanted = vec![false; count];
        // Going backward, all pieces of a triangle are known before the
        // triangle itself. The first piece is then the deepest in the pile.
        let mut known: Vec<[Side; 3]> = Vec::new();
        let mut piece = count;
        for step in self.0.iter().rev() {
            let (sides, first) = match *step {
                Step::Covered(filament) => {
                    piece -= 1;
                    wanted[piece] = is_wanted(filament);
                    known.push(std::array::from_fn(|_| vec![(1.0, piece as u32)]));
                    continue;
                }
                Step::Split { sides, first } => (sides, usize::from(first)),
            };
            let pieces = known.split_off(known.len() - usize::from(sides) - 1);
            let mut join = |one: &Side, other: &Side| join(one, other, &wanted, &mut joined);
            // The corners are named as in `docs/file-formats.md`, so the
            // sides are AB, BC and CA.
            let mut whole = match <[_; 2]>::try_from(pieces) {
                Ok([[ab, bc_1, in_1], [bc_2, ca, in_2]]) => {
                    join(&in_1, &in_2);
                    [ab, halves(bc_1, bc_2), ca]
                }
                Err(pieces) => match <[_; 3]>::try_from(pieces) {
                    Ok([[ab_1, in_1, ca_2], [ab_2, in_3, in_2], [bc, ca_1, in_4]]) => {
                        join(&in_1, &in_2);
                        join(&in_3, &in_4);
                        [halves(ab_1, ab_2), bc, halves(ca_1, ca_2)]
                    }
                    Err(pieces) => {
                        let Ok(
                            [
                                [ab_1, in_a, ca_2],
                                [ab_2, bc_1, in_b],
                                [bc_2, ca_1, in_c],
                                [to_b, to_c, to_a],
                            ],
                        ) = <[_; 4]>::try_from(pieces)
                        else {
                            unreachable!("a triangle is split into two, three or four");
                        };
                        join(&in_a, &to_a);
                        join(&in_b, &to_b);
                        join(&in_c, &to_c);
                        [halves(ab_1, ab_2), halves(bc_1, bc_2), halves(ca_1, ca_2)]
                    }
                },
            };
            whole.rotate_right(first);
            known.push(whole);
        }

        let mut number_of = vec![None; count];
        let mut areas = 0;
        let areas_of = (0..count as u32).map(|piece| {
            let area = &mut number_of[root(&mut joined, piece) as usize];
            wanted[piece as usize].then(|| {
                *area.get_or_insert_with(|| {
                    areas += 1;
                    areas - 1
                })
            })
        });
        Outline {
            areas: areas_of.collect(),
            reached: vec![false; areas as usize],
            sides: known.pop().unwrap_or_default(),
        }
    }
}

/// The pieces along one side of a triangle, from its first corner to its
/// second. Each comes with how far along the side it ends, from 0 to 1.
type Side = Vec<(f64, u32)>;

/// Puts the sides of two pieces together that are half of a side each.
fn halves(mut first: Side, second: Side) -> Side {
    for (end, _) in &mut first {
        *end /= 2.0;
    }
    first.extend(
        second
            .into_iter()
            .map(|(end, piece)| (0.5 + end / 2.0, piece)),
    );
    first
}

/// Joins the wanted pieces that touch along a line inside a triangle. The two
/// sides of that line go opposite ways.
fn join(one: &Side, other: &Side, wanted: &[bool], joined: &mut [u32]) {
    let mut others = other.iter().rev().peekable();
    let mut start = 0.0;
    for &(end, piece) in one {
        while let Some(&&(_, beside)) = others.peek() {
            if start < end && wanted[piece as usize] && wanted[beside as usize] {
                let (a, b) = (root(joined, piece), root(joined, beside));
                joined[a as usize] = b;
            }
            // Where the piece beside this one ends is where the next starts.
            let mut after = others.clone();
            after.next();
            let beside_end = after.peek().map_or(1.0, |&&(end, _)| 1.0 - end);
            if beside_end > end {
                break;
            }
            others.next();
            if beside_end == end {
                break;
            }
        }
        start = end;
    }
}

fn root(joined: &mut [u32], mut piece: u32) -> u32 {
    while joined[piece as usize] != piece {
        // Shortens the way for the next time.
        joined[piece as usize] = joined[joined[piece as usize] as usize];
        piece = joined[piece as usize];
    }
    piece
}

/// The connected areas of a divided triangle that have a wanted filament.
pub(crate) struct Outline {
    /// The number of the area that each piece is in.
    areas: Vec<Option<u32>>,
    reached: Vec<bool>,
    /// In the order AB, BC, CA for a triangle with the corners A, B and C.
    sides: [Side; 3],
}

impl Outline {
    pub fn area_of(&self, piece: usize) -> Option<u32> {
        self.areas[piece]
    }

    /// Marks an area. Returns false if it was marked before.
    pub fn reach(&mut self, area: u32) -> bool {
        !std::mem::replace(&mut self.reached[area as usize], true)
    }

    /// The stretches of a side that an area touches.
    pub fn stretches(&self, area: u32, side: usize) -> Vec<[f64; 2]> {
        let mut start = 0.0;
        let mut stretches = Vec::new();
        for &(end, piece) in &self.sides[side] {
            if self.area_of(piece as usize) == Some(area) {
                stretches.push([start, end]);
            }
            start = end;
        }
        stretches
    }

    /// The areas that touch a stretch of a side.
    pub fn touching(&self, side: usize, from: f64, to: f64) -> impl Iterator<Item = u32> {
        let side = &self.sides[side];
        let first = side.partition_point(|&(end, _)| end <= from);
        let mut start = from;
        side[first..]
            .iter()
            .take_while(move |(end, _)| std::mem::replace(&mut start, *end) < to)
            .filter_map(|&(_, piece)| self.area_of(piece as usize))
    }
}

impl Divided {
    /// See [`Spot::turned_around`].
    fn turned_around(&self) -> Self {
        // How many steps each triangle takes, with everything inside it
        let mut lengths = vec![1; self.0.len()];
        for at in (0..self.0.len()).rev() {
            if let Step::Split { sides, .. } = self.0[at] {
                for _ in 0..=sides {
                    let next = at + lengths[at];
                    lengths[at] += lengths[next];
                }
            }
        }

        enum Task {
            Add(Step),
            /// A triangle in the old list. The numbers say which of its old
            /// corners each new corner is.
            Turn(usize, [u8; 3]),
        }
        let mut steps = Vec::with_capacity(self.0.len());
        let mut waiting = vec![Task::Turn(0, [0, 2, 1])];
        while let Some(task) = waiting.pop() {
            let (at, corners) = match task {
                Task::Add(step) => {
                    steps.push(step);
                    continue;
                }
                Task::Turn(at, corners) => (at, corners),
            };
            let Step::Split { sides, first } = self.0[at] else {
                steps.push(self.0[at]);
                continue;
            };
            // Where the old pieces start. The last piece is listed first.
            let mut pieces = [0; 4];
            let mut next = at + 1;
            for piece in pieces[..=usize::from(sides)].iter_mut().rev() {
                *piece = next;
                next += lengths[next];
            }
            let split = |sides, corner: u8| {
                let first = corners.iter().position(|&old| old == corner % 3);
                Step::Split {
                    sides,
                    first: first.unwrap_or_default() as u8,
                }
            };
            // With A, B and C as in `docs/file-formats.md`, the new triangle
            // is A C B. Going through its pieces in the new order gives the
            // old ones below, with their corners in another order.
            let swapped = [2, 1, 0];
            let mut tasks = match sides {
                1 => vec![
                    Task::Add(split(1, first)),
                    Task::Turn(pieces[0], swapped),
                    Task::Turn(pieces[1], swapped),
                ],
                // Splitting two sides of A C B would cut the rest along its
                // other diagonal. Splitting one side twice gives the same
                // pieces as before: B A C at the middle of CA, and then the
                // half B A CA at the middle of AB.
                2 => vec![
                    Task::Add(split(1, first + 1)),
                    Task::Turn(pieces[2], swapped),
                    Task::Add(Step::Split { sides: 1, first: 2 }),
                    Task::Turn(pieces[0], [1, 0, 2]),
                    Task::Turn(pieces[1], swapped),
                ],
                _ => vec![
                    Task::Add(split(3, first)),
                    Task::Turn(pieces[3], swapped),
                    Task::Turn(pieces[1], swapped),
                    Task::Turn(pieces[2], swapped),
                    Task::Turn(pieces[0], [0, 2, 1]),
                ],
            };
            tasks.reverse();
            waiting.append(&mut tasks);
        }
        Self(steps.into())
    }
}

/// Gives the same answer whichever way round, so that pieces on both sides of
/// an edge meet exactly.
fn middle(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|axis| a[axis] / 2.0 + b[axis] / 2.0)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Paint with random pieces that have this many different filaments, and
    /// having none is one of them.
    pub fn random_paint(random: &mut u32, filaments: u32) -> Spot {
        let mut next = |limit: u32| {
            *random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (*random >> 16) % limit
        };
        let mut steps = Vec::new();
        let mut waiting = 1;
        while waiting > 0 {
            waiting -= 1;
            if steps.len() < 40 && next(2) == 0 {
                let sides = next(3) as u8 + 1;
                let first = next(3) as u8;
                steps.push(Step::Split { sides, first });
                waiting += u32::from(sides) + 1;
            } else {
                steps.push(Step::Covered(FilamentNumber::new(next(filaments) as u16)));
            }
        }
        match steps[..] {
            [Step::Covered(filament)] => Spot::Whole(filament),
            _ => Spot::Divided(Divided(steps.into())),
        }
    }

    #[test]
    fn paint_is_the_same_after_writing_and_reading_it() {
        let mut random = 1;
        for _ in 0..500 {
            let paint = random_paint(&mut random, 40);
            let text = paint.to_slicer().unwrap_or("0".to_owned());
            assert_eq!(Spot::from_slicer(&text), Some(paint));
        }
    }

    #[test]
    fn paint_stays_in_place_when_a_triangle_is_turned_around() {
        let [a, b, c] = [[0.0; 3], [64.0, 0.0, 0.0], [0.0, 64.0, 16.0]];
        // Every piece, with its corners in one fixed order
        let pieces = |paint: &Spot, corners: Corners| {
            let mut all = Vec::new();
            let mut add = |mut corners: Corners, filament| {
                let [a, b, c] = corners;
                let faces = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
                all.push((corners.map(|p| p.map(f32::to_bits)), filament, faces > 0.0));
            };
            match paint {
                Spot::Whole(filament) => add(corners, *filament),
                Spot::Divided(divided) => divided.pieces(corners, add),
            }
            all.sort_unstable();
            all
        };
        let mut random = 7;
        for _ in 0..500 {
            let paint = random_paint(&mut random, 40);
            let mut turned = pieces(&paint.turned_around(), [a, c, b]);
            for piece in &mut turned {
                piece.2 = !piece.2;
            }
            assert_eq!(turned, pieces(&paint, [a, b, c]));
        }
    }
}
