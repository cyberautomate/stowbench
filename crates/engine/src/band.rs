//! Painting a band between two heights.

use std::sync::Arc;

use crate::model::Model;
use crate::paint::{Cover, FilamentNumber, Paint, Shape, Spot};
use crate::progress::{Cancelled, Progress};

/// Everything between two heights, in all parts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// The lowest and highest point of the band, in millimetres. They are
    /// heights in the model, as [`Model::bounds`] gives them.
    pub from: f64,
    pub to: f64,
    pub filament: FilamentNumber,
}

/// How finely triangles are divided at the edges of a band, in millimetres.
/// A layer is rarely thinner than this.
const FINEST: f64 = 0.05;

impl Band {
    pub(crate) fn paint(&self, model: &Model, progress: &Progress) -> Result<Model, Cancelled> {
        let mut model = model.clone();
        let slab = Slab {
            from: self.from.min(self.to),
            to: self.from.max(self.to),
        };
        let total = model.triangle_count();
        let mut done = 0;
        for part in &mut model.parts {
            let mesh = Arc::clone(&part.mesh);
            let own = part.filament;
            let mut new: Option<Paint> = None;
            for (triangle, corners) in mesh.triangles().iter().enumerate() {
                progress.step(done, total)?;
                done += 1;
                let corners = corners.map(|corner| {
                    let point = mesh.points()[corner as usize];
                    part.placement.apply(point).map(f64::from)
                });
                let cover = slab.cover(&corners);
                if cover == Cover::Nothing {
                    continue;
                }
                let bare = Spot::Whole(None);
                let spot = part
                    .paint
                    .as_ref()
                    .map_or(bare, |paint| paint.spot(triangle));
                if let Some(spot) =
                    spot.paint_with(corners, cover, &slab, self.filament, own, FINEST)
                {
                    let count = mesh.triangles().len();
                    let old = part.paint.as_deref();
                    let new = new
                        .get_or_insert_with(|| old.cloned().unwrap_or_else(|| Paint::bare(count)));
                    new.set(triangle, spot);
                }
            }
            if let Some(new) = new {
                if new.is_all(self.filament) {
                    part.filament = Some(self.filament);
                    part.paint = None;
                } else {
                    part.paint = Some(Arc::new(new));
                }
            }
        }
        Ok(model)
    }
}

/// The space between two heights.
struct Slab {
    from: f64,
    to: f64,
}

impl Shape for Slab {
    fn cover(&self, corners: &[[f64; 3]; 3]) -> Cover {
        let heights = corners.map(|corner| corner[2]);
        let lowest = heights.into_iter().fold(f64::INFINITY, f64::min);
        let highest = heights.into_iter().fold(f64::NEG_INFINITY, f64::max);
        if highest < self.from || lowest > self.to {
            Cover::Nothing
        } else if lowest >= self.from && highest <= self.to {
            Cover::All
        } else {
            Cover::Partly
        }
    }

    fn has(&self, spot: [f64; 3]) -> bool {
        (self.from..=self.to).contains(&spot[2])
    }
}
