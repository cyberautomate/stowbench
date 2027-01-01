//! Print plates in saved files: where each slicer expects them, and a copy of
//! each plate on its own.
//!
//! StowBench lays plates out side by side along X, a fifth of a plate apart
//! (see [`Plates`]). PrusaSlicer 2.9 reads the beds of a file in the same way,
//! so a file for it needs no change. Bambu Studio and OrcaSlicer put plates
//! in a square grid, filled row by row, with rows going towards the front.
//! Their source calls this `compute_shape_position` in `PartPlate.cpp`.

use crate::arrange::BETWEEN_PLATES;
use crate::model::{Bounds, Model, Placement, Plates};

/// A file of StowBench's own in a saved 3MF. It says how big the plates are,
/// how many there are, and how they are laid out, so that StowBench can open
/// the file with the same plates. Slicers leave it alone.
pub(crate) const PLATES_FILE: &str = "Metadata/StowBench_plates.config";

/// The gap between plates in Bambu Studio, as a share of a plate.
const BAMBU_GAP: f64 = 0.2;

/// How the plates are laid out in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    /// Side by side along X, as StowBench and PrusaSlicer lay them out.
    Row,
    /// In a grid, as Bambu Studio and OrcaSlicer lay them out.
    Bambu,
}

/// What [`PLATES_FILE`] holds, such as
/// `{"size": [256, 256], "count": 3, "layout": "bambu"}`.
pub(crate) fn to_text(plates: &Plates, layout: Layout) -> String {
    let layout = match layout {
        Layout::Row => "row",
        Layout::Bambu => "bambu",
    };
    let [width, depth] = plates.size;
    serde_json::json!({"size": [width, depth], "count": plates.count, "layout": layout}).to_string()
}

/// Reads [`PLATES_FILE`]. Returns `None` if it doesn't make sense.
pub(crate) fn from_text(text: &str) -> Option<(Plates, Layout)> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let size = value.get("size")?.as_array()?;
    let [width, depth] = [size.first()?.as_f64()?, size.get(1)?.as_f64()?];
    let count = usize::try_from(value.get("count")?.as_u64()?).ok()?;
    let layout = match value.get("layout")?.as_str()? {
        "row" => Layout::Row,
        "bambu" => Layout::Bambu,
        _ => return None,
    };
    let is_sensible = width > 0.0 && depth > 0.0 && (1..=10_000).contains(&count);
    is_sensible.then_some((
        Plates {
            size: [width, depth],
            count,
            stride: width * (1.0 + BETWEEN_PLATES),
            by_hand: Vec::new(),
        },
        layout,
    ))
}

impl Plates {
    /// Where a plate starts in StowBench: its front left corner.
    pub fn row_origin(&self, plate: usize) -> [f64; 2] {
        [plate as f64 * self.stride, 0.0]
    }

    /// Where Bambu Studio and OrcaSlicer put the front left corner of a plate.
    pub fn bambu_origin(&self, plate: usize) -> [f64; 2] {
        let columns = bambu_columns(self.count);
        let (row, column) = (plate / columns, plate % columns);
        let [width, depth] = self.size;
        [
            column as f64 * width * (1.0 + BAMBU_GAP),
            -(row as f64) * depth * (1.0 + BAMBU_GAP),
        ]
    }

    /// The plate under a spot, in a file laid out in this way.
    pub(crate) fn plate_in(&self, layout: Layout, [x, y]: [f64; 2]) -> Option<usize> {
        (0..self.count).find(|&plate| {
            let [left, front] = self.origin(layout, plate);
            (left..=left + self.size[0]).contains(&x) && (front..=front + self.size[1]).contains(&y)
        })
    }

    pub(crate) fn origin(&self, layout: Layout, plate: usize) -> [f64; 2] {
        match layout {
            Layout::Row => self.row_origin(plate),
            Layout::Bambu => self.bambu_origin(plate),
        }
    }
}

/// How many plates Bambu Studio puts in a row: the square root of the count,
/// rounded up. This follows `compute_colum_count` in its `PartPlate.hpp`.
fn bambu_columns(count: usize) -> usize {
    let root = (count as f32).sqrt();
    let rounded = root.round();
    (if root > rounded {
        rounded + 1.0
    } else {
        rounded
    })
    .max(1.0) as usize
}

/// The middle of each group, seen from above, or `None` for an empty group.
pub(crate) fn group_middles(model: &Model) -> Vec<Option<[f64; 2]>> {
    let mut boxes: Vec<Option<Bounds>> = vec![None; model.groups.len()];
    for part in &model.parts {
        if let (Some(slot), Some(bounds)) = (boxes.get_mut(part.group), part.bounds()) {
            *slot = Some(slot.map_or(bounds, |old| old.union(bounds)));
        }
    }
    boxes
        .into_iter()
        .map(|bounds| {
            let [x, y, _] = bounds?.center();
            Some([f64::from(x), f64::from(y)])
        })
        .collect()
}

/// The plate that each group is on, in a model laid out by StowBench.
pub fn group_plates(model: &Model) -> Vec<Option<usize>> {
    let Some(plates) = &model.plates else {
        return vec![None; model.groups.len()];
    };
    group_middles(model)
        .into_iter()
        .map(|middle| plates.plate_in(Layout::Row, middle?))
        .collect()
}

/// How far to move each group so its plate is where a slicer expects it.
pub(crate) fn shifts(plates: &Plates, of_groups: &[Option<usize>], to: Layout) -> Vec<[f64; 2]> {
    of_groups
        .iter()
        .map(|plate| match plate {
            Some(plate) => {
                let [from_x, from_y] = plates.row_origin(*plate);
                let [to_x, to_y] = plates.origin(to, *plate);
                [to_x - from_x, to_y - from_y]
            }
            None => [0.0, 0.0],
        })
        .collect()
}

/// Moves each group of the model by its own distance.
pub(crate) fn shifted(model: &mut Model, shifts: &[[f64; 2]]) {
    for part in &mut model.parts {
        if let Some(&[x, y]) = shifts.get(part.group)
            && (x != 0.0 || y != 0.0)
        {
            part.placement = part
                .placement
                .then(&Placement::shift([x as f32, y as f32, 0.0]));
        }
    }
}

/// One model for each plate, with only its parts, moved onto the first plate.
/// Parts that are on no plate are in none of them.
pub fn plate_models(model: &Model) -> Vec<Model> {
    let Some(plates) = &model.plates else {
        return vec![model.clone()];
    };
    let of_groups = group_plates(model);
    (0..plates.count)
        .map(|plate| {
            let [x, y] = plates.row_origin(plate);
            let shift = Placement::shift([-x as f32, -y as f32, 0.0]);
            let mut groups = Vec::new();
            let mut new_group = vec![None; model.groups.len()];
            let parts = model
                .parts
                .iter()
                .filter(|part| of_groups.get(part.group).copied().flatten() == Some(plate))
                .map(|part| {
                    let group = *new_group[part.group].get_or_insert_with(|| {
                        groups.push(model.groups[part.group].clone());
                        groups.len() - 1
                    });
                    let mut part = part.clone();
                    part.group = group;
                    part.placement = part.placement.then(&shift);
                    part
                })
                .collect();
            Model {
                parts,
                groups,
                plates: Some(Plates {
                    count: 1,
                    by_hand: Vec::new(),
                    ..plates.clone()
                }),
                ..model.clone()
            }
        })
        .collect()
}

/// True if some parts are on no plate, so a file for each plate leaves them
/// out.
pub fn has_parts_off_plates(model: &Model) -> bool {
    let of_groups = group_plates(model);
    model.plates.is_some()
        && model
            .parts
            .iter()
            .any(|part| of_groups.get(part.group).copied().flatten().is_none())
}
