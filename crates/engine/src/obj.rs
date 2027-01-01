//! Reads and writes OBJ files.
//!
//! An OBJ is a text file. Lines that start with `v` list corners, and lines
//! that start with `f` list faces by the numbers of their corners. A face can
//! have more than three corners. Lines that start with `o` begin a new part.
//! Everything else, such as colors and curves, is skipped.

use std::borrow::Cow;
use std::io::{self, Write};
use std::sync::Arc;

use crate::model::{Mesh, Model, Part, Placement};
use crate::open::OpenError;
use crate::progress::Progress;
use crate::save::plain_name;

struct Shape {
    name: String,
    /// Each triangle as three positions in the list of corners.
    triangles: Vec<[u32; 3]>,
}

pub(crate) fn read(bytes: &[u8], progress: &Progress) -> Result<Model, OpenError> {
    if bytes.is_empty() {
        return Err(OpenError::Empty);
    }
    if bytes[..bytes.len().min(1024)].contains(&0) {
        return Err(OpenError::WrongType);
    }

    let mut corners: Vec<[f32; 3]> = Vec::new();
    let mut shapes = vec![Shape {
        name: String::new(),
        triangles: Vec::new(),
    }];
    let mut face: Vec<u32> = Vec::new();

    let reading = progress.part(0.0, 0.7);
    let mut done = 0;
    for (number, line) in Lines::new(bytes) {
        done += line.len() + 1;
        if number.is_multiple_of(1 << 14) {
            reading.at(done, bytes.len())?;
        }
        let bad_line = || OpenError::BadLine { line: number };
        let line = String::from_utf8_lossy(&line);
        let whole_line = &line;
        let line = line.split('#').next().unwrap_or_default();
        let mut words = line.trim_start_matches('\u{feff}').split_ascii_whitespace();
        match words.next() {
            Some("v") => {
                let mut corner = [0.0; 3];
                for value in &mut corner {
                    *value = words
                        .next()
                        .and_then(|word| word.parse().ok())
                        .ok_or_else(bad_line)?;
                }
                corners.push(corner);
            }
            Some("f") => {
                face.clear();
                for word in words {
                    // A corner can be written 7, 7/1, 7/1/3 or 7//3. Only the
                    // first number is about the shape.
                    let index = word
                        .split('/')
                        .next()
                        .and_then(|index| index.parse::<i64>().ok())
                        .ok_or_else(bad_line)?;
                    // Numbers start at 1. Negative ones count back from the end.
                    let index = match index {
                        1.. => index - 1,
                        0 => return Err(bad_line()),
                        _ => corners.len() as i64 + index,
                    };
                    if index < 0 || index >= corners.len() as i64 {
                        return Err(bad_line());
                    }
                    face.push(u32::try_from(index).map_err(|_| OpenError::TooLarge)?);
                }
                if face.len() < 3 {
                    return Err(bad_line());
                }
                if let Some(shape) = shapes.last_mut() {
                    divide(&face, &corners, &mut shape.triangles);
                }
            }
            Some("o") => shapes.push(Shape {
                // A name can have a # in it.
                name: whole_line.trim()[1..].trim().to_owned(),
                triangles: Vec::new(),
            }),
            _ => {}
        }
    }

    if corners.is_empty() && shapes.len() == 1 {
        // Nothing in it was recognised.
        return Err(OpenError::WrongType);
    }
    let parts = shapes
        .into_iter()
        .filter(|shape| !shape.triangles.is_empty())
        .map(|shape| {
            let triangles = shape
                .triangles
                .iter()
                .map(|triangle| triangle.map(|index| corners[index as usize]));
            Ok(Part {
                group: 0,
                filament: None,
                paint: None,
                mesh: Arc::new(Mesh::from_file(triangles, &progress.part(0.7, 1.0))?),
                name: shape.name,
                placement: Placement::IDENTITY,
            })
        })
        .collect::<Result<_, OpenError>>()?;
    Ok(Model {
        parts,
        palette: Vec::new(),
        groups: vec![None],
        slicer: None,
        printer: None,
        plates: None,
    })
}

/// The lines of a file with their numbers. A line that ends in a backslash
/// carries on in the next one.
struct Lines<'a> {
    rest: Option<&'a [u8]>,
    number: usize,
}

impl<'a> Lines<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            rest: Some(bytes),
            number: 0,
        }
    }

    fn next_line(&mut self) -> Option<&'a [u8]> {
        let rest = self.rest?;
        self.number += 1;
        let line = match rest.iter().position(|&byte| byte == b'\n') {
            Some(end) => {
                self.rest = Some(&rest[end + 1..]);
                &rest[..end]
            }
            None => {
                self.rest = None;
                rest
            }
        };
        Some(line.strip_suffix(b"\r").unwrap_or(line))
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = (usize, Cow<'a, [u8]>);

    fn next(&mut self) -> Option<Self::Item> {
        let mut line = Cow::Borrowed(self.next_line()?);
        let number = self.number;
        while line.last() == Some(&b'\\') {
            let joined = line.to_mut();
            joined.pop();
            joined.push(b' ');
            match self.next_line() {
                Some(more) => joined.extend_from_slice(more),
                None => break,
            }
        }
        Some((number, line))
    }
}

/// Divides a face into triangles, by cutting off one corner at a time.
///
/// A corner can be cut off if it points outward and no other corner is inside
/// the triangle that would be removed. This handles faces with dents in them,
/// which simpler methods get wrong.
fn divide(face: &[u32], corners: &[[f32; 3]], triangles: &mut Vec<[u32; 3]>) {
    if let &[a, b, c] = face {
        triangles.push([a, b, c]);
        return;
    }
    let flat = flatten(face, corners);
    let turn = |a: usize, b: usize, c: usize| {
        let ([ax, ay], [bx, by], [cx, cy]) = (flat[a], flat[b], flat[c]);
        (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
    };

    let mut left: Vec<usize> = (0..face.len()).collect();
    // Looking for a clean corner takes too long on huge faces, which are not
    // found in real models. Those are simply divided from the first corner.
    let careful = face.len() <= 200;
    let mut start = 0;
    while left.len() > 3 {
        let count = left.len();
        let clean = (0..if careful { count } else { 0 })
            .map(|step| (start + step) % count)
            .find(|&at| {
                let [a, b, c] = [(at + count - 1) % count, at, (at + 1) % count].map(|i| left[i]);
                turn(a, b, c) > 0.0
                    && left.iter().all(|&p| {
                        [a, b, c].iter().any(|&own| flat[own] == flat[p])
                            || turn(a, b, p) < 0.0
                            || turn(b, c, p) < 0.0
                            || turn(c, a, p) < 0.0
                    })
            });
        // A face that crosses itself may have no clean corner. Take any.
        let at = clean.unwrap_or(1);
        triangles.push([(at + count - 1) % count, at, (at + 1) % count].map(|i| face[left[i]]));
        left.remove(at);
        start = if careful { at % left.len() } else { 0 };
    }
    triangles.push([face[left[0]], face[left[1]], face[left[2]]]);
}

/// Lays a face flat, so that going around it is always counterclockwise.
fn flatten(face: &[u32], corners: &[[f32; 3]]) -> Vec<[f64; 2]> {
    let first = corners[face[0] as usize].map(f64::from);
    let points: Vec<[f64; 3]> = face
        .iter()
        .map(|&index| {
            let corner = corners[index as usize].map(f64::from);
            std::array::from_fn(|axis| corner[axis] - first[axis])
        })
        .collect();
    // Which way the face points, added up over all its edges.
    let mut facing = [0.0; 3];
    for (index, a) in points.iter().enumerate() {
        let b = points[(index + 1) % points.len()];
        for (axis, sum) in facing.iter_mut().enumerate() {
            let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
            *sum += a[next] * b[last] - a[last] * b[next];
        }
    }
    // Drop the direction it points in most.
    let drop = (0..3)
        .max_by(|&a: &usize, &b: &usize| facing[a].abs().total_cmp(&facing[b].abs()))
        .unwrap_or(2);
    let (across, up) = ((drop + 1) % 3, (drop + 2) % 3);
    let flip = if facing[drop] < 0.0 { -1.0 } else { 1.0 };
    points
        .iter()
        .map(|point| [point[across] * flip, point[up]])
        .collect()
}

/// Writes every part where it sits in the model.
pub(crate) fn write(model: &Model, file: &mut dyn Write) -> io::Result<()> {
    writeln!(file, "# Saved by StowBench. Sizes are in millimetres.")?;
    // Corners are numbered through the whole file, starting at 1.
    let mut before = 1_u64;
    for part in &model.parts {
        let mut name = plain_name(&part.name);
        if name.ends_with('\\') {
            // It would join this line to the next one.
            name.pop();
            name.push('/');
        }
        writeln!(file, "o {name}")?;
        for &point in part.mesh.points() {
            let [x, y, z] = part.placement.apply(point);
            writeln!(file, "v {x} {y} {z}")?;
        }
        for triangle in part.facing_triangles() {
            let [a, b, c] = triangle.map(|index| before + u64::from(index));
            writeln!(file, "f {a} {b} {c}")?;
        }
        before += part.mesh.points().len() as u64;
    }
    Ok(())
}
