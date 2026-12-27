//! Cuts large models into pieces that fit a printer, and checks the pieces,
//! their numbers and their connectors.

mod common;

use common::{box_triangles, model};
use stowbench_engine::{
    Command, FitCut, MeshCheck, Model, Peg, ProblemKind, fit_model, fits_in, pieces, suggest_cuts,
    too_big,
};

/// A printer with 256 mm each way, such as a Bambu Lab A1.
const A1: [f64; 3] = [256.0; 3];

fn block(size: [f32; 3]) -> Model {
    let mut model = model(&box_triangles([0.0; 3], size));
    model.parts[0].name = "block".to_owned();
    model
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
    }
}

#[test]
fn a_model_that_fits_needs_no_cuts() {
    assert_eq!(
        suggest_cuts(&block([200.0, 100.0, 50.0]), &[0], A1, 5.0),
        Some(vec![])
    );
}

#[test]
fn a_model_that_fits_when_turned_needs_no_cuts() {
    // 240 mm is too deep for a Prusa MK4S front to back, but not across.
    let mk4s = [250.0, 210.0, 220.0];
    assert!(fits_in([200.0, 240.0, 100.0], [245.0, 205.0, 215.0]));
    assert_eq!(
        suggest_cuts(&block([200.0, 240.0, 100.0]), &[0], mk4s, 5.0),
        Some(vec![])
    );
}

#[test]
fn the_margin_can_leave_no_space() {
    assert_eq!(
        suggest_cuts(&block([10.0; 3]), &[0], [4.0, 100.0, 100.0], 5.0),
        None
    );
}

#[test]
fn a_long_model_is_cut_into_even_pieces_that_fit() {
    let model = block([600.0, 100.0, 50.0]);
    let cuts = suggest_cuts(&model, &[0], A1, 5.0).unwrap();
    assert_eq!(
        cuts,
        [FitCut { axis: 0, at: 200.0 }, FitCut { axis: 0, at: 400.0 }]
    );
    let found = pieces(&model, &cuts, &[0], A1, 5.0);
    assert_eq!(found.len(), 3);
    assert!(found.iter().all(|piece| piece.fits));
    let size = found[0].size();
    assert!((size[0] - 200.0).abs() < 1e-6 && (size[1] - 100.0).abs() < 1e-6);
}

#[test]
fn a_large_model_is_cut_along_more_than_one_axis() {
    let model = block([400.0, 400.0, 100.0]);
    let cuts = suggest_cuts(&model, &[0], A1, 5.0).unwrap();
    assert_eq!(cuts.len(), 2);
    assert_eq!(pieces(&model, &cuts, &[0], A1, 5.0).len(), 4);
}

#[test]
fn a_moved_cut_can_leave_a_piece_too_big() {
    let model = block([400.0, 100.0, 50.0]);
    let moved = [FitCut { axis: 0, at: 100.0 }];
    let found = pieces(&model, &moved, &[0], A1, 5.0);
    assert_eq!(found.iter().filter(|piece| !piece.fits).count(), 1);
    // The piece sizes come from the model, not the box between cuts.
    let tilted = block([400.0, 100.0, 50.0]);
    let found = pieces(&tilted, &[FitCut { axis: 1, at: 30.0 }], &[0], A1, 5.0);
    assert_eq!(found.len(), 2);
    assert!((found[0].size()[1] - 30.0).abs() < 1e-6);
}

#[test]
fn pieces_get_numbers_and_connectors_and_stay_closed() {
    let model = block([400.0, 60.0, 40.0]);
    let cuts = suggest_cuts(&model, &[0], A1, 5.0).unwrap();
    let peg = Peg::default();
    let (cut, report) = fit_model(&model, &cuts, &[0], true, Some(&peg)).unwrap();
    assert_eq!(report.numbered, 1);
    assert_eq!(report.connected, 1);
    assert_eq!(report.too_small_for_number + report.no_room_for_peg, 0);
    check(&cut);
    let names: Vec<&str> = cut.parts.iter().map(|part| part.name.as_str()).collect();
    assert_eq!(names[..2], ["block piece 1", "block piece 2"]);
    assert!(names[2..].iter().all(|name| name.starts_with("Peg ")));
    assert!(names.len() >= 3);
    // The number takes some of each face away: the 1 and its dot.
    let plain = fit_model(&model, &cuts, &[0], false, Some(&peg)).unwrap().0;
    for part in 0..2 {
        assert!(cut.parts[part].mesh.triangles().len() > plain.parts[part].mesh.triangles().len());
    }
    // The same step can be undone as one.
    let command = Command::Fit {
        cuts,
        parts: vec![0],
        numbers: true,
        peg: Some(peg),
    };
    assert_eq!(command.run(&model).unwrap().parts.len(), cut.parts.len());
    // Each piece is a group of its own, so nothing is too big any more.
    assert_ne!(cut.parts[0].group, cut.parts[1].group);
    assert_eq!(too_big(&model, A1, 5.0), [0]);
    assert_eq!(too_big(&cut, A1, 5.0), Vec::<usize>::new());
    let all: Vec<usize> = (0..cut.parts.len()).collect();
    assert!(
        pieces(&cut, &[], &all, A1, 5.0)
            .iter()
            .all(|piece| piece.fits)
    );
}

#[test]
fn numbers_of_two_digits_fit_and_a_small_face_gets_none() {
    let model = block([2700.0, 60.0, 60.0]);
    let cuts = suggest_cuts(&model, &[0], A1, 5.0).unwrap();
    assert_eq!(cuts.len(), 10);
    let (cut, report) = fit_model(&model, &cuts, &[0], true, None).unwrap();
    assert_eq!(report.numbered, 10);
    check(&cut);
    let thin = block([400.0, 5.0, 5.0]);
    let cuts = suggest_cuts(&thin, &[0], A1, 5.0).unwrap();
    let (_, report) = fit_model(&thin, &cuts, &[0], true, None).unwrap();
    assert_eq!((report.numbered, report.too_small_for_number), (0, 1));
}

#[test]
fn a_model_of_several_parts_is_cut_and_saved_with_its_parts_in_order() {
    // Two parts in one group: a long one that needs cutting, and a short one
    // that the cut misses.
    let mut model = model(&box_triangles([0.0; 3], [400.0, 40.0, 40.0]));
    let short = model.parts[0].clone();
    let mut short = short;
    short.mesh = model_part_mesh(&box_triangles([300.0, 50.0, 0.0], [80.0, 40.0, 40.0]));
    model.parts.push(short);
    let parts = too_big(&model, A1, 5.0);
    assert_eq!(parts, [0, 1]);
    let cuts = suggest_cuts(&model, &parts, A1, 5.0).unwrap();
    let (cut, _) = fit_model(&model, &cuts, &parts, true, Some(&Peg::default())).unwrap();
    let groups: Vec<usize> = cut.parts.iter().map(|part| part.group).collect();
    let mut sorted = groups.clone();
    sorted.sort_unstable();
    assert_eq!(groups, sorted);
    let folder = std::env::temp_dir().join(format!("stowbench-fit-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("cut.3mf");
    stowbench_engine::save_copy(&cut, &path, stowbench_engine::Format::ThreeMf(None), true)
        .unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}

fn model_part_mesh(triangles: &[[[f32; 3]; 3]]) -> std::sync::Arc<stowbench_engine::Mesh> {
    std::sync::Arc::clone(&model(triangles).parts[0].mesh)
}
