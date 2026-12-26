//! Shared by the tests that paint.

use stowbench_engine::{Command, Filament, FilamentNumber, Model, PaletteChange};

use super::{box_triangles, model};

pub type Point = [f64; 3];

/// A box that is white and can be painted with red.
pub fn white_box(size: [f32; 3]) -> Model {
    colored(&model(&box_triangles([0.0; 3], size)))
}

pub fn colored(model: &Model) -> Model {
    let filament = |color| Filament {
        name: None,
        profile: None,
        color,
    };
    let add = PaletteChange::Add(vec![filament([255; 3]), filament([255, 0, 0])]);
    Command::Palette(add).run(model).unwrap()
}

/// Every piece of the first part that has the second filament, or that has
/// not.
pub fn pieces(model: &Model, is_red: bool) -> Vec<[Point; 3]> {
    let part = &model.parts[0];
    let mut found = Vec::new();
    for (index, triangle) in part.mesh.triangles().iter().enumerate() {
        let corners = triangle.map(|corner| part.mesh.points()[corner as usize]);
        let mut add = |corners: [[f32; 3]; 3], filament: Option<FilamentNumber>| {
            if (filament.or(part.filament) == FilamentNumber::new(2)) == is_red {
                found.push(corners.map(|corner| part.placement.apply(corner).map(f64::from)));
            }
        };
        match &part.paint {
            Some(paint) => paint.pieces(index, corners, add),
            None => add(corners, None),
        }
    }
    found
}

pub fn area(pieces: &[[Point; 3]]) -> f64 {
    let one = |[a, b, c]: &[Point; 3]| {
        let [u, v]: [Point; 2] =
            [b, c].map(|point| std::array::from_fn(|axis| point[axis] - a[axis]));
        let across = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        across.iter().map(|value| value * value).sum::<f64>().sqrt() / 2.0
    };
    pieces.iter().map(one).sum()
}
