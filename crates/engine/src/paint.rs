//! Which filament covers each spot on a part.

use std::num::NonZeroU16;
use std::ops::Range;

use rustc_hash::FxHashMap;

/// One entry in the model's palette.
#[derive(Clone, Debug, PartialEq)]
pub struct Filament {
    pub name: Option<String>,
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

/// Gives the same answer whichever way round, so that pieces on both sides of
/// an edge meet exactly.
fn middle(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|axis| a[axis] / 2.0 + b[axis] / 2.0)
}
