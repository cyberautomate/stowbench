//! Reads and writes STL files.
//!
//! There are two kinds. Binary files have an 80-byte header, a count, and 50
//! bytes per triangle. Text files spell everything out in words. Both store
//! each triangle by itself, with no record of which ones touch.
//!
//! The direction stored with each triangle is ignored. It is often wrong, and
//! the order of the corners already says which way the triangle faces.

use std::io::{self, Write};

use crate::model::{Mesh, Model};
use crate::open::OpenError;
use crate::progress::Progress;
use crate::save::placed_triangles;

const HEADER: usize = 80;
const START: usize = HEADER + 4;
const RECORD: usize = 50;

type Triangle = [[f32; 3]; 3];

pub(crate) fn read(bytes: &[u8], progress: &Progress) -> Result<Mesh, OpenError> {
    if bytes.is_empty() {
        return Err(OpenError::Empty);
    }

    // Many binary files start with "solid", the word that marks a text file,
    // so the length is a better guide than the first word.
    let count = binary_count(bytes);
    if count.is_some_and(|count| binary_length(count) == bytes.len() as u64) {
        return read_binary(bytes, progress);
    }
    if looks_like_text(bytes) {
        return read_text(bytes, progress);
    }
    // Neither kind fits exactly. Treat it as binary only if there is no sign
    // of it being some other kind of file.
    match count {
        Some(count) if binary_length(count) < bytes.len() as u64 && count > 0 => {
            read_binary(bytes, progress)
        }
        Some(count) if bytes.len() >= START + RECORD => {
            let found = (bytes.len() - START) / RECORD;
            // A wildly larger count means these bytes were never a count.
            if u64::from(count) > found as u64 * 1000 {
                Err(OpenError::WrongType)
            } else {
                Err(OpenError::CutShort {
                    expected: count as usize,
                    found,
                })
            }
        }
        _ => Err(OpenError::WrongType),
    }
}

fn binary_count(bytes: &[u8]) -> Option<u32> {
    let count = bytes.get(HEADER..START)?;
    Some(u32::from_le_bytes(count.try_into().ok()?))
}

fn binary_length(count: u32) -> u64 {
    START as u64 + RECORD as u64 * u64::from(count)
}

/// Expects the caller to have checked that every triangle is there.
fn read_binary(bytes: &[u8], progress: &Progress) -> Result<Mesh, OpenError> {
    let count = binary_count(bytes).ok_or(OpenError::WrongType)? as usize;
    let records = &bytes[START..START + count * RECORD];
    let number = |record: &[u8], at: usize| {
        f32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]])
    };
    // The first 12 bytes of each record are the stored direction.
    let triangles = records.chunks_exact(RECORD).map(|record| -> Triangle {
        std::array::from_fn(|corner| {
            std::array::from_fn(|axis| number(record, 12 + corner * 12 + axis * 4))
        })
    });
    Mesh::from_file(triangles, progress)
}

fn looks_like_text(bytes: &[u8]) -> bool {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    let start = start.trim_start_matches('\u{feff}').trim_start();
    start.starts_with("solid") && !bytes[..bytes.len().min(1024)].contains(&0)
}

fn read_text(bytes: &[u8], progress: &Progress) -> Result<Mesh, OpenError> {
    let mut triangles: Vec<Triangle> = Vec::new();
    let mut corners: Vec<[f32; 3]> = Vec::with_capacity(3);
    let mut in_facet = false;
    let mut in_solid = false;

    let reading = progress.part(0.0, 0.7);
    let mut done = 0;
    for (index, line) in bytes.split(|&byte| byte == b'\n').enumerate() {
        done += line.len() + 1;
        if index.is_multiple_of(1 << 14) {
            reading.at(done, bytes.len())?;
        }
        let bad_line = || OpenError::BadLine { line: index + 1 };
        // Names can be in any encoding, but the words that matter are ASCII.
        let line = String::from_utf8_lossy(line);
        let mut words = line.trim_start_matches('\u{feff}').split_ascii_whitespace();
        let Some(first) = words.next() else { continue };

        match first.to_ascii_lowercase().as_str() {
            "solid" if !in_facet => in_solid = true,
            "endsolid" if !in_facet => in_solid = false,
            "facet" if in_solid && !in_facet => {
                in_facet = true;
                corners.clear();
            }
            "outer" | "endloop" if in_facet => {}
            "vertex" if in_facet && corners.len() < 3 => {
                let mut corner = [0.0; 3];
                for value in &mut corner {
                    *value = words
                        .next()
                        .and_then(|word| word.parse().ok())
                        .ok_or_else(bad_line)?;
                }
                corners.push(corner);
            }
            "endfacet" if in_facet => {
                let triangle = corners.as_slice().try_into().map_err(|_| bad_line())?;
                triangles.push(triangle);
                in_facet = false;
            }
            _ => return Err(bad_line()),
        }
    }

    if in_facet || in_solid {
        return Err(OpenError::Unfinished);
    }
    Mesh::from_file(triangles.into_iter(), &progress.part(0.7, 1.0))
}

/// Writes a binary file with every part where it sits in the model.
pub(crate) fn write(model: &Model, file: &mut dyn Write) -> io::Result<()> {
    let count = u32::try_from(model.triangle_count())
        .map_err(|_| io::Error::other("too many triangles for an STL file"))?;
    // This must not begin with "solid", which marks a text file.
    let mut header = [b' '; HEADER];
    let words = b"Saved by StowBench. Sizes are in millimetres.";
    header[..words.len()].copy_from_slice(words);
    file.write_all(&header)?;
    file.write_all(&count.to_le_bytes())?;
    for corners in placed_triangles(model) {
        let mut record = [0; RECORD];
        let values = std::iter::once(direction(corners)).chain(corners).flatten();
        for (place, value) in record.chunks_exact_mut(4).zip(values) {
            place.copy_from_slice(&value.to_le_bytes());
        }
        file.write_all(&record)?;
    }
    Ok(())
}

/// The direction a triangle faces, or zero if it has no area.
fn direction([a, b, c]: Triangle) -> [f32; 3] {
    let from_a = |p: [f32; 3]| [0, 1, 2].map(|axis| f64::from(p[axis]) - f64::from(a[axis]));
    let (u, v) = (from_a(b), from_a(c));
    let cross = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let length = cross.iter().map(|value| value * value).sum::<f64>().sqrt();
    if length > 0.0 && length.is_finite() {
        cross.map(|value| (value / length) as f32)
    } else {
        [0.0; 3]
    }
}
