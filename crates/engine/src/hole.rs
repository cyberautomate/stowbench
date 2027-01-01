//! Holes: round or square, cut into a flat face to a depth or all the way
//! through, with the connector hole code.

use std::f64::consts::PI;

use crate::connect::{ConnectError, cut_pockets, cut_through};
use crate::cut::Plane;
use crate::text::face_axes;
use crate::{EditError, Model};

type Point = [f64; 3];

/// The shape of a hole and its size, in millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HoleShape {
    Round {
        diameter: f64,
    },
    /// A square with sides this long.
    Square {
        side: f64,
    },
}

/// A hole to cut into a flat face of a part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoleEdit {
    /// The position in [`Model::parts`] of the part with the face.
    pub part: usize,
    /// The middle of the hole on the face, and the way the face faces, in
    /// the model.
    pub place: Plane,
    pub shape: HoleShape,
    /// How deep the hole goes. `None` goes all the way through, out of the
    /// flat face straight opposite.
    pub depth: Option<f64>,
    /// Turned anticlockwise, seen from outside the face, in degrees.
    pub turn: f64,
}

impl HoleEdit {
    /// The hole's outline on the face, in the model.
    pub fn outline(&self) -> Vec<Point> {
        let (right, up, _) = face_axes(self.place.normal, self.turn);
        let spots: Vec<[f64; 2]> = match self.shape {
            HoleShape::Round { diameter } => {
                let radius = diameter / 2.0;
                let steps = crate::shape::steps(radius);
                (0..steps)
                    .map(|step| {
                        let (sin, cos) = (2.0 * PI * step as f64 / steps as f64).sin_cos();
                        [radius * cos, radius * sin]
                    })
                    .collect()
            }
            HoleShape::Square { side } => {
                let half = side / 2.0;
                vec![[-half, -half], [half, -half], [half, half], [-half, half]]
            }
        };
        spots
            .into_iter()
            .map(|[x, y]| std::array::from_fn(|k| self.place.point[k] + right[k] * x + up[k] * y))
            .collect()
    }
}

/// Cuts a hole into a part of a model.
pub fn add_hole(model: &Model, edit: &HoleEdit) -> Result<Model, EditError> {
    let size = match edit.shape {
        HoleShape::Round { diameter } => diameter,
        HoleShape::Square { side } => side,
    };
    let sizes_ok = size.is_finite()
        && size > 0.0
        && edit
            .depth
            .is_none_or(|depth| depth.is_finite() && depth > 0.0);
    if !sizes_ok {
        return Err(EditError::NotAboveZero);
    }
    let part = model.parts.get(edit.part).ok_or(EditError::OffFace)?;
    let plane = Plane {
        point: edit.place.point,
        normal: edit.place.normal,
    };
    let outline = [edit.outline()];
    let cut = match edit.depth {
        Some(depth) => cut_pockets(part, plane, &outline, depth, true),
        None => cut_through(part, plane, &outline),
    };
    let cut = cut.map_err(|error| match error {
        ConnectError::NoFace => EditError::OffFace,
        ConnectError::NearEdge | ConnectError::Overlap => EditError::HoleNearEdge,
        ConnectError::BreaksThrough => EditError::HoleBreaksThrough,
        ConnectError::NoFarFace => EditError::NoFarFace,
    })?;
    let mut new = model.clone();
    new.parts[edit.part] = cut;
    Ok(new)
}
