//! Text: the outlines of letters from a font, laid out in lines, and turned
//! into closed shapes.
//!
//! Outlines come from skrifa, the font reader that the app's window library
//! already uses. Curves are cut into short straight pieces. A letter is its
//! outlines filled by the even-odd rule: a spot is inside if a line from it
//! crosses the outlines an odd number of times, so the middle of an "o"
//! stays open.

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

/// A spot on a flat face, or in the plane of the text.
pub type Flat = [f64; 2];

/// Why text can't be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextError {
    /// The file is not a font that can be read.
    NotAFont,
    /// There is nothing to draw: no text, or only spaces.
    NoLetters,
    /// The outlines of the letters cross each other. Some fonts draw a
    /// letter from pieces that overlap, which StowBench can't fill yet.
    Overlapping,
}

impl std::fmt::Display for TextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotAFont => "This file isn't a font that StowBench can read.",
            Self::NoLetters => "There are no letters to add. Type some text.",
            Self::Overlapping => {
                "The letters of this font are drawn from pieces that overlap, which StowBench can't fill yet. Try another font."
            }
        })
    }
}

/// How far apart lines are, as a share of the letter height, when the font
/// doesn't say.
const LINE_STEP: f64 = 1.6;

/// The outlines of `text` in `font`, with capital letters `height`
/// millimetres tall, each line centered, and the whole centered on zero.
pub fn letter_outlines(font: &[u8], text: &str, height: f64) -> Result<Vec<Vec<Flat>>, TextError> {
    let font = FontRef::new(font)
        .or_else(|_| FontRef::from_index(font, 0))
        .map_err(|_| TextError::NotAFont)?;
    let metrics = font.metrics(Size::unscaled(), LocationRef::default());
    let per_em = f64::from(metrics.units_per_em.max(1));
    let capitals = metrics
        .cap_height
        .map(f64::from)
        .filter(|&cap| cap > 0.0)
        .unwrap_or(0.7 * per_em);
    let scale = height / capitals;
    let line_step = {
        let step = f64::from(metrics.ascent - metrics.descent + metrics.leading);
        if step > 0.0 {
            step * scale
        } else {
            LINE_STEP * height
        }
    };
    let charmap = font.charmap();
    let glyphs = font.outline_glyphs();
    let advances = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    let settings = || DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
    let mut all: Vec<Vec<Flat>> = Vec::new();
    for (row, line) in text.lines().enumerate() {
        let mut pen = Pen {
            tolerance: height / 200.0 / scale,
            ..Pen::default()
        };
        let mut x = 0.0;
        for letter in line.chars() {
            let letter = if letter == '\t' { ' ' } else { letter };
            let id = charmap.map(letter).unwrap_or(GlyphId::NOTDEF);
            pen.shift = x;
            if let Some(glyph) = glyphs.get(id) {
                glyph
                    .draw(settings(), &mut pen)
                    .map_err(|_| TextError::NotAFont)?;
                pen.close();
            }
            x += f64::from(advances.advance_width(id).unwrap_or(0.0));
        }
        let down = -(row as f64) * line_step;
        let outlines: Vec<Vec<Flat>> = pen
            .done
            .into_iter()
            .map(|outline| {
                outline
                    .into_iter()
                    .map(|[x, y]| [x * scale, y * scale + down])
                    .collect()
            })
            .collect();
        // Each line centered on its own.
        if let Some((low, high)) = bounds(&outlines) {
            let middle = (low[0] + high[0]) / 2.0;
            all.extend(
                outlines
                    .into_iter()
                    .map(|outline| outline.into_iter().map(|[x, y]| [x - middle, y]).collect()),
            );
        }
    }
    let all: Vec<Vec<Flat>> = all
        .into_iter()
        .filter_map(|outline| cleaned(outline, height * 1e-6))
        .collect();
    let Some((low, high)) = bounds(&all) else {
        return Err(TextError::NoLetters);
    };
    let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
    let all: Vec<Vec<Flat>> = all
        .into_iter()
        .map(|outline| {
            outline
                .into_iter()
                .map(|[x, y]| [x - middle[0], y - middle[1]])
                .collect()
        })
        .collect();
    if crosses(&all) {
        return Err(TextError::Overlapping);
    }
    Ok(all)
}

/// Collects the outlines that a font draws, cutting curves into straight
/// pieces no further than `tolerance` from the curve.
#[derive(Default)]
struct Pen {
    tolerance: f64,
    /// Added to every X, for the letter's place on the line.
    shift: f64,
    now: Vec<Flat>,
    done: Vec<Vec<Flat>>,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> Flat {
        [f64::from(x) + self.shift, f64::from(y)]
    }

    fn last(&self) -> Flat {
        self.now.last().copied().unwrap_or([self.shift, 0.0])
    }

    /// How many straight pieces a curve needs, from how far its middle can
    /// be from a straight line.
    fn pieces(&self, bend: f64) -> usize {
        ((bend / self.tolerance.max(1e-12)).sqrt().ceil() as usize).clamp(1, 64)
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.now.push(self.at(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.now.push(self.at(x, y));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (p0, c, p1) = (self.last(), self.at(cx0, cy0), self.at(x, y));
        let bend = length([p0[0] - 2.0 * c[0] + p1[0], p0[1] - 2.0 * c[1] + p1[1]]) / 4.0;
        let n = self.pieces(bend);
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let s = 1.0 - t;
            self.now.push(std::array::from_fn(|axis| {
                s * s * p0[axis] + 2.0 * s * t * c[axis] + t * t * p1[axis]
            }));
        }
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (p0, c0, c1, p1) = (
            self.last(),
            self.at(cx0, cy0),
            self.at(cx1, cy1),
            self.at(x, y),
        );
        let bend =
            length([p0[0] - 2.0 * c0[0] + c1[0], p0[1] - 2.0 * c0[1] + c1[1]]).max(length([
                c0[0] - 2.0 * c1[0] + p1[0],
                c0[1] - 2.0 * c1[1] + p1[1],
            ])) * 0.75;
        let n = self.pieces(bend);
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let s = 1.0 - t;
            self.now.push(std::array::from_fn(|axis| {
                s * s * s * p0[axis]
                    + 3.0 * s * s * t * c0[axis]
                    + 3.0 * s * t * t * c1[axis]
                    + t * t * t * p1[axis]
            }));
        }
    }

    fn close(&mut self) {
        if !self.now.is_empty() {
            self.done.push(std::mem::take(&mut self.now));
        }
    }
}

/// An outline without points that repeat or lie on the straight line between
/// their neighbours. `None` if nothing with an area is left.
fn cleaned(outline: Vec<Flat>, near: f64) -> Option<Vec<Flat>> {
    let mut points: Vec<Flat> = Vec::with_capacity(outline.len());
    for point in outline {
        if points
            .last()
            .is_none_or(|last| length([point[0] - last[0], point[1] - last[1]]) > near)
        {
            points.push(point);
        }
    }
    while points.len() > 1
        && length([
            points[0][0] - points[points.len() - 1][0],
            points[0][1] - points[points.len() - 1][1],
        ]) <= near
    {
        points.pop();
    }
    // Leave out points on a straight line, which only make thin triangles.
    let mut changed = true;
    while changed && points.len() > 3 {
        changed = false;
        let n = points.len();
        for k in 0..n {
            let (a, b, c) = (points[(k + n - 1) % n], points[k], points[(k + 1) % n]);
            let turn = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            let size = length([c[0] - a[0], c[1] - a[1]]);
            if turn.abs() <= near * size {
                points.remove(k);
                changed = true;
                break;
            }
        }
    }
    (points.len() >= 3 && area(&points).abs() > near * near).then_some(points)
}

/// Twice the area inside an outline, above zero if it goes anticlockwise.
pub(crate) fn area(outline: &[Flat]) -> f64 {
    let n = outline.len();
    (0..n)
        .map(|k| {
            let (p, q) = (outline[k], outline[(k + 1) % n]);
            p[0] * q[1] - q[0] * p[1]
        })
        .sum()
}

fn length(a: Flat) -> f64 {
    a[0].hypot(a[1])
}

pub(crate) fn bounds(outlines: &[Vec<Flat>]) -> Option<(Flat, Flat)> {
    let mut points = outlines.iter().flatten().peekable();
    points.peek()?;
    Some(
        points.fold(([f64::MAX; 2], [f64::MIN; 2]), |(low, high), p| {
            (
                [low[0].min(p[0]), low[1].min(p[1])],
                [high[0].max(p[0]), high[1].max(p[1])],
            )
        }),
    )
}

/// True if a spot is inside the outlines by the even-odd rule.
pub(crate) fn inside(outlines: &[Vec<Flat>], spot: Flat) -> bool {
    let mut odd = false;
    for outline in outlines {
        let n = outline.len();
        for k in 0..n {
            let ([x0, y0], [x1, y1]) = (outline[k], outline[(k + 1) % n]);
            if (y0 > spot[1]) != (y1 > spot[1]) {
                let x = x0 + (spot[1] - y0) / (y1 - y0) * (x1 - x0);
                if x > spot[0] {
                    odd = !odd;
                }
            }
        }
    }
    odd
}

/// True if any two sides of the outlines cross, other than neighbours that
/// share a corner.
pub(crate) fn crosses(outlines: &[Vec<Flat>]) -> bool {
    let boxes: Vec<(Flat, Flat)> = outlines
        .iter()
        .filter_map(|outline| bounds(std::slice::from_ref(outline)))
        .collect();
    for (a, first) in outlines.iter().enumerate() {
        for (b, second) in outlines.iter().enumerate().skip(a) {
            let (low_a, high_a) = boxes[a];
            let (low_b, high_b) = boxes[b];
            if low_a[0] > high_b[0]
                || low_b[0] > high_a[0]
                || low_a[1] > high_b[1]
                || low_b[1] > high_a[1]
            {
                continue;
            }
            let (n, m) = (first.len(), second.len());
            for i in 0..n {
                let (p, q) = (first[i], first[(i + 1) % n]);
                for j in 0..m {
                    if a == b && (j == i || j == (i + 1) % n || (j + 1) % m == i) {
                        continue;
                    }
                    let (r, s) = (second[j], second[(j + 1) % m]);
                    if proper_cross(p, q, r, s) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn side(p: Flat, q: Flat, r: Flat) -> f64 {
    (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
}

fn proper_cross(p: Flat, q: Flat, r: Flat, s: Flat) -> bool {
    let (d1, d2) = (side(r, s, p), side(r, s, q));
    let (d3, d4) = (side(p, q, r), side(p, q, s));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Triangles that fill the outlines by the even-odd rule, anticlockwise.
/// Corners are positions in the outlines' points, counted through them one
/// outline after another. `None` if the outlines cross.
pub(crate) fn fill(outlines: &[Vec<Flat>]) -> Option<Vec<[u32; 3]>> {
    let mut face = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
    let mut point_of: Vec<Option<u32>> = Vec::new();
    let mut at = 0_u32;
    for outline in outlines {
        let mut handles = Vec::with_capacity(outline.len());
        for &[x, y] in outline {
            let handle = face.insert(Point2::new(x, y)).ok()?;
            let index = handle.index();
            if point_of.len() <= index {
                point_of.resize(index + 1, None);
            }
            point_of[index].get_or_insert(at);
            handles.push(handle);
            at += 1;
        }
        for k in 0..handles.len() {
            let (a, b) = (handles[k], handles[(k + 1) % handles.len()]);
            if a == b || !face.can_add_constraint(a, b) {
                return None;
            }
            face.add_constraint(a, b);
        }
    }
    let mut triangles = Vec::new();
    for triangle in face.inner_faces() {
        let handles = triangle.vertices();
        let spots = handles.map(|h| {
            let p = h.position();
            [p.x, p.y]
        });
        let middle = [
            (spots[0][0] + spots[1][0] + spots[2][0]) / 3.0,
            (spots[0][1] + spots[1][1] + spots[2][1]) / 3.0,
        ];
        if !inside(outlines, middle) {
            continue;
        }
        let corners = handles.map(|h| point_of[h.fix().index()].unwrap_or(0));
        triangles.push(if side(spots[0], spots[1], spots[2]) > 0.0 {
            corners
        } else {
            [corners[0], corners[2], corners[1]]
        });
    }
    Some(triangles)
}

/// Orders each outline so that what is filled lies on its left.
pub(crate) fn filled_on_left(outlines: &[Vec<Flat>]) -> Vec<Vec<Flat>> {
    outlines
        .iter()
        .map(|outline| {
            let (p, q) = (outline[0], outline[1]);
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let step = length([dx, dy]).max(1e-12);
            let reach = (step * 1e-3).min(1e-4);
            let left = [
                (p[0] + q[0]) / 2.0 - dy / step * reach,
                (p[1] + q[1]) / 2.0 + dx / step * reach,
            ];
            if inside(outlines, left) {
                outline.clone()
            } else {
                outline.iter().rev().copied().collect()
            }
        })
        .collect()
}

/// Points and the triangles between them.
pub(crate) type Solid = (Vec<[f64; 3]>, Vec<[u32; 3]>);

/// A closed solid: the outlines filled, from `bottom` up to `top`. Points
/// are in the outlines' plane, with height as the third number.
pub(crate) fn outline_solid(outlines: &[Vec<Flat>], bottom: f64, top: f64) -> Option<Solid> {
    let outlines = filled_on_left(outlines);
    let caps = fill(&outlines)?;
    let count = outlines.iter().map(Vec::len).sum::<usize>() as u32;
    let mut points: Vec<[f64; 3]> = Vec::with_capacity(2 * count as usize);
    for z in [bottom, top] {
        points.extend(outlines.iter().flatten().map(|&[x, y]| [x, y, z]));
    }
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    for &[a, b, c] in &caps {
        triangles.push([a + count, b + count, c + count]);
        triangles.push([a, c, b]);
    }
    let mut first = 0_u32;
    for outline in &outlines {
        let n = outline.len() as u32;
        for k in 0..n {
            let (a, b) = (first + k, first + (k + 1) % n);
            // What is filled is on the left, so the wall faces right.
            triangles.push([a, b, b + count]);
            triangles.push([a, b + count, a + count]);
        }
        first += n;
    }
    Some((points, triangles))
}

/// A font file, shared. Two fonts are the same if they are the same file in
/// memory, so comparing and printing changes stays quick.
#[derive(Clone)]
pub struct FontData {
    pub name: String,
    pub bytes: std::sync::Arc<[u8]>,
}

impl PartialEq for FontData {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.bytes, &other.bytes)
    }
}

impl std::fmt::Debug for FontData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FontData({})", self.name)
    }
}

/// Text to add to a flat face of a part.
#[derive(Clone, Debug, PartialEq)]
pub struct TextEdit {
    /// The position in [`crate::Model::parts`] of the part with the face.
    pub part: usize,
    /// Where the middle of the text goes, on the face, and the way the face
    /// faces, in the model.
    pub place: crate::cut::Plane,
    pub text: String,
    pub font: FontData,
    /// How tall capital letters are, in millimetres.
    pub height: f64,
    /// How far raised text stands up, or how deep engraved text goes.
    pub depth: f64,
    /// Turned anticlockwise on the face, seen from outside it, in degrees.
    pub turn: f64,
    /// Raised text is a new part; otherwise the text is engraved.
    pub raised: bool,
    /// The filament of raised text. `None` takes the part's.
    pub filament: Option<crate::paint::FilamentNumber>,
}

/// Raised text goes this far into the face, in millimetres, so that the
/// slicer joins it to the part without a seam.
pub const SINK: f64 = 0.2;

type Point = [f64; 3];

impl TextEdit {
    /// Across and up on the face, in the model, after turning. Up is the way
    /// up the model, or towards the back on a face that lies flat.
    fn axes(&self) -> (Point, Point, Point) {
        face_axes(self.place.normal, self.turn)
    }

    /// Where a spot of the text, with a height above the face, is in the model.
    fn place(&self, [x, y]: Flat, z: f64) -> Point {
        let (right, up, out) = self.axes();
        std::array::from_fn(|k| self.place.point[k] + right[k] * x + up[k] * y + out[k] * z)
    }

    /// The outlines of the letters on the face, in the model.
    pub fn outlines_on_face(&self) -> Result<Vec<Vec<Point>>, TextError> {
        let outlines = letter_outlines(&self.font.bytes, &self.text, self.height)?;
        Ok(outlines
            .iter()
            .map(|outline| outline.iter().map(|&spot| self.place(spot, 0.0)).collect())
            .collect())
    }
}

/// Across, up and out on a face that faces `normal`, turned anticlockwise
/// by `turn` degrees seen from outside. Up is the way up the model, or
/// towards the back on a face that lies flat.
pub(crate) fn face_axes(normal: Point, turn: f64) -> (Point, Point, Point) {
    let out = unit(normal);
    let towards = if out[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let along = dot(towards, out);
    let up = unit(std::array::from_fn(|k| towards[k] - along * out[k]));
    let right = cross(up, out);
    let (sin, cos) = turn.to_radians().sin_cos();
    let turned_right = std::array::from_fn(|k| cos * right[k] + sin * up[k]);
    let turned_up = std::array::from_fn(|k| -sin * right[k] + cos * up[k]);
    (turned_right, turned_up, out)
}

/// Adds raised or engraved text to a model.
pub fn add_text(model: &crate::Model, edit: &TextEdit) -> Result<crate::Model, crate::EditError> {
    use crate::EditError;
    let part = model.parts.get(edit.part).ok_or(EditError::OffFace)?;
    if !(edit.height > 0.0 && edit.depth > 0.0) {
        return Err(EditError::NotAboveZero);
    }
    let flat =
        letter_outlines(&edit.font.bytes, &edit.text, edit.height).map_err(EditError::Text)?;
    let on_face: Vec<Vec<Point>> = flat
        .iter()
        .map(|outline| outline.iter().map(|&spot| edit.place(spot, 0.0)).collect())
        .collect();
    let plane = crate::cut::Plane {
        point: edit.place.point,
        normal: unit(edit.place.normal),
    };
    let mut new = model.clone();
    if edit.raised {
        let spots: Vec<Point> = on_face.iter().flatten().copied().collect();
        if !crate::connect::spots_on_face(part, plane, &spots) {
            return Err(EditError::OffFace);
        }
        let (points, triangles) = outline_solid(&flat, -SINK, edit.depth)
            .ok_or(EditError::Text(TextError::Overlapping))?;
        let points: Vec<[f32; 3]> = points
            .into_iter()
            .map(|[x, y, z]| edit.place([x, y], z).map(|v| v as f32))
            .collect();
        new.parts.push(crate::Part {
            name: text_name(&edit.text),
            mesh: std::sync::Arc::new(crate::Mesh::new(points, triangles)),
            placement: crate::Placement::IDENTITY,
            group: part.group,
            filament: edit.filament.or(part.filament),
            paint: None,
        });
    } else {
        use crate::connect::ConnectError;
        new.parts[edit.part] = crate::connect::cut_pockets(
            part, plane, &on_face, edit.depth, false,
        )
        .map_err(|error| match error {
            ConnectError::NoFace => EditError::OffFace,
            ConnectError::NearEdge => EditError::TextNearEdge,
            ConnectError::BreaksThrough => EditError::TextBreaksThrough,
            ConnectError::Overlap => EditError::Text(TextError::Overlapping),
            ConnectError::NoFarFace => EditError::TextBreaksThrough,
        })?;
    }
    Ok(new)
}

/// The name of a part of raised text: the text, cut short.
fn text_name(text: &str) -> String {
    let words: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = words.chars().take(24).collect();
    if short.len() < words.len() {
        format!("Text “{short}…”")
    } else {
        format!("Text “{short}”")
    }
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: Point) -> Point {
    let size = dot(a, a).sqrt();
    if size > 0.0 { a.map(|v| v / size) } else { a }
}
