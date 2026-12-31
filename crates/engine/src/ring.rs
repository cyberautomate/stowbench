//! A large model for speed tests.

use std::f64::consts::TAU;
use std::sync::Arc;

use crate::model::{Mesh, Model, Part, Placement};

impl Model {
    /// A closed ring with a rippled surface, and about this many triangles. It
    /// is 11 cm wide.
    pub fn ring(triangles: usize) -> Self {
        let steps = ((triangles / 2) as f64).sqrt().round().max(3.0) as usize;
        let mut points = Vec::with_capacity(steps * steps);
        let mut triangles = Vec::with_capacity(steps * steps * 2);
        let turn = |step: usize| step as f64 / steps as f64 * TAU;
        for i in 0..steps {
            for j in 0..steps {
                let (around, across) = (turn(i), turn(j));
                let ripple = 15.0 + 0.5 * (around * 40.0).sin() * (across * 20.0).sin();
                let reach = 40.0 + ripple * across.cos();
                let point = [
                    reach * around.cos(),
                    reach * around.sin(),
                    ripple * across.sin(),
                ];
                points.push(point.map(|value| value as f32));
                let at = |i: usize, j: usize| (i % steps * steps + j % steps) as u32;
                let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                triangles.extend([[a, b, c], [a, c, d]]);
            }
        }
        Self {
            parts: vec![Part {
                name: String::from("Ring"),
                mesh: Arc::new(Mesh::new(points, triangles)),
                placement: Placement::IDENTITY,
                group: 0,
                filament: None,
                paint: None,
            }],
            palette: Vec::new(),
            groups: vec![None],
            slicer: None,
            printer: None,
            plates: None,
        }
    }
}
