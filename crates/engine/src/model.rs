use std::collections::hash_map::Entry;

use rustc_hash::FxHashMap;

/// Everything in the file that is open. All lengths are in millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub parts: Vec<Part>,
}

/// One named object in a [`Model`].
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub mesh: Mesh,
}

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
            .filter_map(|p| p.mesh.bounds())
            .reduce(Bounds::union)
    }
}

impl Mesh {
    /// Joins separate triangles into a mesh. Corners in exactly the same place
    /// become one shared point.
    ///
    /// The caller must make sure that three times the number of triangles fits
    /// in a `u32`.
    pub(crate) fn from_separate_triangles(
        triangles: impl ExactSizeIterator<Item = [[f32; 3]; 3]>,
    ) -> Self {
        // A closed mesh has about half as many points as triangles.
        let expected_points = triangles.len() / 2 + 3;
        let mut points = Vec::with_capacity(expected_points);
        let mut index_of: FxHashMap<[u32; 3], u32> =
            FxHashMap::with_capacity_and_hasher(expected_points, Default::default());

        let triangles = triangles
            .map(|corners| {
                corners.map(|corner| {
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
                })
            })
            .collect();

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
        let first = *self.points.first()?;
        let start = Bounds {
            min: first,
            max: first,
        };
        Some(self.points.iter().fold(start, |bounds, &point| {
            bounds.union(Bounds {
                min: point,
                max: point,
            })
        }))
    }
}

impl Bounds {
    /// Width, depth and height.
    pub fn size(&self) -> [f32; 3] {
        std::array::from_fn(|axis| self.max[axis] - self.min[axis])
    }

    pub fn center(&self) -> [f32; 3] {
        std::array::from_fn(|axis| self.min[axis] / 2.0 + self.max[axis] / 2.0)
    }

    fn union(self, other: Self) -> Self {
        Self {
            min: std::array::from_fn(|axis| self.min[axis].min(other.min[axis])),
            max: std::array::from_fn(|axis| self.max[axis].max(other.max[axis])),
        }
    }
}
