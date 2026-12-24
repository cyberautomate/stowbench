//! Opens STL files the way the app does, and checks what a person would see.

use std::fs;
use std::path::PathBuf;

use stowbench_engine::{Model, OpenError, open_file};

type Triangle = [[f32; 3]; 3];

/// A box with one corner at `at`, as 12 separate triangles.
fn box_triangles(at: [f32; 3], size: [f32; 3]) -> Vec<Triangle> {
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

fn binary(header: &str, triangles: &[Triangle]) -> Vec<u8> {
    let mut bytes = header.as_bytes().to_vec();
    bytes.resize(80, b' ');
    bytes.extend((triangles.len() as u32).to_le_bytes());
    for triangle in triangles {
        bytes.extend([0; 12]);
        bytes.extend(triangle.as_flattened().iter().flat_map(|c| c.to_le_bytes()));
        bytes.extend([0; 2]);
    }
    bytes
}

fn text(triangles: &[Triangle]) -> String {
    let mut out = String::from("solid test\n");
    for triangle in triangles {
        out += "  facet normal 0 0 0\n    outer loop\n";
        for [x, y, z] in triangle {
            out += &format!("      vertex {x} {y} {z}\n");
        }
        out += "    endloop\n  endfacet\n";
    }
    out + "endsolid test\n"
}

/// Writes a file, opens it, and removes it again.
fn open_as(name: &str, bytes: impl AsRef<[u8]>) -> Result<Model, OpenError> {
    let folder = folder();
    let path = folder.join(name);
    fs::write(&path, bytes).unwrap();
    let result = open_file(&path);
    fs::remove_dir_all(folder).unwrap();
    result
}

fn folder() -> PathBuf {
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

fn assert_is_the_box(model: &Model) {
    assert_eq!(model.triangle_count(), 12);
    let bounds = model.bounds().unwrap();
    assert_eq!(bounds.size(), [20.0, 30.0, 40.0]);
    assert_eq!(bounds.center(), [5.0, 15.0, 20.0]);
    // Corners shared by several triangles are stored once.
    assert_eq!(model.parts[0].mesh.points().len(), 8);
}

fn the_box() -> Vec<Triangle> {
    box_triangles([-5.0, 0.0, 0.0], [20.0, 30.0, 40.0])
}

#[test]
fn opens_a_binary_file() {
    let model = open_as("bracket.stl", binary("made by a test", &the_box())).unwrap();
    assert_is_the_box(&model);
    assert_eq!(model.parts[0].name, "bracket");
}

#[test]
fn opens_a_text_file() {
    assert_is_the_box(&open_as("box.stl", text(&the_box())).unwrap());
}

#[test]
fn text_and_binary_give_the_same_model() {
    let triangles = the_box();
    assert_eq!(
        open_as("box.stl", text(&triangles)).unwrap(),
        open_as("box.stl", binary("", &triangles)).unwrap()
    );
}

#[test]
fn opens_a_binary_file_that_starts_with_the_word_solid() {
    let model = open_as("box.stl", binary("solid from a CAD program", &the_box())).unwrap();
    assert_is_the_box(&model);
}

#[test]
fn opens_a_binary_file_with_extra_bytes_at_the_end() {
    let mut bytes = binary("", &the_box());
    bytes.extend([0; 7]);
    assert_is_the_box(&open_as("box.stl", bytes).unwrap());
}

#[test]
fn opens_text_with_capitals_windows_line_endings_and_a_byte_order_mark() {
    let text = text(&the_box()).to_uppercase().replace('\n', "\r\n");
    assert_is_the_box(&open_as("BOX.STL", format!("\u{feff}{text}")).unwrap());
}

#[test]
fn opens_text_with_a_name_that_is_not_unicode() {
    let mut bytes = b"solid caf\xe9\n".to_vec();
    bytes.extend(
        text(&the_box())
            .lines()
            .skip(1)
            .flat_map(|l| [l, "\n"])
            .collect::<String>()
            .bytes(),
    );
    assert_is_the_box(&open_as("box.stl", bytes).unwrap());
}

#[test]
fn opens_text_with_more_than_one_solid() {
    let two = text(&the_box()) + &text(&box_triangles([100.0, 0.0, 0.0], [1.0; 3]));
    assert_eq!(open_as("two.stl", two).unwrap().triangle_count(), 24);
}

#[test]
fn zero_and_minus_zero_are_the_same_place() {
    let triangles = [
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        [[-0.0, 0.0, -0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
    ];
    let model = open_as("fold.stl", binary("", &triangles)).unwrap();
    assert_eq!(model.parts[0].mesh.points().len(), 4);
}

#[test]
fn explains_an_empty_file() {
    assert!(matches!(open_as("a.stl", ""), Err(OpenError::Empty)));
}

#[test]
fn explains_a_file_with_no_triangles() {
    for bytes in [binary("", &[]), text(&[]).into_bytes()] {
        assert!(matches!(
            open_as("a.stl", bytes),
            Err(OpenError::NoTriangles)
        ));
    }
}

#[test]
fn explains_a_binary_file_that_was_cut_short() {
    let bytes = binary("", &the_box());
    let result = open_as("a.stl", &bytes[..bytes.len() - 60]);
    assert!(matches!(
        result,
        Err(OpenError::CutShort {
            expected: 12,
            found: 10
        })
    ));
}

#[test]
fn explains_a_text_file_that_was_cut_short() {
    let text = text(&the_box());
    let whole_facets = text.replace("endsolid test\n", "");
    let mid_facet = &text[..text.rfind("    endloop").unwrap()];
    for cut in [&whole_facets, mid_facet] {
        assert!(matches!(open_as("a.stl", cut), Err(OpenError::Unfinished)));
    }
}

#[test]
fn says_which_line_of_a_text_file_is_wrong() {
    let text = text(&the_box()).replacen("vertex", "vertex oops", 1);
    assert!(matches!(
        open_as("a.stl", text),
        Err(OpenError::BadLine { line: 4 })
    ));
}

#[test]
fn explains_a_facet_without_three_corners() {
    let text = "solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nendloop\nendfacet\nendsolid a\n";
    assert!(matches!(
        open_as("a.stl", text),
        Err(OpenError::BadLine { line: 7 })
    ));
}

#[test]
fn explains_positions_that_are_not_numbers() {
    let mut triangles = the_box();
    triangles[2][1][0] = f32::NAN;
    triangles[5][0][2] = f32::INFINITY;
    for bytes in [binary("", &triangles), text(&triangles).into_bytes()] {
        assert!(matches!(
            open_as("a.stl", bytes),
            Err(OpenError::BadPosition { triangle: 3 })
        ));
    }
}

#[test]
fn explains_a_file_that_is_not_an_stl() {
    let picture: Vec<u8> = b"\x89PNG\r\n\x1a\n"
        .iter()
        .copied()
        .chain((0..2000).map(|i| (i * 7 % 251) as u8))
        .collect();
    for bytes in [
        b"hello".to_vec(),
        "words ".repeat(100).into_bytes(),
        picture,
    ] {
        assert!(matches!(open_as("a.stl", bytes), Err(OpenError::NotStl)));
    }
}

#[test]
fn explains_other_types_and_missing_files() {
    assert!(matches!(
        open_as("a.step", "x"),
        Err(OpenError::UnsupportedType)
    ));
    let missing = open_file(&std::env::temp_dir().join("stowbench-not-here.stl"));
    assert!(matches!(missing, Err(OpenError::Unreadable(_))));
}

/// Damaged files must never crash the app, whatever the damage.
#[test]
fn survives_random_damage() {
    let originals = [binary("solid", &the_box()), text(&the_box()).into_bytes()];
    let mut random = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |limit: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % limit as u64) as usize
    };
    let folder = folder();
    let path = folder.join("damaged.stl");
    for round in 0..2000 {
        let mut bytes = originals[round % 2].clone();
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
