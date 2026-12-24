//! Opens OBJ files the way the app does, and checks what a person would see.

mod common;

use stowbench_engine::{Mesh, Model, Note, OpenError};

fn open(text: &str) -> Result<Model, OpenError> {
    common::open_as("thing.obj", text).map(|opened| opened.model)
}

const BOX: &str = "\
# a 20 x 30 x 40 box
mtllib colors.mtl
v 0 0 0
v 20 0 0
v 0 30 0
v 20 30 0
v 0 0 40
v 20 0 40
v 0 30 40
v 20 30 40
vn 0 0 1
usemtl red
s off
f 1 3 4 2
f 5 6 8 7
f 1 2 6 5
f 3 7 8 4
f 1 5 7 3
f 2 4 8 6
";

/// Total area, and the area when facing directions are taken into account.
fn areas(mesh: &Mesh) -> (f64, [f64; 3]) {
    let mut total = 0.0;
    let mut facing = [0.0; 3];
    for triangle in mesh.triangles() {
        let [a, b, c] = triangle.map(|i| mesh.points()[i as usize].map(f64::from));
        let u: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let v: [f64; 3] = std::array::from_fn(|i| c[i] - a[i]);
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        total += cross.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.0;
        for (axis, sum) in facing.iter_mut().enumerate() {
            *sum += cross[axis] / 2.0;
        }
    }
    (total, facing)
}

#[test]
fn opens_faces_with_four_corners() {
    let opened = common::open_as("crate.obj", BOX).unwrap();
    assert_eq!(opened.notes, [Note::NoUnit]);
    let model = opened.model;
    assert_eq!(model.triangle_count(), 12);
    assert_eq!(model.bounds().unwrap().size(), [20.0, 30.0, 40.0]);
    assert_eq!(model.parts.len(), 1);
    assert_eq!(model.parts[0].name, "crate");
    assert_eq!(model.parts[0].mesh.points().len(), 8);
    assert_eq!(areas(&model.parts[0].mesh).0, 5200.0);
}

#[test]
fn divides_faces_with_dents_correctly() {
    // Shapes drawn flat, and their areas. Each is also turned to face other
    // ways, and listed in the opposite order.
    let shapes: [(&[[i32; 2]], f64); 4] = [
        // An L
        (&[[0, 0], [4, 0], [4, 1], [1, 1], [1, 4], [0, 4]], 7.0),
        // An arrow head, where dividing from the first corner goes outside
        (&[[2, 1], [4, 0], [2, 4], [0, 0]], 6.0),
        // A comb
        (
            &[
                [0, 0],
                [5, 0],
                [5, 3],
                [4, 3],
                [4, 1],
                [3, 1],
                [3, 3],
                [2, 3],
                [2, 1],
                [1, 1],
                [1, 3],
                [0, 3],
            ],
            11.0,
        ),
        // A square with extra corners along its sides
        (&[[0, 0], [1, 0], [2, 0], [2, 2], [1, 2], [0, 2]], 4.0),
    ];
    for (shape, area) in shapes {
        for turned in 0..6 {
            let mut text = String::new();
            for [x, y] in shape {
                let corner = [*x, *y, 7];
                let [a, b, c] = [0, 1, 2].map(|axis| corner[(axis + turned) % 3]);
                text += &format!("v {a} {b} {c}\n");
            }
            let mut order: Vec<_> = (1..=shape.len()).map(|i| i.to_string()).collect();
            if turned >= 3 {
                order.reverse();
            }
            text += &format!("f {}\n", order.join(" "));

            let model = open(&text).unwrap();
            assert_eq!(model.triangle_count(), shape.len() - 2);
            let (total, facing) = areas(&model.parts[0].mesh);
            assert!((total - area).abs() < 1e-9, "{shape:?} {turned} {total}");
            // All the triangles face the same way, and it is the right way.
            let sign = if turned >= 3 { -1.0 } else { 1.0 };
            assert_eq!(facing.iter().sum::<f64>(), area * sign);
        }
    }
}

#[test]
fn understands_every_way_to_write_a_corner() {
    let corners = "v 0 0 0\nv 1 0 0 1.0\nv 0 1 0 0.5 0.5 0.5\nvt 0 0\nvn 0 0 1\n";
    for face in [
        "1 2 3",
        "1/1 2/1 3/1",
        "1//1 2//1 3//1",
        "1/1/1 2/1/1 3/1/1",
        "-3 -2 -1",
        "1 \\\n2 3",
    ] {
        let model = open(&format!("{corners}f {face}\n")).unwrap();
        assert_eq!(model.bounds().unwrap().size(), [1.0, 1.0, 0.0], "{face}");
    }
}

#[test]
fn opens_several_parts_with_names() {
    let text = "\
o left foot
v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3
g screws
f 3 2 1
o empty
o left foot
v 5 5 5\nv 6 5 5\nv 5 6 5\nf 4 5 6
";
    let model = open(text).unwrap();
    let names: Vec<_> = model.parts.iter().map(|part| part.name.as_str()).collect();
    assert_eq!(names, ["left foot", "left foot (2)"]);
    assert_eq!(model.parts[0].mesh.triangles().len(), 2);
    // Each part holds only its own corners.
    assert_eq!(model.parts[1].bounds().unwrap().min, [5.0, 5.0, 5.0]);
}

#[test]
fn explains_what_is_wrong() {
    let corners = "v 0 0 0\nv 1 0 0\nv 0 1 0\n";
    for (line, text) in [
        (2, "v 0 0 0\nv 1 oops 0\n".to_owned()),
        (4, format!("{corners}f 1 2\n")),
        (4, format!("{corners}f 1 2 4\n")),
        (4, format!("{corners}f 0 1 2\n")),
        (4, format!("{corners}f -4 1 2\n")),
        (5, format!("{corners}\r\nf 1 2 x\r\n")),
    ] {
        match open(&text) {
            Err(OpenError::BadLine { line: found }) => assert_eq!(found, line, "{text}"),
            other => panic!("{text}: {other:?}"),
        }
    }
    assert!(matches!(open(""), Err(OpenError::Empty)));
    assert!(matches!(open("just some words"), Err(OpenError::WrongType)));
    assert!(matches!(open(corners), Err(OpenError::NoTriangles)));
    let endless = "v 0 0 inf\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    assert!(matches!(open(endless), Err(OpenError::BadPosition { .. })));
}

#[test]
fn survives_random_damage() {
    let originals = [BOX.as_bytes().to_vec()];
    common::survives_random_damage("damaged.obj", &originals, 2000);
}
