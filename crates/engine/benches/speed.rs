//! Measures how long the slow jobs take with a large model, and how much
//! memory they need. Run it with `cargo bench --bench speed`.
//!
//! It makes its own model, a ring with a rippled surface. The usual size is 2
//! million triangles, the most that StowBench promises to handle smoothly. Add
//! `-- 500000` for another size. With `-- --limits`, it fails if something
//! takes longer than promised.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use stowbench_engine::{
    Amount, Arrange, Band, Command, Dab, Filament, FilamentNumber, FillArea, Format, GAP, History,
    MeshCheck, Model, PaletteChange, Part, Placement, Plane, Progress, SMALLEST_AREA, Slicer,
    SplitWay, SplitWhat, Surfaces, fill_area, open_file, save_copy,
};

/// Opening must stay under this many seconds.
const MOST_SECONDS: f64 = 5.0;
/// Simplifying takes longer, because every step depends on the ones before it.
const MOST_SECONDS_TO_SIMPLIFY: f64 = 30.0;
/// An ordinary laptop has 8 GB, and Windows needs a good part of that.
const MOST_MEGABYTES: usize = 2000;

/// Keeps count of the memory in use.
struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static MEMORY: Counting = Counting;

// SAFETY: every call goes on to the usual allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let now = NOW.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        MOST.fetch_max(now, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(place, layout) }
    }
}

struct Results {
    table: String,
    has_limits: bool,
    problems: Vec<String>,
    most_seconds: f64,
}

impl Results {
    /// Runs a job and writes down how it went.
    fn measure<T>(&mut self, name: &str, job: impl FnOnce() -> T) -> T {
        let before = NOW.load(Ordering::Relaxed);
        MOST.store(before, Ordering::Relaxed);
        let start = Instant::now();
        let result = job();
        let seconds = start.elapsed().as_secs_f64();
        let megabytes = (MOST.load(Ordering::Relaxed) - before) / 1_000_000;
        let _ = writeln!(self.table, "| {name} | {seconds:.2} s | {megabytes} MB |");
        if self.has_limits && (seconds > self.most_seconds || megabytes > MOST_MEGABYTES) {
            self.problems
                .push(format!("{name} took {seconds:.2} s and {megabytes} MB"));
        }
        result
    }
}

/// Writes the ring as a text file that StowBench did not make: an OBJ, or the
/// main piece of a 3MF with paint on a quarter of it.
fn text(ring: &Model, is_3mf: bool) -> String {
    let mesh = &ring.parts[0].mesh;
    let (points, corners) = (mesh.points(), mesh.triangles());
    let mut text = String::new();
    if !is_3mf {
        for [x, y, z] in points {
            let _ = writeln!(text, "v {x:.5} {y:.5} {z:.5}");
        }
        for [a, b, c] in corners {
            let _ = writeln!(text, "f {} {} {}", a + 1, b + 1, c + 1);
        }
        return text;
    }
    text += r#"<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><resources><object id="1" type="model"><mesh><vertices>"#;
    for [x, y, z] in points {
        let _ = writeln!(text, r#"<vertex x="{x:.5}" y="{y:.5}" z="{z:.5}"/>"#);
    }
    text += "</vertices><triangles>";
    for (index, [a, b, c]) in corners.iter().enumerate() {
        let paint = match index % 16 {
            0..3 => r#" paint_color="8""#,
            3 => r#" paint_color="84848484803""#,
            _ => "",
        };
        let _ = writeln!(text, r#"<triangle v1="{a}" v2="{b}" v3="{c}"{paint}/>"#);
    }
    text +=
        r#"</triangles></mesh></object></resources><build><item objectid="1"/></build></model>"#;
    text
}

fn write_3mf(path: &Path, main: &str) {
    let mut archive = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    let relations = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="r" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;
    let colors = r##"{"filament_colour": ["#FF0000", "#00FF00"]}"##;
    for (name, contents) in [
        ("_rels/.rels", relations),
        ("Metadata/project_settings.config", colors),
        ("3D/3dmodel.model", main),
    ] {
        archive.start_file(name, options).unwrap();
        archive.write_all(contents.as_bytes()).unwrap();
    }
    archive.finish().unwrap();
}

/// Paints a stroke around the ring. As in the app, the model before each step
/// is still in use.
fn brush(model: &Model, surfaces: &Surfaces, radius: f64) {
    let mut now = model.clone();
    let mut from = None;
    for step in 0..100 {
        let turn = f64::from(step) * 0.01;
        let eye = [turn.cos() * 40.0, turn.sin() * 40.0, 100.0];
        let hit = surfaces.first_hit(&now, eye, [0.0, 0.0, -1.0], &[]);
        let hit = hit.unwrap();
        let dab = Dab {
            hit,
            from: from.replace(hit.point).unwrap_or(hit.point),
            eye,
            radius,
            filament: FilamentNumber::new(2).unwrap(),
        };
        let mut next = now.clone();
        surfaces.paint(&mut next, &dab);
        now = next;
    }
    assert!(now.uses(FilamentNumber::new(2).unwrap()));
}

fn main() {
    let mut triangles = 2_000_000;
    let mut has_limits = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--limits" => has_limits = true,
            // Cargo adds this one.
            "--bench" => {}
            number => triangles = number.parse().expect("a number of triangles"),
        }
    }
    let folder = std::env::temp_dir().join(format!("stowbench-speed-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = |name: &str| -> PathBuf { folder.join(name) };
    let ring = Model::ring(triangles);
    std::fs::write(file("source.obj"), text(&ring, false)).unwrap();
    write_3mf(&file("painted.3mf"), &text(&ring, true));
    drop(ring);

    let mut results = Results {
        table: String::from("| Job | Time | Memory set aside |\n|---|---|---|\n"),
        has_limits,
        problems: Vec::new(),
        most_seconds: MOST_SECONDS,
    };
    let open = |path: PathBuf| -> Model { open_file(&path).unwrap().model };
    let model = results.measure("Open an OBJ", || open(file("source.obj")));
    let triangles = model.triangle_count();
    let check = results.measure("Mesh check", || {
        MeshCheck::of(&model.parts[0].mesh).unwrap()
    });
    assert!(check.problems.is_empty(), "{:?}", check.problems[0].kind);
    let bambu = Format::ThreeMf(Some(Slicer::Bambu));
    for (name, format, path) in [
        ("Save as STL", Format::Stl, "copy.stl"),
        ("Save as OBJ", Format::Obj, "copy.obj"),
        ("Save as 3MF", bambu, "copy.3mf"),
    ] {
        results.measure(name, || {
            save_copy(&model, &file(path), format, true).unwrap()
        });
    }
    let repair = Command::Repair { remove: Vec::new() };
    results.measure("Repair", || drop(repair.run(&model).unwrap()));
    // A ring of the usual size gets about as many triangles as it had.
    let longest = model
        .bounds()
        .unwrap()
        .size()
        .into_iter()
        .fold(0.0, f32::max);
    let detail = f64::from(longest) / 220.0;
    let rebuild = Command::Rebuild {
        detail,
        parts: vec![0],
    };
    results.measure("Rebuild", || drop(rebuild.run(&model).unwrap()));
    let filament = |blue| Filament {
        name: None,
        profile: None,
        color: [255, 255, blue],
    };
    let add = PaletteChange::Add(vec![filament(0), filament(255)]);
    let colored = Command::Palette(add).run(&model).unwrap();
    results.measure("Fill everything with a click", || {
        let target = colored.first_hit([40.0, 0.0, 100.0], [0.0, 0.0, -1.0], &[]);
        let fill = Command::Fill {
            target: target.unwrap(),
            filament: FilamentNumber::new(2).unwrap(),
            area: FillArea::Connected,
        };
        drop(fill.run(&colored).unwrap());
    });
    let surfaces = results.measure("Get the brush ready", || {
        Surfaces::new(&colored, &Progress::default()).unwrap()
    });
    for (name, radius) in [
        ("100 steps of a brush stroke, 3 mm wide", 1.5),
        ("100 steps of a brush stroke, 30 mm wide", 15.0),
    ] {
        results.measure(name, || brush(&colored, &surfaces, radius));
    }
    let target = colored.first_hit([40.0, 0.0, 100.0], [0.0, 0.0, -1.0], &[]);
    let target = target.unwrap();
    for degrees in [10, 60] {
        let name = format!("Fill up to edges of {degrees} degrees, shown before a click");
        let filled = results.measure(&name, || {
            let area = surfaces.edge_area(&colored, target, degrees).unwrap();
            fill_area(
                &colored,
                target.part,
                &area,
                FilamentNumber::new(2).unwrap(),
            )
        });
        let count = filled.parts[0].paint.as_ref().map_or(triangles, |paint| {
            (0..triangles)
                .filter(|&at| paint.whole(at).is_some())
                .count()
        });
        println!("{name}: {count} triangles");
    }
    let band = Command::Band(Band {
        from: 2.0,
        to: 6.0,
        filament: FilamentNumber::new(2).unwrap(),
    });
    let banded = results.measure("Paint a band", || band.run(&colored).unwrap());
    let middle = colored.bounds().unwrap().center().map(f64::from);
    let cut = Command::Cut {
        plane: Plane {
            point: middle,
            normal: [0.3, 0.0, 1.0],
        },
        parts: vec![0],
    };
    results.measure("Cut a painted model in two", || {
        drop(cut.run(&colored).unwrap())
    });
    let split = Command::Split {
        what: SplitWhat::All,
        way: SplitWay::Through,
        parts: vec![0],
        merge_below: SMALLEST_AREA,
    };
    let parts = results.measure("Split a painted band by color", || {
        split.run(&banded).unwrap().parts.len()
    });
    assert_eq!(parts, 2);
    drop((surfaces, colored, banded));
    // 500 small rings of different sizes, with the same triangles in all.
    let mut parts = Model::ring(triangles / 500);
    let one = parts.parts[0].clone();
    parts.groups = vec![None; 500];
    parts.parts = (0..500)
        .map(|at| Part {
            placement: Placement::scale(0.1 + 0.3 * ((at * 37) % 100) as f64 / 100.0),
            group: at,
            ..one.clone()
        })
        .collect();
    let arrange = Command::Arrange {
        parts: (0..500).collect(),
        options: Arrange {
            space: [256.0; 3],
            gap: GAP,
            by_color: false,
            lay_flat: false,
            keep_by_hand: false,
        },
    };
    results.measure("Arrange 500 parts on plates", || {
        drop(arrange.run(&parts).unwrap())
    });
    drop(parts);
    results.most_seconds = MOST_SECONDS_TO_SIMPLIFY;
    let simplify = Command::Simplify(Amount::Share(0.5));
    results.measure("Simplify to half", || drop(simplify.run(&model).unwrap()));
    results.most_seconds = MOST_SECONDS;
    drop(model);
    results.measure("Open an STL", || drop(open(file("copy.stl"))));
    results.measure("Open a 3MF", || drop(open(file("copy.3mf"))));
    let painted = results.measure("Open a painted 3MF", || open(file("painted.3mf")));
    results.measure("Save as a painted 3MF", || {
        save_copy(&painted, &file("copy.3mf"), bambu, true).unwrap();
    });
    let mut history = History::new(painted);
    results.measure("Resize", || {
        history.apply(Command::Resize([2.0; 3])).unwrap()
    });
    std::fs::remove_dir_all(&folder).unwrap();

    println!("{triangles} triangles\n\n{}", results.table);
    assert!(
        results.problems.is_empty(),
        "The limit is {MOST_SECONDS} s and {MOST_MEGABYTES} MB:\n{}",
        results.problems.join("\n")
    );
}
