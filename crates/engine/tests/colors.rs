//! Opens 3MF files that have colors, and checks where each color is.

mod common;

use common::package::{model, open};
use stowbench_engine::{Note, Opened, Part, open_file};

/// Two triangles that make a flat square from 0 to 8, plus attributes for each
/// triangle.
fn square(object: &str, first: &str, second: &str) -> String {
    format!(
        r#"<object {object}><mesh><vertices>
        <vertex x="0" y="0" z="0"/><vertex x="8" y="0" z="0"/><vertex x="8" y="8" z="0"/><vertex x="0" y="8" z="0"/>
        </vertices><triangles>
        <triangle v1="0" v2="1" v3="2" {first}/><triangle v1="0" v2="2" v3="3" {second}/>
        </triangles></mesh></object>"#
    )
}

const ITEM: &str = r#"<item objectid="1"/>"#;
/// Three filaments, of which two have the same color.
const FILAMENTS: &str = r##"{"filament_colour": ["#FF0000", "#00FF0080", "#FF0000"], "filament_settings_id": ["Red PLA @BBL P1S", "", "Other red"], "other": 1}"##;

fn open_bambu(objects: &str, settings: &str) -> Opened {
    open(&[
        ("3D/3dmodel.model", &model("", objects, ITEM)),
        ("Metadata/project_settings.config", FILAMENTS),
        ("Metadata/model_settings.config", settings),
    ])
    .unwrap()
}

/// The filament at a place seen from above, or 0 if it has none.
fn filament_at(part: &Part, x: f32, y: f32) -> u16 {
    let mut found = None;
    for (index, triangle) in part.mesh.triangles().iter().enumerate() {
        let corners =
            triangle.map(|point| part.placement.apply(part.mesh.points()[point as usize]));
        let mut look = |[a, b, c]: [[f32; 3]; 3], filament| {
            let side =
                |a: [f32; 3], b: [f32; 3]| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
            // Only triangles that face up count.
            if side(a, b) > 0.0 && side(b, c) > 0.0 && side(c, a) > 0.0 {
                assert_eq!(found, None, "two pieces cover {x} {y}");
                found = Some(filament);
            }
        };
        match &part.paint {
            Some(paint) => paint.pieces(index, corners, look),
            None => look(corners, None),
        }
    }
    let own = found.unwrap_or_else(|| panic!("nothing covers {x} {y}"));
    own.or(part.filament).map_or(0, |number| number.get())
}

fn palette(opened: &Opened) -> Vec<(Option<&str>, [u8; 3])> {
    let palette = opened.model.palette.iter();
    palette
        .map(|filament| (filament.name.as_deref(), filament.color))
        .collect()
}

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];

#[test]
fn divided_triangles_match_what_prusaslicer_prints() {
    let opened = open_file(&common::sample_path("prusaslicer-painted.3mf")).unwrap();
    let part = &opened.model.parts[0];
    let printed = std::fs::read_to_string(common::sample_path("prusaslicer-painted.txt")).unwrap();
    assert_eq!(printed.lines().count(), 142);
    for line in printed.lines() {
        let values: Vec<f32> = line.split(' ').map(|word| word.parse().unwrap()).collect();
        // Nothing in the file says which filament unpainted spots have, and
        // PrusaSlicer then uses the first.
        let found = filament_at(part, values[0], values[1]).max(1);
        assert_eq!(f32::from(found), values[2], "{line}");
    }
}

#[test]
fn reads_the_filament_list() {
    let opened = open_bambu(&square(r#"id="1""#, "", ""), "<config/>");
    assert_eq!(
        palette(&opened),
        [
            (Some("Red PLA"), RED),
            (None, GREEN),
            (Some("Other red"), RED)
        ]
    );
    assert!(opened.notes.is_empty());
    // Slicers use the first filament when nothing else is said.
    assert_eq!(filament_at(&opened.model.parts[0], 6.0, 2.0), 1);

    let prusa = "; first line\n; extruder_colour = ;#00FF00\n; filament_colour = #FF0000;#123456\n; filament_settings_id = \"My PLA\";\"Fast PETG @MK4\"\n";
    let opened = open(&[
        (
            "3D/3dmodel.model",
            &model("", &square(r#"id="1""#, "", ""), ITEM),
        ),
        ("Metadata/Slic3r_PE.config", prusa),
    ])
    .unwrap();
    assert_eq!(
        palette(&opened),
        [(Some("My PLA"), RED), (Some("Fast PETG"), GREEN)]
    );
}

#[test]
fn paint_wins_over_the_part_and_the_part_over_the_object() {
    let settings = |object: &str, part: &str| {
        format!(
            r#"<config><object id="1"><metadata key="extruder" value="{object}"/><part id="1" subtype="normal_part"><metadata key="extruder" value="{part}"/></part></object></config>"#
        )
    };
    // 8 is filament 2, and 0C is filament 3.
    let painted = square(r#"id="1""#, r#"paint_color="0C""#, "");
    for (object, part, expected) in [("2", "0", 2), ("1", "2", 2), ("2", "1", 1)] {
        let opened = open_bambu(&painted, &settings(object, part));
        let part = &opened.model.parts[0];
        assert_eq!(filament_at(part, 6.0, 2.0), 3);
        assert_eq!(filament_at(part, 2.0, 6.0), expected);
    }
}

#[test]
fn reads_paint_that_divides_triangles() {
    // The corners are at (0,0), (8,0) and (8,8). All three sides are split,
    // and the pieces are listed from the last to the first: the middle one,
    // then those at the third, second and first corner.
    let paint = ["3", "8", "4", "0C", "8"];
    let text: String = paint.iter().rev().copied().collect();
    let opened = open_bambu(
        &square(r#"id="1""#, &format!(r#"paint_color="{text}""#), ""),
        "<config/>",
    );
    let part = &opened.model.parts[0];
    assert_eq!(filament_at(part, 5.0, 3.0), 2);
    assert_eq!(filament_at(part, 7.0, 6.0), 1);
    assert_eq!(filament_at(part, 7.0, 1.0), 3);
    assert_eq!(filament_at(part, 3.0, 1.0), 2);
    // The mesh itself is not divided.
    assert_eq!(part.mesh.triangles().len(), 2);
}

#[test]
fn pieces_of_a_prusaslicer_object_keep_their_own_paint() {
    let settings = r#"<config><object id="1">
        <volume firstid="0" lastid="0"><metadata type="volume" key="extruder" value="2"/></volume>
        <volume firstid="1" lastid="1"><metadata type="volume" key="name" value="b"/></volume></object></config>"#;
    let painted = square(r#"id="1""#, "", r#"xmlns:s="x" s:mmu_segmentation="0C""#);
    let opened = open(&[
        ("3D/3dmodel.model", &model("", &painted, ITEM)),
        (
            "Metadata/Slic3r_PE.config",
            "; filament_colour = #FF0000;#00FF00;#0000FF",
        ),
        ("Metadata/Slic3r_PE_model.config", settings),
    ])
    .unwrap();
    let parts = &opened.model.parts;
    assert!(parts[0].paint.is_none());
    assert_eq!(filament_at(&parts[0], 6.0, 2.0), 2);
    assert_eq!(filament_at(&parts[1], 2.0, 6.0), 3);
}

const LISTS: &str = r##"
    <basematerials id="5"><base name="PLA" displaycolor="#FF0000"/><base name="PETG" displaycolor="#FF0000FF"/></basematerials>
    <m:colorgroup xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02" id="6"><m:color color="#00FF00"/><m:color color="#00FF00"/><m:color color="#0000FF"/></m:colorgroup>"##;

fn open_plain(object: &str, first: &str, second: &str) -> Opened {
    let objects = format!(
        "{LISTS}{}",
        square(&format!(r#"id="1" {object}"#), first, second)
    );
    open(&[("3D/3dmodel.model", &model("", &objects, ITEM))]).unwrap()
}

#[test]
fn reads_colors_that_are_not_tied_to_a_slicer() {
    // Materials with the same color stay separate.
    let opened = open_plain(r#"pid="5" pindex="1""#, r#"p1="0""#, "");
    assert_eq!(palette(&opened), [(Some("PETG"), RED), (Some("PLA"), RED)]);
    assert_eq!(filament_at(&opened.model.parts[0], 6.0, 2.0), 2);
    assert_eq!(filament_at(&opened.model.parts[0], 2.0, 6.0), 1);
    assert!(opened.notes.is_empty());

    // Plain colors have no other meaning, so the same color is one filament.
    let opened = open_plain("", r#"pid="6" p1="0" p2="0" p3="0""#, r#"pid="6" p1="1""#);
    assert_eq!(palette(&opened), [(None, GREEN)]);
    assert!(opened.notes.is_empty());

    let opened = open_plain("", r#"pid="6" p1="0" p2="2" p3="0""#, "");
    assert_eq!(opened.notes, [Note::ColorsSimplified]);
    assert_eq!(filament_at(&opened.model.parts[0], 6.0, 2.0), 1);
    assert_eq!(filament_at(&opened.model.parts[0], 2.0, 6.0), 0);
}

#[test]
fn opens_the_shape_when_colors_are_damaged() {
    // Stops early, is not a number, splits from a corner that is not there,
    // and is a filament no printer has.
    for paint in ["3", "XY", "44D", &format!("{}C", "F".repeat(5000))] {
        let objects = square(r#"id="1""#, &format!(r#"paint_color="{paint}""#), "");
        let opened = open_bambu(&objects, "<config/>");
        assert_eq!(opened.notes, [Note::ColorsUnreadable], "{paint:.9}");
        assert_eq!(opened.model.triangle_count(), 2);
        assert_eq!(filament_at(&opened.model.parts[0], 6.0, 2.0), 1);
    }

    // A filament that is not in the list, or a list that can't be read
    let objects = square(r#"id="1""#, r#"paint_color="0C""#, "");
    let main = model("", &objects, ITEM);
    for list in [r##"{"filament_colour": ["#FF0000"]}"##, "{", "[]", ""] {
        let opened = open(&[
            ("3D/3dmodel.model", &main),
            ("Metadata/project_settings.config", list),
        ])
        .unwrap();
        assert_eq!(opened.notes, [Note::ColorsUnreadable], "{list}");
        assert_eq!(opened.model.palette.len(), 3);
        assert_eq!(filament_at(&opened.model.parts[0], 6.0, 2.0), 3);
    }

    // Lists and entries that are not there
    for color in [r#"pid="9" p1="0""#, r#"pid="6" p1="7""#] {
        let opened = open_plain("", color, "");
        assert_eq!(opened.notes, [Note::ColorsUnreadable]);
    }
}

#[test]
fn survives_random_damage() {
    let bytes = std::fs::read(common::sample_path("prusaslicer-painted.3mf")).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut main = String::new();
    let mut entry = archive.by_name("3D/3dmodel.model").unwrap();
    std::io::Read::read_to_string(&mut entry, &mut main).unwrap();

    // Changes one digit of paint at a time.
    let marker = "mmu_segmentation=\"";
    let places = main.match_indices(marker).map(|(at, _)| at + marker.len());
    for (round, place) in places.enumerate() {
        for digit in ["0", "3", "7", "B", "C", "D", "F"] {
            let mut damaged = main.clone();
            let at = place + round % 3;
            if damaged.as_bytes()[at] == b'"' {
                continue;
            }
            damaged.replace_range(at..=at, digit);
            let opened = open(&[("3D/3dmodel.model", &damaged)]).unwrap();
            let part = &opened.model.parts[0];
            if let Some(paint) = &part.paint {
                for index in 0..part.mesh.triangles().len() {
                    paint.pieces(index, [[0.0; 3]; 3], |_, _| {});
                }
            }
        }
    }
}
