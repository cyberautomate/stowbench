//! Simple shapes: a box, cylinder, cone or sphere added as a new part,
//! standing on a flat face of the model or alone beside it.

use std::f64::consts::PI;
use std::sync::Arc;

use crate::arrange::GAP;
use crate::cut::Plane;
use crate::paint::FilamentNumber;
use crate::text::{SINK, face_axes};
use crate::{EditError, Mesh, Model, Part, Placement};

type Point = [f64; 3];

/// A shape and its size, in millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Box { width: f64, depth: f64, height: f64 },
    Cylinder { diameter: f64, height: f64 },
    Cone { diameter: f64, height: f64 },
    Sphere { diameter: f64 },
}

/// Where a shape stands on a flat face of a part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnFace {
    /// The position in [`Model::parts`] of the part with the face.
    pub part: usize,
    /// The middle of the shape's base on the face, and the way the face
    /// faces, in the model.
    pub place: Plane,
}

/// A shape to add to a model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeEdit {
    pub shape: Shape,
    /// `None` puts the shape alone on the plate, beside the model, as a new
    /// group, the same gap from it as Arrange leaves.
    pub on: Option<OnFace>,
    /// Turned anticlockwise, seen from above the face, in degrees.
    pub turn: f64,
    /// `None` takes the filament of the part it stands on, or none.
    pub filament: Option<FilamentNumber>,
}

/// How far a curved side may be from a true circle, in millimetres.
const TOLERANCE: f64 = 0.01;

impl Shape {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Box { .. } => "Box",
            Self::Cylinder { .. } => "Cylinder",
            Self::Cone { .. } => "Cone",
            Self::Sphere { .. } => "Sphere",
        }
    }

    fn sizes(&self) -> Vec<f64> {
        match *self {
            Self::Box {
                width,
                depth,
                height,
            } => vec![width, depth, height],
            Self::Cylinder { diameter, height } | Self::Cone { diameter, height } => {
                vec![diameter, height]
            }
            Self::Sphere { diameter } => vec![diameter],
        }
    }

    /// Width and depth of the box around it, seen from above.
    fn footprint(&self) -> [f64; 2] {
        match *self {
            Self::Box { width, depth, .. } => [width, depth],
            Self::Cylinder { diameter, .. }
            | Self::Cone { diameter, .. }
            | Self::Sphere { diameter } => [diameter, diameter],
        }
    }

    /// Steps round a circle, and how the unit circle is stretched across
    /// and up. A box is a circle of four steps, stretched.
    fn round(&self) -> (usize, f64, [f64; 2]) {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        match *self {
            Self::Box { width, depth, .. } => (4, PI / 4.0, [width * half, depth * half]),
            Self::Cylinder { diameter, .. }
            | Self::Cone { diameter, .. }
            | Self::Sphere { diameter } => (steps(diameter / 2.0), 0.0, [diameter / 2.0; 2]),
        }
    }

    /// The outline from the bottom up, as (distance from the middle, on the
    /// unit circle, and height). It starts and ends on the middle line.
    /// `bottom` is how far the shape goes below the face.
    fn profile(&self, bottom: f64) -> Vec<(f64, f64)> {
        match *self {
            Self::Box { height, .. } | Self::Cylinder { height, .. } => {
                vec![(0.0, -bottom), (1.0, -bottom), (1.0, height), (0.0, height)]
            }
            Self::Cone { height, .. } => {
                let mut profile = vec![(0.0, -bottom), (1.0, -bottom)];
                if bottom > 0.0 {
                    profile.push((1.0, 0.0));
                }
                profile.push((0.0, height));
                profile
            }
            Self::Sphere { diameter } => {
                let radius = diameter / 2.0;
                let middle = radius - bottom;
                let rings = steps(radius) / 2;
                (0..=rings)
                    .map(|ring| {
                        let (sin, cos) = (PI * ring as f64 / rings as f64).sin_cos();
                        (
                            if ring == 0 || ring == rings { 0.0 } else { sin },
                            middle - radius * cos,
                        )
                    })
                    .collect()
            }
        }
    }

    /// Where the shape meets the face, on the unit circle.
    fn base_size(&self) -> f64 {
        match *self {
            Self::Sphere { diameter } => {
                let radius = diameter / 2.0;
                (radius * radius - (radius - SINK).powi(2)).max(0.0).sqrt() / radius
            }
            _ => 1.0,
        }
    }
}

/// Steps round a circle of this radius, so that no side is further than
/// [`TOLERANCE`] from it: a multiple of four, from 16 to 256.
pub(crate) fn steps(radius: f64) -> usize {
    let angle = if radius > TOLERANCE {
        (1.0 - TOLERANCE / radius).acos()
    } else {
        PI
    };
    let steps = (PI / angle).ceil() as usize;
    steps.div_ceil(4).clamp(4, 64) * 4
}

/// A shape turned round its middle line: points and triangles, facing out.
fn lathe(profile: &[(f64, f64)], steps: usize, start: f64, stretch: [f64; 2]) -> Mesh {
    let mut points: Vec<[f32; 3]> = Vec::new();
    // Where each step of the profile starts in `points`, and whether it is
    // one point on the middle line or a ring.
    let mut rows: Vec<(u32, bool)> = Vec::new();
    for &(size, height) in profile {
        let first = points.len() as u32;
        if size == 0.0 {
            points.push([0.0, 0.0, height as f32]);
            rows.push((first, false));
        } else {
            for step in 0..steps {
                let (sin, cos) = (start + 2.0 * PI * step as f64 / steps as f64).sin_cos();
                points.push([
                    (stretch[0] * size * cos) as f32,
                    (stretch[1] * size * sin) as f32,
                    height as f32,
                ]);
            }
            rows.push((first, true));
        }
    }
    let mut triangles = Vec::new();
    let around = |first: u32, step: usize| first + (step % steps) as u32;
    for pair in rows.windows(2) {
        let ((low, low_ring), (high, high_ring)) = (pair[0], pair[1]);
        for step in 0..steps {
            let (a, b) = (around(low, step), around(low, step + 1));
            let (c, d) = (around(high, step), around(high, step + 1));
            match (low_ring, high_ring) {
                (true, true) => {
                    triangles.push([a, b, d]);
                    triangles.push([a, d, c]);
                }
                (false, true) => triangles.push([low, d, c]),
                (true, false) => triangles.push([high, a, b]),
                (false, false) => {}
            }
        }
    }
    Mesh::new(points, triangles)
}

impl ShapeEdit {
    /// Across, up and out for the shape, and the middle of its base, in the
    /// model.
    fn frame(&self, model: &Model) -> (Point, Point, Point, Point) {
        match self.on {
            Some(on) => {
                let (right, up, out) = face_axes(on.place.normal, self.turn);
                (right, up, out, on.place.point)
            }
            None => {
                let (sin, cos) = self.turn.to_radians().sin_cos();
                let [width, _] = self.shape.footprint();
                let middle = match model.bounds() {
                    Some(bounds) => [
                        f64::from(bounds.max[0]) + GAP + width / 2.0,
                        f64::from(bounds.center()[1]),
                        f64::from(bounds.min[2]),
                    ],
                    None => [0.0; 3],
                };
                ([cos, sin, 0.0], [-sin, cos, 0.0], [0.0, 0.0, 1.0], middle)
            }
        }
    }

    fn place(&self, model: &Model, [x, y, z]: [f32; 3]) -> Point {
        let (right, up, out, middle) = self.frame(model);
        let [x, y, z] = [x, y, z].map(f64::from);
        std::array::from_fn(|k| middle[k] + right[k] * x + up[k] * y + out[k] * z)
    }

    /// The shape where it would go: points in the model, and triangles.
    fn mesh(&self, model: &Model) -> Mesh {
        let bottom = if self.on.is_some() { SINK } else { 0.0 };
        let (steps, start, stretch) = self.shape.round();
        let local = lathe(&self.shape.profile(bottom), steps, start, stretch);
        let points = local
            .points()
            .iter()
            .map(|&point| self.place(model, point).map(|v| v as f32))
            .collect();
        Mesh::new(points, local.triangles().to_vec())
    }

    /// Where the shape meets the face or the plate, in the model: one loop.
    pub fn base(&self, model: &Model) -> Vec<Point> {
        let (steps, start, stretch) = self.shape.round();
        let size = self.shape.base_size();
        (0..steps)
            .map(|step| {
                let (sin, cos) = (start + 2.0 * PI * step as f64 / steps as f64).sin_cos();
                let spot = [stretch[0] * size * cos, stretch[1] * size * sin, 0.0];
                self.place(model, spot.map(|v| v as f32))
            })
            .collect()
    }

    /// Lines to draw the shape with before it is added: loops round it at
    /// its base, its widest and its top, in the model.
    pub fn outline(&self, model: &Model) -> Vec<Vec<Point>> {
        let (steps, start, stretch) = self.shape.round();
        let mut heights: Vec<(f64, f64)> = vec![(self.shape.base_size(), 0.0)];
        match self.shape {
            Shape::Box { height, .. } | Shape::Cylinder { height, .. } => {
                heights.push((1.0, height));
            }
            Shape::Cone { .. } => {}
            Shape::Sphere { diameter } => {
                let bottom = if self.on.is_some() { SINK } else { 0.0 };
                heights.push((1.0, diameter / 2.0 - bottom));
            }
        }
        let mut lines: Vec<Vec<Point>> = heights
            .into_iter()
            .map(|(size, height)| {
                (0..=steps)
                    .map(|step| {
                        let (sin, cos) = (start + 2.0 * PI * step as f64 / steps as f64).sin_cos();
                        let spot = [stretch[0] * size * cos, stretch[1] * size * sin, height];
                        self.place(model, spot.map(|v| v as f32))
                    })
                    .collect()
            })
            .collect();
        // Two loops over the top of a ball.
        if let Shape::Sphere { diameter } = self.shape {
            let radius = diameter / 2.0;
            let bottom = if self.on.is_some() { SINK } else { 0.0 };
            for [across, up] in [[1.0, 0.0], [0.0, 1.0]] {
                let lap = (0..=steps)
                    .map(|step| {
                        let (sin, cos) = (2.0 * PI * step as f64 / steps as f64).sin_cos();
                        let spot = [
                            radius * cos * across,
                            radius * cos * up,
                            radius - bottom + radius * sin,
                        ];
                        self.place(model, spot.map(|v| v as f32))
                    })
                    .collect();
                lines.push(lap);
            }
        }
        // Lines up the side, at the corners of a box or four of a round one.
        let tops = match self.shape {
            Shape::Box { height, .. } | Shape::Cylinder { height, .. } => Some((1.0, height)),
            Shape::Cone { height, .. } => Some((0.0, height)),
            Shape::Sphere { .. } => None,
        };
        if let Some((top_size, height)) = tops {
            for step in (0..steps).step_by((steps / 4).max(1)) {
                let (sin, cos) = (start + 2.0 * PI * step as f64 / steps as f64).sin_cos();
                let at = |size: f64, height: f64| {
                    let spot = [stretch[0] * size * cos, stretch[1] * size * sin, height];
                    self.place(model, spot.map(|v| v as f32))
                };
                lines.push(vec![at(1.0, 0.0), at(top_size, height)]);
            }
        }
        lines
    }
}

/// Adds a shape to a model as a new part.
pub fn add_shape(model: &Model, edit: &ShapeEdit) -> Result<Model, EditError> {
    if !edit
        .shape
        .sizes()
        .iter()
        .all(|size| size.is_finite() && *size > 0.0)
    {
        return Err(EditError::NotAboveZero);
    }
    if edit.shape.sizes().iter().any(|size| *size > 1.0e6) {
        return Err(EditError::TooLarge);
    }
    let mut new = model.clone();
    let (group, filament) = match edit.on {
        Some(on) => {
            let part = model.parts.get(on.part).ok_or(EditError::OffFace)?;
            let plane = Plane {
                point: on.place.point,
                normal: on.place.normal,
            };
            if !crate::connect::spots_on_face(part, plane, &edit.base(model)) {
                return Err(EditError::OffFace);
            }
            (part.group, edit.filament.or(part.filament))
        }
        None => {
            new.groups.push(Some(String::from(edit.shape.name())));
            (new.groups.len() - 1, edit.filament)
        }
    };
    new.parts.push(Part {
        name: String::from(edit.shape.name()),
        mesh: Arc::new(edit.mesh(model)),
        placement: Placement::IDENTITY,
        group,
        filament,
        paint: None,
    });
    Ok(new)
}
