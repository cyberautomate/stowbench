use std::collections::hash_map::Entry;
use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::open::OpenError;
use crate::paint::{Filament, FilamentNumber, Paint};
use crate::progress::{Cancelled, Progress};

/// Everything in the file that is open. All lengths are in millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub parts: Vec<Part>,
    /// The filaments the model is printed with. Empty if the file has no colors.
    pub palette: Vec<Filament>,
    /// The names of the groups that parts belong to, if they have one.
    pub groups: Vec<Option<String>>,
    /// The slicer that saved the file, if one did. Its settings are not kept.
    pub slicer: Option<Slicer>,
    /// The printer chosen in Bambu Studio or OrcaSlicer, if the file says.
    pub printer: Option<Printer>,
    /// The print plates that the parts were arranged on, if they were.
    pub plates: Option<Plates>,
}

/// Print plates side by side along X, as Arrange lays them out. Plate `k`
/// covers X from `k * stride` to `k * stride + size[0]`, and Y from 0 to
/// `size[1]`. Which plate a part is on follows from where it sits.
#[derive(Clone, Debug, PartialEq)]
pub struct Plates {
    /// Across (X) and front to back (Y), in millimetres.
    pub size: [f64; 2],
    pub count: usize,
    /// From the start of one plate to the start of the next.
    pub stride: f64,
    /// Positions in [`Model::groups`] of the groups that were moved by hand
    /// since they were arranged. Arrange can leave them where they are.
    pub by_hand: Vec<usize>,
}

impl Plates {
    /// The plate that a spot in the model is over, if any.
    pub fn plate_at(&self, x: f64, y: f64) -> Option<usize> {
        self.plate_or_next_at(x, y)
            .filter(|&plate| plate < self.count)
    }

    /// The plate that a spot is over, counting one more plate after the last.
    pub fn plate_or_next_at(&self, x: f64, y: f64) -> Option<usize> {
        if y < 0.0 || y > self.size[1] || x < 0.0 {
            return None;
        }
        let plate = (x / self.stride).floor() as usize;
        (plate <= self.count && x - plate as f64 * self.stride <= self.size[0]).then_some(plate)
    }
}

/// What Bambu Studio and OrcaSlicer call a printer and what goes with it.
///
/// They only show the filament colors of a file that also names a printer.
#[derive(Clone, Debug, PartialEq)]
pub struct Printer {
    pub name: String,
    /// The print settings, such as "0.20mm Standard @BBL X1C".
    pub process: String,
    /// The kind of build plate.
    pub plate: Option<String>,
}

/// Slicers that store more in a 3MF than the standard describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slicer {
    /// Bambu Studio and OrcaSlicer, which store it in the same way.
    Bambu,
    Prusa,
}

/// One named object in a [`Model`].
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    /// Shared, because a file can repeat one shape in many places.
    pub mesh: Arc<Mesh>,
    pub placement: Placement,
    /// The position of the part's group in [`Model::groups`]. Slicers move the
    /// parts of a group together, so they stay in place beside each other.
    pub group: usize,
    /// The filament of every spot that is not painted.
    pub filament: Option<FilamentNumber>,
    /// `None` if nothing is painted.
    pub paint: Option<Arc<Paint>>,
}

/// Where a [`Part`] sits in the model, and how it is turned and scaled.
///
/// Each row is one axis: three numbers that multiply x, y and z, then a
/// distance to move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement(pub [[f64; 4]; 3]);

/// The surface of a [`Part`]: points, and triangles that refer to them.
///
/// Triangles that touch refer to the same points, which is how tools know
/// they are joined.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    points: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
}

/// The box that exactly surrounds a shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Model {
    pub fn triangle_count(&self) -> usize {
        self.parts.iter().map(|p| p.mesh.triangles.len()).sum()
    }

    /// The box around every part, or `None` if there are no points.
    pub fn bounds(&self) -> Option<Bounds> {
        self.parts
            .iter()
            .filter_map(Part::bounds)
            .reduce(Bounds::union)
    }
}

impl Part {
    /// The box around the part where it sits in the model.
    pub fn bounds(&self) -> Option<Bounds> {
        if self.placement == Placement::IDENTITY {
            return self.mesh.bounds();
        }
        Bounds::around(
            self.mesh
                .points()
                .iter()
                .map(|&point| self.placement.apply(point)),
        )
    }
}

impl Part {
    /// The triangles of the mesh, with their corners in the order that makes
    /// them face outward. A mirror image turns that order around.
    pub(crate) fn facing_triangles(&self) -> impl Iterator<Item = [u32; 3]> {
        let is_mirrored = self.placement.is_mirrored();
        self.mesh.triangles.iter().map(
            move |&[a, b, c]| {
                if is_mirrored { [a, c, b] } else { [a, b, c] }
            },
        )
    }

    /// Every triangle where it sits in the model.
    pub(crate) fn placed_triangles(&self) -> impl Iterator<Item = [[f32; 3]; 3]> {
        self.facing_triangles().map(|triangle| {
            triangle.map(|index| self.placement.apply(self.mesh.points[index as usize]))
        })
    }
}

impl Placement {
    pub const IDENTITY: Self = Self([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]);

    pub fn shift(distance: [f32; 3]) -> Self {
        let mut placement = Self::IDENTITY;
        for (row, distance) in placement.0.iter_mut().zip(distance) {
            row[3] = distance.into();
        }
        placement
    }

    pub fn scale(factor: f64) -> Self {
        Self(Self::IDENTITY.0.map(|row| row.map(|value| value * factor)))
    }

    /// The placement that does `self` first and then `outer`.
    pub fn then(&self, outer: &Self) -> Self {
        Self(std::array::from_fn(|row| {
            std::array::from_fn(|column| {
                let inner = (0..3)
                    .map(|i| outer.0[row][i] * self.0[i][column])
                    .sum::<f64>();
                inner + if column == 3 { outer.0[row][3] } else { 0.0 }
            })
        }))
    }

    pub fn apply(&self, point: [f32; 3]) -> [f32; 3] {
        self.0.map(|[x, y, z, distance]| {
            let [px, py, pz] = point.map(f64::from);
            (x * px + y * py + z * pz + distance) as f32
        })
    }

    /// True if right angles don't stay right angles. That happens when a part
    /// is turned first, and then made longer in one direction.
    pub(crate) fn is_skewed(&self) -> bool {
        let column = |at: usize| self.0.map(|row| row[at]);
        let dot = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        [(0, 1), (0, 2), (1, 2)].into_iter().any(|(a, b)| {
            let (a, b) = (column(a), column(b));
            dot(a, b).abs() > 1e-6 * (dot(a, a) * dot(b, b)).sqrt()
        })
    }

    /// True if the part is turned into its mirror image.
    pub fn is_mirrored(&self) -> bool {
        let [a, b, c] = self.0;
        let volume = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
        volume < 0.0
    }
}

impl Mesh {
    /// Makes a mesh from triangles in a file, after checking that they are
    /// usable.
    pub(crate) fn from_file(
        triangles: impl ExactSizeIterator<Item = [[f32; 3]; 3]> + Clone,
        progress: &Progress,
    ) -> Result<Self, OpenError> {
        if triangles.len() == 0 {
            return Err(OpenError::NoTriangles);
        }
        if triangles.len() > (u32::MAX / 3) as usize {
            return Err(OpenError::TooLarge);
        }
        let bad = triangles
            .clone()
            .position(|triangle| !triangle.as_flattened().iter().all(|c| c.is_finite()));
        if let Some(index) = bad {
            return Err(OpenError::BadPosition {
                triangle: index + 1,
            });
        }
        Ok(Self::from_separate_triangles(triangles, progress)?)
    }

    /// Joins separate triangles into a mesh. Corners in exactly the same place
    /// become one shared point.
    fn from_separate_triangles(
        separate: impl ExactSizeIterator<Item = [[f32; 3]; 3]>,
        progress: &Progress,
    ) -> Result<Self, Cancelled> {
        let count = separate.len();
        // A closed mesh has about half as many points as triangles.
        let expected_points = count / 2 + 3;
        let mut points = Vec::with_capacity(expected_points);
        let mut index_of: FxHashMap<[u32; 3], u32> =
            FxHashMap::with_capacity_and_hasher(expected_points, Default::default());

        let mut triangles = Vec::with_capacity(count);
        for (index, corners) in separate.enumerate() {
            progress.step(index, count)?;
            triangles.push(corners.map(|corner| {
                // Adding zero turns -0.0 into 0.0. They are the same place
                // but have different bits.
                let corner = corner.map(|c| c + 0.0);
                match index_of.entry(corner.map(f32::to_bits)) {
                    Entry::Occupied(known) => *known.get(),
                    Entry::Vacant(new) => {
                        let index = points.len() as u32;
                        points.push(corner);
                        *new.insert(index)
                    }
                }
            }));
        }
        Ok(Self { points, triangles })
    }

    /// The same triangles, with every point somewhere else.
    pub(crate) fn moved(&self, to: impl Fn([f32; 3]) -> [f32; 3]) -> Self {
        Self {
            points: self.points.iter().map(|&point| to(point)).collect(),
            triangles: self.triangles.clone(),
        }
    }

    /// The same points with other triangles, which must refer to them.
    pub(crate) fn with_triangles(&self, triangles: Vec<[u32; 3]>) -> Self {
        Self::new(self.points.clone(), triangles)
    }

    /// The same mesh without points that no triangle refers to.
    pub(crate) fn without_loose_points(self) -> Self {
        let mut new = vec![u32::MAX; self.points.len()];
        for &corner in self.triangles.as_flattened() {
            new[corner as usize] = 0;
        }
        let mut points = Vec::with_capacity(self.points.len());
        for (point, new) in self.points.iter().zip(&mut new) {
            if *new == 0 {
                *new = points.len() as u32;
                points.push(*point);
            }
        }
        let triangles = self.triangles.iter();
        let triangles = triangles.map(|corners| corners.map(|corner| new[corner as usize]));
        Self::new(points, triangles.collect())
    }

    /// Every triangle must refer to points in the list.
    pub(crate) fn new(points: Vec<[f32; 3]>, triangles: Vec<[u32; 3]>) -> Self {
        Self { points, triangles }
    }

    pub fn points(&self) -> &[[f32; 3]] {
        &self.points
    }

    /// Each triangle is three positions in [`Mesh::points`].
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    pub fn bounds(&self) -> Option<Bounds> {
        Bounds::around(self.points.iter().copied())
    }
}

impl Bounds {
    pub(crate) fn around(points: impl Iterator<Item = [f32; 3]>) -> Option<Self> {
        points
            .map(|point| Self {
                min: point,
                max: point,
            })
            .reduce(Self::union)
    }

    /// Width, depth and height.
    pub fn size(&self) -> [f32; 3] {
        std::array::from_fn(|axis| self.max[axis] - self.min[axis])
    }

    pub fn center(&self) -> [f32; 3] {
        std::array::from_fn(|axis| self.min[axis] / 2.0 + self.max[axis] / 2.0)
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self {
            min: std::array::from_fn(|axis| self.min[axis].min(other.min[axis])),
            max: std::array::from_fn(|axis| self.max[axis].max(other.max[axis])),
        }
    }
}
