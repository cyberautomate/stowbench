//! Shared by the tests that open files.

// Each test file uses only some of these.
#![allow(dead_code)]

pub mod package;

use std::fs;
use std::path::{Path, PathBuf};

use stowbench_engine::{OpenError, Opened, open_file};

pub type Triangle = [[f32; 3]; 3];

/// A box with one corner at `at`, as 12 separate triangles.
pub fn box_triangles(at: [f32; 3], size: [f32; 3]) -> Vec<Triangle> {
    let corner = |bits: usize| {
        std::array::from_fn(|axis| at[axis] + size[axis] * ((bits >> axis) & 1) as f32)
    };
    // Corners of each side, in order around it, seen from outside.
    [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ]
    .into_iter()
    .flat_map(|[a, b, c, d]| [[a, b, c], [a, c, d]])
    .map(|triangle| triangle.map(corner))
    .collect()
}

/// Writes a file, opens it, and removes it again.
pub fn open_as(name: &str, bytes: impl AsRef<[u8]>) -> Result<Opened, OpenError> {
    let folder = folder();
    let path = folder.join(name);
    fs::write(&path, bytes).unwrap();
    let result = open_file(&path);
    fs::remove_dir_all(folder).unwrap();
    result
}

pub fn folder() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let folder = std::env::temp_dir().join(format!(
        "stowbench-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// Damages files at random, and checks that opening them never crashes and
/// always gives an explanation.
pub fn survives_random_damage(name: &str, originals: &[Vec<u8>], rounds: usize) {
    let mut random = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |limit: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % limit as u64) as usize
    };
    let folder = folder();
    let path = folder.join(name);
    for round in 0..rounds {
        let mut bytes = originals[round % originals.len()].clone();
        for _ in 0..=next(4) {
            let at = next(bytes.len());
            bytes[at] = next(256) as u8;
        }
        bytes.truncate(next(bytes.len() * 2).max(1));
        fs::write(&path, bytes).unwrap();
        if let Err(error) = open_file(&path) {
            assert!(!error.to_string().is_empty());
        }
    }
    fs::remove_dir_all(folder).unwrap();
}

/// A file in `tests/files`.
pub fn sample_path(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
    folder.join(name)
}
