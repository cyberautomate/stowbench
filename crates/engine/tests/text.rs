//! Text: letter outlines from a font, raised text as a new part, and text
//! engraved into a flat face.

mod common;

use std::sync::Arc;

use common::{box_triangles, corners, model};
use stowbench_engine::{
    Command, EditError, FontData, History, MeshCheck, Model, Plane, ProblemKind, SINK, TextEdit,
    TextError, add_text, letter_outlines,
};

const INTER: &[u8] = include_bytes!("../../app/fonts/Inter-Regular.ttf");

fn inter() -> FontData {
    FontData {
        name: String::from("Inter"),
        bytes: Arc::from(INTER),
    }
}

/// A box 80 by 40 by 10 mm, and text on the middle of its top.
fn block_and_text(text: &str, raised: bool) -> (Model, TextEdit) {
    let block = model(&box_triangles([0.0; 3], [80.0, 40.0, 10.0]));
    let edit = TextEdit {
        part: 0,
        place: Plane {
            point: [40.0, 20.0, 10.0],
            normal: [0.0, 0.0, 1.0],
        },
        text: String::from(text),
        font: inter(),
        height: 10.0,
        depth: 1.0,
        turn: 0.0,
        raised,
        filament: None,
    };
    (block, edit)
}

fn volume(model: &Model, part: usize) -> f64 {
    corners(&model.parts[part].mesh)
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

fn check(model: &Model) {
    for (index, part) in model.parts.iter().enumerate() {
        let check = MeshCheck::of(&part.mesh).unwrap();
        let serious: Vec<_> = check
            .problems
            .iter()
            .filter(|found| !matches!(found.kind, ProblemKind::EmptyFace | ProblemKind::LoosePiece))
            .map(|found| (found.kind, found.count))
            .collect();
        assert_eq!(serious, [], "part {index} {}", part.name);
        assert!(volume(model, index) > 0.0, "part {index}");
    }
}

fn size(outlines: &[Vec<[f64; 2]>]) -> [f64; 2] {
    let points = outlines.iter().flatten();
    let low = points
        .clone()
        .fold([f64::MAX; 2], |l, p| [l[0].min(p[0]), l[1].min(p[1])]);
    let high = points.fold([f64::MIN; 2], |h, p| [h[0].max(p[0]), h[1].max(p[1])]);
    [high[0] - low[0], high[1] - low[1]]
}

#[test]
fn letters_have_their_holes_and_capitals_are_as_tall_as_asked() {
    let outlines = letter_outlines(INTER, "AO", 10.0).unwrap();
    // A and O each have an outside and an inside.
    assert_eq!(outlines.len(), 4);
    let [width, height] = size(&outlines);
    assert!((9.8..10.6).contains(&height), "{height}");
    assert!(width > 12.0 && width < 20.0, "{width}");
    // Centered on zero.
    let centered = letter_outlines(INTER, "H", 10.0).unwrap();
    let xs: Vec<f64> = centered.iter().flatten().map(|p| p[0]).collect();
    let (low, high) = xs
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), &x| (l.min(x), h.max(x)));
    assert!((low + high).abs() < 1e-6);
}

#[test]
fn two_lines_are_stacked() {
    let one = size(&letter_outlines(INTER, "H", 10.0).unwrap());
    let two = size(&letter_outlines(INTER, "H\nH", 10.0).unwrap());
    assert!(two[1] > 2.0 * one[1]);
    assert!((two[0] - one[0]).abs() < 1e-6);
}

#[test]
fn nothing_to_draw_or_not_a_font_is_refused() {
    assert_eq!(
        letter_outlines(INTER, "   ", 10.0),
        Err(TextError::NoLetters)
    );
    assert_eq!(
        letter_outlines(b"not a font", "A", 10.0),
        Err(TextError::NotAFont)
    );
}

#[test]
fn raised_text_is_a_closed_part_standing_on_the_face() {
    let (block, edit) = block_and_text("Hello 80", true);
    let new = add_text(&block, &edit).unwrap();
    assert_eq!(new.parts.len(), 2);
    check(&new);
    let text = &new.parts[1];
    assert_eq!(text.group, new.parts[0].group);
    assert!(text.name.contains("Hello"));
    let (low, high) = text
        .mesh
        .points()
        .iter()
        .fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[2]), h.max(p[2])));
    assert!((f64::from(low) - (10.0 - SINK)).abs() < 1e-4);
    assert!((f64::from(high) - 11.0).abs() < 1e-4);
    // The block is as it was.
    assert_eq!(new.parts[0], block.parts[0]);
}

#[test]
fn engraved_text_takes_out_what_raised_text_adds() {
    let (block, raised) = block_and_text("Bob 08", true);
    let with_raised = add_text(&block, &raised).unwrap();
    let engraved = TextEdit {
        raised: false,
        ..raised.clone()
    };
    let with_engraved = add_text(&block, &engraved).unwrap();
    assert_eq!(with_engraved.parts.len(), 1);
    check(&with_engraved);
    // Raised text is 1.2 mm of letters; the engraving 1 mm.
    let letters = volume(&with_raised, 1) / (1.0 + SINK);
    let taken = volume(&block, 0) - volume(&with_engraved, 0);
    assert!(
        (taken - letters).abs() < 1e-3 * letters,
        "{taken} taken, letters {letters}"
    );
}

#[test]
fn text_too_big_for_the_face_is_refused() {
    let (block, mut edit) = block_and_text("Far too long", true);
    edit.height = 30.0;
    assert_eq!(add_text(&block, &edit), Err(EditError::OffFace));
    edit.raised = false;
    assert_eq!(add_text(&block, &edit), Err(EditError::TextNearEdge));
}

#[test]
fn engraving_deeper_than_the_part_is_refused() {
    let (block, mut edit) = block_and_text("Hi", false);
    edit.depth = 12.0;
    assert_eq!(add_text(&block, &edit), Err(EditError::TextBreaksThrough));
}

#[test]
fn turned_text_is_turned_on_the_face() {
    let (block, mut edit) = block_and_text("HI", true);
    edit.height = 8.0;
    let flat = add_text(&block, &edit).unwrap();
    edit.turn = 90.0;
    let turned = add_text(&block, &edit).unwrap();
    let extent = |model: &Model| {
        let points = model.parts[1].mesh.points();
        let span = |axis: usize| {
            let values = points.iter().map(|p| p[axis]);
            values.clone().fold(f32::MIN, f32::max) - values.fold(f32::MAX, f32::min)
        };
        [span(0), span(1)]
    };
    let (a, b) = (extent(&flat), extent(&turned));
    assert!((a[0] - b[1]).abs() < 1e-3 && (a[1] - b[0]).abs() < 1e-3);
}

#[test]
fn text_on_a_side_reads_upright() {
    let (block, mut edit) = block_and_text("T", true);
    edit.place = Plane {
        point: [40.0, 0.0, 5.0],
        normal: [0.0, -1.0, 0.0],
    };
    edit.height = 6.0;
    let new = add_text(&block, &edit).unwrap();
    check(&new);
    // Taller than wide along Z for a T, standing out of the front.
    let points = new.parts[1].mesh.points();
    let low_y = points.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
    assert!((f64::from(low_y) + 1.0).abs() < 1e-4);
}

#[test]
fn adding_text_is_one_step_that_undo_takes_back() {
    let (block, edit) = block_and_text("Undo", false);
    let mut history = History::new(block.clone());
    history.apply(Command::Text(edit)).unwrap();
    assert_ne!(**history.model(), block);
    assert!(history.undo());
    assert_eq!(**history.model(), block);
}
