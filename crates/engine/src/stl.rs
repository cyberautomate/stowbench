//! Reads STL files.
//!
//! There are two kinds. Binary files have an 80-byte header, a count, and 50
//! bytes per triangle. Text files spell everything out in words. Both store
//! each triangle by itself, with no record of which ones touch.
//!
//! The direction stored with each triangle is ignored. It is often wrong, and
//! the order of the corners already says which way the triangle faces.

use crate::model::Mesh;
use crate::open::OpenError;

const HEADER: usize = 80;
const START: usize = HEADER + 4;
const RECORD: usize = 50;

type Triangle = [[f32; 3]; 3];

pub(crate) fn read(bytes: &[u8]) -> Result<Mesh, OpenError> {
    if bytes.is_empty() {
        return Err(OpenError::Empty);
    }

    // Many binary files start with "solid", the word that marks a text file,
    // so the length is a better guide than the first word.
    let count = binary_count(bytes);
    if count.is_some_and(|count| binary_length(count) == bytes.len() as u64) {
        return read_binary(bytes);
    }
    if looks_like_text(bytes) {
        return read_text(bytes);
    }
    // Neither kind fits exactly. Treat it as binary only if there is no sign
    // of it being some other kind of file.
    match count {
        Some(count) if binary_length(count) < bytes.len() as u64 && count > 0 => read_binary(bytes),
        Some(count) if bytes.len() >= START + RECORD => {
            let found = (bytes.len() - START) / RECORD;
            // A wildly larger count means these bytes were never a count.
            if u64::from(count) > found as u64 * 1000 {
                Err(OpenError::NotStl)
            } else {
                Err(OpenError::CutShort {
                    expected: count as usize,
                    found,
                })
            }
        }
        _ => Err(OpenError::NotStl),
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
fn read_binary(bytes: &[u8]) -> Result<Mesh, OpenError> {
    let count = binary_count(bytes).ok_or(OpenError::NotStl)? as usize;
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
    build(triangles)
}

fn looks_like_text(bytes: &[u8]) -> bool {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    let start = start.trim_start_matches('\u{feff}').trim_start();
    start.starts_with("solid") && !bytes[..bytes.len().min(1024)].contains(&0)
}

fn read_text(bytes: &[u8]) -> Result<Mesh, OpenError> {
    let mut triangles: Vec<Triangle> = Vec::new();
    let mut corners: Vec<[f32; 3]> = Vec::with_capacity(3);
    let mut in_facet = false;
    let mut in_solid = false;

    for (index, line) in bytes.split(|&byte| byte == b'\n').enumerate() {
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
    build(triangles.into_iter())
}

fn build(triangles: impl ExactSizeIterator<Item = Triangle> + Clone) -> Result<Mesh, OpenError> {
    if triangles.len() == 0 {
        return Err(OpenError::NoTriangles);
    }
    if triangles.len() > (u32::MAX / 3) as usize {
        return Err(OpenError::TooLarge);
    }
    let bad = triangles
        .clone()
        .position(|triangle| !triangle.as_flattened().iter().all(|c| c.is_finite()));
    if let Some(index) = bad {
        return Err(OpenError::BadPosition {
            triangle: index + 1,
        });
    }
    Ok(Mesh::from_separate_triangles(triangles))
}
