//! Arranging parts on the print plates of a printer.
//!
//! Each group of parts, or with [`Arrange::by_color`] the parts of a group
//! that share a filament, is moved as one. It is seen from above as an
//! outline on a grid of small squares, grown by half the gap. The outlines
//! are placed largest first. Each goes where its top ends up lowest on the
//! first plate that has room, trying turns round the vertical in steps of
//! [`TURN_STEP`] degrees. Every plate remembers, for each column of squares,
//! how high it is filled, and an outline drops onto that like a piece in a
//! falling block game: the bottom of each of its columns rests on the filled
//! height of that column. An L-shape can drop into the notch of another, but
//! nothing goes in under an overhang. A part that fits on no plate starts a
//! new one.

use rustc_hash::FxHashMap;

use crate::model::{Model, Placement, Plates};
use crate::paint::FilamentNumber;
use crate::progress::{Cancelled, Progress};

type Point = [f64; 3];

/// The space between parts, and between a part and the edge of its plate,
/// to start with, in millimetres.
pub const GAP: f64 = 5.0;

/// The steps in which parts turn round the vertical, in degrees.
pub const TURN_STEP: f64 = 15.0;

/// Squares across the longer side of a plate. Each column of squares is a bit
/// more than half a millimetre wide on a small printer, and nearly one and a
/// half on a large one.
const SQUARES: f64 = 256.0;

/// Plates sit side by side, with a fifth of a plate between them, as
/// Bambu Studio draws them.
pub(crate) const BETWEEN_PLATES: f64 = 0.2;

/// How to arrange parts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrange {
    /// The printer's build space: across (X), front to back (Y) and up (Z),
    /// in millimetres.
    pub space: Point,
    /// The space between parts, and from the edge of the plate.
    pub gap: f64,
    /// Each filament gets plates of its own.
    pub by_color: bool,
    /// Each group is first turned onto its largest flat face.
    pub lay_flat: bool,
    /// Groups that were moved by hand stay where they are, and the other
    /// parts are arranged round them.
    pub keep_by_hand: bool,
}

/// What arranging did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArrangeReport {
    pub plates: usize,
    /// Positions in [`Model::parts`] of parts that fit on no plate. They stay
    /// where they were.
    pub too_big: Vec<usize>,
}

/// Parts that are moved together.
struct Unit {
    parts: Vec<usize>,
    color: Option<FilamentNumber>,
    /// How the parts are turned before arranging, if they are laid flat.
    lay: [[f64; 3]; 3],
}

/// The outline of a unit turned one way, on the grid, grown by half the gap.
struct Outline {
    turn: f64,
    /// Where the corner of the first square is, in the unit's turned frame.
    origin: [f64; 2],
    width: usize,
    height: usize,
    /// For each column, the lowest and highest filled square, or `None` if
    /// the column is empty.
    columns: Vec<Option<(usize, usize)>>,
    filled: usize,
}

struct Plate {
    /// True until something is on the plate, when any color may go on it.
    open: bool,
    color: Option<FilamentNumber>,
    /// How high each column is filled.
    filled: Vec<usize>,
    free: usize,
}

/// Arranges `parts` on as many plates as they need. Parts that fit on no
/// plate stay where they are, and are listed in the report. The only error
/// is [`crate::EditError::Cancelled`].
pub fn arrange_model(
    model: &Model,
    parts: &[usize],
    options: &Arrange,
    progress: &Progress,
) -> Result<(Model, ArrangeReport), crate::EditError> {
    arrange(model, parts, options, progress).map_err(|_| crate::EditError::Cancelled)
}

fn arrange(
    model: &Model,
    parts: &[usize],
    options: &Arrange,
    progress: &Progress,
) -> Result<(Model, ArrangeReport), Cancelled> {
    let mut new = model.clone();
    let mut report = ArrangeReport::default();
    let [plate_width, plate_depth, plate_height] = options.space;
    let gap = options.gap.max(0.0);
    let square = plate_width.max(plate_depth) / SQUARES;
    // The squares where a grown outline may go: the plate less half the gap
    // all round.
    let columns = ((plate_width - gap) / square).floor().max(0.0) as usize;
    let rows = ((plate_depth - gap) / square).floor().max(0.0) as usize;
    let grow = ((gap / 2.0) / square).ceil() as usize;
    let stride = plate_width * (1.0 + BETWEEN_PLATES);
    // Groups moved by hand stay, if asked, on plates of the same size.
    let kept: Vec<usize> = match &model.plates {
        Some(old) if options.keep_by_hand && old.size == [plate_width, plate_depth] => {
            old.by_hand.clone()
        }
        _ => Vec::new(),
    };
    let parts: Vec<usize> = parts
        .iter()
        .copied()
        .filter(|&index| {
            model
                .parts
                .get(index)
                .is_some_and(|part| !kept.contains(&part.group))
        })
        .collect();
    let mut plates: Vec<Plate> = Vec::new();
    let grid = Grid {
        square,
        gap,
        grow,
        columns,
        rows,
        stride,
    };
    for &group in &kept {
        keep_in_place(model, group, &grid, options.by_color, &mut plates);
    }
    let units = units(model, &parts, options.by_color, options.lay_flat);
    let mut outlines: Vec<Vec<Outline>> = Vec::with_capacity(units.len());
    let mut height_ok = Vec::with_capacity(units.len());
    for (at, unit) in units.iter().enumerate() {
        progress.part(0.0, 0.7).at(at, units.len())?;
        let points = unit_points(model, unit);
        let (low, high) = z_range(&points);
        height_ok.push(high - low <= plate_height + 1e-6);
        outlines.push(turned_outlines(model, unit, square, grow, columns, rows));
    }
    // Largest first, so small parts fill the gaps that are left.
    let mut order: Vec<usize> = (0..units.len()).collect();
    let size = |at: usize| outlines[at].first().map_or(0, |outline| outline.filled);
    order.sort_by_key(|&at| std::cmp::Reverse(size(at)));
    if options.by_color {
        order.sort_by_key(|&at| units[at].color);
    }
    // Units of one group that go to different plates become groups of their
    // own, because a slicer keeps a group on one plate.
    let mut seen_groups = vec![false; model.groups.len()];
    for (step, &at) in order.iter().enumerate() {
        progress.part(0.7, 1.0).at(step, order.len())?;
        let unit = &units[at];
        if !height_ok[at] || outlines[at].is_empty() {
            report.too_big.extend(&unit.parts);
            continue;
        }
        let color = if options.by_color { unit.color } else { None };
        let mut found = None;
        for (index, plate) in plates.iter().enumerate() {
            if !plate.open && plate.color != color {
                continue;
            }
            if let Some(spot) = best_spot(plate, &outlines[at], rows) {
                found = Some((index, spot));
                break;
            }
        }
        let (index, (turn, x, y)) = match found {
            Some(found) => found,
            None => {
                let plate = Plate {
                    open: true,
                    color,
                    filled: vec![0; columns],
                    free: columns * rows,
                };
                let Some(spot) = best_spot(&plate, &outlines[at], rows) else {
                    report.too_big.extend(&unit.parts);
                    continue;
                };
                plates.push(plate);
                (plates.len() - 1, spot)
            }
        };
        let outline = &outlines[at][turn];
        let plate = &mut plates[index];
        plate.open = false;
        plate.color = color;
        for (column, span) in outline.columns.iter().enumerate() {
            if let Some((_, top)) = span {
                plate.filled[x + column] = plate.filled[x + column].max(y + top + 1);
            }
        }
        plate.free = plate.free.saturating_sub(outline.filled);
        // Where the corner of the outline goes in the model.
        let corner = [
            index as f64 * stride + gap / 2.0 + x as f64 * square,
            gap / 2.0 + y as f64 * square,
        ];
        place(&mut new, model, unit, outline, corner);
        let group = model.parts[unit.parts[0]].group;
        if std::mem::replace(&mut seen_groups[group], true) {
            new.groups.push(new.groups[group].clone());
            let new_group = new.groups.len() - 1;
            for &index in &unit.parts {
                new.parts[index].group = new_group;
            }
        }
    }
    report.too_big.sort_unstable();
    report.plates = plates.len();
    new.plates = (!plates.is_empty()).then_some(Plates {
        size: [plate_width, plate_depth],
        count: plates.len(),
        stride,
        by_hand: kept,
    });
    Ok((new, report))
}

/// The squares that parts are placed on.
struct Grid {
    square: f64,
    gap: f64,
    grow: usize,
    columns: usize,
    rows: usize,
    stride: f64,
}

/// Marks where a group that stays is as filled, on the plate it is on. Like
/// everything on a plate, it fills its columns from the front up to its back.
fn keep_in_place(
    model: &Model,
    group: usize,
    grid: &Grid,
    by_color: bool,
    plates: &mut Vec<Plate>,
) {
    let parts: Vec<usize> = (0..model.parts.len())
        .filter(|&index| model.parts[index].group == group)
        .collect();
    let Some(old) = &model.plates else {
        return;
    };
    let Some(bounds) = parts
        .iter()
        .filter_map(|&index| model.parts[index].bounds())
        .reduce(crate::model::Bounds::union)
    else {
        return;
    };
    let [x, y, _] = bounds.center();
    let Some(plate) = old.plate_at(f64::from(x), f64::from(y)) else {
        return;
    };
    while plates.len() <= plate {
        plates.push(Plate {
            open: true,
            color: None,
            filled: vec![0; grid.columns],
            free: grid.columns * grid.rows,
        });
    }
    let target = &mut plates[plate];
    if target.open {
        target.open = false;
        target.color = if by_color {
            model.parts[parts[0]].filament
        } else {
            None
        };
    }
    let fine = grid.square / 2.0;
    let left = plate as f64 * grid.stride + grid.gap / 2.0;
    let front = grid.gap / 2.0;
    let grow = grid.grow as i64;
    for [x, y] in shadow(&placed_triangles(model, &parts), fine) {
        let column = ((x - left) / grid.square).floor() as i64;
        let row = ((y - front) / grid.square).floor() as i64;
        let top = (row + grow + 1).clamp(0, grid.rows as i64) as usize;
        for at in (column - grow).max(0)..=(column + grow).min(grid.columns as i64 - 1) {
            let filled = &mut target.filled[at as usize];
            *filled = (*filled).max(top);
        }
    }
    let used: usize = target.filled.iter().sum();
    target.free = (grid.columns * grid.rows).saturating_sub(used);
}

/// The triangles of some parts where they sit, seen from above.
pub(crate) fn placed_triangles(model: &Model, parts: &[usize]) -> Vec<[[f64; 2]; 3]> {
    let mut triangles = Vec::new();
    for &index in parts {
        let part = &model.parts[index];
        let points: Vec<[f64; 2]> = part
            .mesh
            .points()
            .iter()
            .map(|&point| {
                let [x, y, _] = part.placement.apply(point).map(f64::from);
                [x, y]
            })
            .collect();
        for triangle in part.mesh.triangles() {
            triangles.push(triangle.map(|corner| points[corner as usize]));
        }
    }
    triangles
}

/// The parts that can't be arranged because they are too big for the
/// printer, however they are turned round the vertical.
pub fn too_big_to_arrange(model: &Model, parts: &[usize], options: &Arrange) -> Vec<usize> {
    let [plate_width, plate_depth, plate_height] = options.space;
    let gap = options.gap.max(0.0);
    let square = plate_width.max(plate_depth) / SQUARES;
    let columns = ((plate_width - gap) / square).floor().max(0.0) as usize;
    let rows = ((plate_depth - gap) / square).floor().max(0.0) as usize;
    let grow = ((gap / 2.0) / square).ceil() as usize;
    let mut found = Vec::new();
    for unit in units(model, parts, options.by_color, options.lay_flat) {
        let points = unit_points(model, &unit);
        let (low, high) = z_range(&points);
        if high - low > plate_height + 1e-6
            || turned_outlines(model, &unit, square, grow, columns, rows).is_empty()
        {
            found.extend(unit.parts);
        }
    }
    found.sort_unstable();
    found
}

/// The lowest spot on a plate for any of the outlines: which outline, and the
/// column and row of its corner. The one whose top ends up lowest wins, then
/// the one furthest to the left.
fn best_spot(plate: &Plate, outlines: &[Outline], rows: usize) -> Option<(usize, usize, usize)> {
    let mut best: Option<(usize, usize, usize, usize)> = None;
    for (turn, outline) in outlines.iter().enumerate() {
        if outline.filled > plate.free || outline.width > plate.filled.len() {
            continue;
        }
        for x in 0..=plate.filled.len() - outline.width {
            // The outline drops until one of its columns rests on the plate.
            let mut y = 0;
            for (column, span) in outline.columns.iter().enumerate() {
                if let Some((bottom, _)) = span {
                    y = y.max(plate.filled[x + column].saturating_sub(*bottom));
                }
            }
            let top = y + outline.height;
            if top > rows {
                continue;
            }
            if best.is_none_or(|(_, _, _, best_top)| top < best_top) {
                best = Some((turn, x, y, top));
            }
        }
    }
    best.map(|(turn, x, y, _)| (turn, x, y))
}

/// Groups parts into the units that move together.
fn units(model: &Model, parts: &[usize], by_color: bool, lay_flat: bool) -> Vec<Unit> {
    let mut keyed: FxHashMap<(usize, Option<FilamentNumber>), usize> = FxHashMap::default();
    let mut units: Vec<Unit> = Vec::new();
    for &index in parts {
        let Some(part) = model.parts.get(index) else {
            continue;
        };
        let color = by_color.then_some(part.filament).flatten();
        let key = (part.group, if by_color { part.filament } else { None });
        let at = *keyed.entry(key).or_insert_with(|| {
            units.push(Unit {
                parts: Vec::new(),
                color,
                lay: IDENTITY,
            });
            units.len() - 1
        });
        units[at].parts.push(index);
    }
    if lay_flat {
        for unit in &mut units {
            unit.lay = lay_flat_turn(model, unit);
        }
    }
    units
}

const IDENTITY: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// The points of a unit's parts in the model, turned as it is laid flat.
fn unit_points(model: &Model, unit: &Unit) -> Vec<Point> {
    let mut points = Vec::new();
    for &index in &unit.parts {
        let part = &model.parts[index];
        for &point in part.mesh.points() {
            points.push(turn(&unit.lay, part.placement.apply(point).map(f64::from)));
        }
    }
    points
}

fn z_range(points: &[Point]) -> (f64, f64) {
    points
        .iter()
        .fold((f64::MAX, f64::MIN), |(low, high), point| {
            (low.min(point[2]), high.max(point[2]))
        })
}

fn turn(matrix: &[[f64; 3]; 3], point: Point) -> Point {
    matrix.map(|row| row[0] * point[0] + row[1] * point[1] + row[2] * point[2])
}

/// The outline of a unit for each turn round the vertical that fits on the
/// plate. Turns that give the same outline as an earlier one are left out.
fn turned_outlines(
    model: &Model,
    unit: &Unit,
    square: f64,
    grow: usize,
    columns: usize,
    rows: usize,
) -> Vec<Outline> {
    // First, the shadow on a grid of half squares, before turning.
    let fine = square / 2.0;
    let mut triangles: Vec<[[f64; 2]; 3]> = Vec::new();
    for &index in &unit.parts {
        let part = &model.parts[index];
        let points: Vec<[f64; 2]> = part
            .mesh
            .points()
            .iter()
            .map(|&point| {
                let [x, y, _] = turn(&unit.lay, part.placement.apply(point).map(f64::from));
                [x, y]
            })
            .collect();
        for triangle in part.mesh.triangles() {
            triangles.push(triangle.map(|corner| points[corner as usize]));
        }
    }
    let shadow = shadow(&triangles, fine);
    let mut outlines: Vec<Outline> = Vec::new();
    let steps = (360.0 / TURN_STEP).round() as usize;
    for step in 0..steps {
        let turn = (step as f64 * TURN_STEP).to_radians();
        let outline = outline(&shadow, fine, turn, square, grow);
        if outline.width > columns || outline.height > rows {
            continue;
        }
        let same = outlines.iter().any(|other| {
            other.width == outline.width
                && other.height == outline.height
                && other.columns == outline.columns
        });
        if !same {
            outlines.push(outline);
        }
    }
    outlines
}

/// The centers of the half squares that the triangles cover, seen from
/// above.
pub(crate) fn shadow(triangles: &[[[f64; 2]; 3]], fine: f64) -> Vec<[f64; 2]> {
    let mut covered: FxHashMap<(i64, i64), ()> = FxHashMap::default();
    for triangle in triangles {
        let low = triangle.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
        let high = triangle.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        let first = (low / fine).floor() as i64;
        let last = (high / fine).floor() as i64;
        for row in first..=last {
            // The part of the triangle within this row's strip.
            let (bottom, top) = (row as f64 * fine, (row + 1) as f64 * fine);
            let mut left = f64::MAX;
            let mut right = f64::MIN;
            for k in 0..3 {
                let (a, b) = (triangle[k], triangle[(k + 1) % 3]);
                for point in [a, b] {
                    if point[1] >= bottom && point[1] <= top {
                        left = left.min(point[0]);
                        right = right.max(point[0]);
                    }
                }
                for edge in [bottom, top] {
                    if (a[1] - edge) * (b[1] - edge) < 0.0 {
                        let x = a[0] + (b[0] - a[0]) * (edge - a[1]) / (b[1] - a[1]);
                        left = left.min(x);
                        right = right.max(x);
                    }
                }
            }
            if left > right {
                continue;
            }
            for column in (left / fine).floor() as i64..=(right / fine).floor() as i64 {
                covered.insert((column, row), ());
            }
        }
    }
    let mut centers: Vec<[f64; 2]> = covered
        .into_keys()
        .map(|(column, row)| [(column as f64 + 0.5) * fine, (row as f64 + 0.5) * fine])
        .collect();
    centers.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    centers
}

/// The shadow turned, on the grid of squares, grown by `grow` squares.
fn outline(shadow: &[[f64; 2]], fine: f64, turn: f64, square: f64, grow: usize) -> Outline {
    let (sin, cos) = turn.sin_cos();
    // Each half square, turned, fits in a square box this far from its
    // center.
    let reach = fine / 2.0 * (sin.abs() + cos.abs());
    let turned: Vec<[f64; 2]> = shadow
        .iter()
        .map(|&[x, y]| [x * cos - y * sin, x * sin + y * cos])
        .collect();
    let low_x = turned.iter().map(|p| p[0]).fold(f64::MAX, f64::min) - reach;
    let low_y = turned.iter().map(|p| p[1]).fold(f64::MAX, f64::min) - reach;
    let high_x = turned.iter().map(|p| p[0]).fold(f64::MIN, f64::max) + reach;
    let high_y = turned.iter().map(|p| p[1]).fold(f64::MIN, f64::max) + reach;
    let inner_width = ((high_x - low_x) / square).ceil().max(1.0) as usize;
    let inner_height = ((high_y - low_y) / square).ceil().max(1.0) as usize;
    let width = inner_width + 2 * grow;
    let height = inner_height + 2 * grow;
    let mut grid = vec![false; width * height];
    for &[x, y] in &turned {
        let from_x = ((x - reach - low_x) / square).floor().max(0.0) as usize;
        let to_x = (((x + reach - low_x) / square).ceil() as usize).min(inner_width);
        let from_y = ((y - reach - low_y) / square).floor().max(0.0) as usize;
        let to_y = (((y + reach - low_y) / square).ceil() as usize).min(inner_height);
        for row in from_y..to_y.max(from_y + 1).min(inner_height) {
            for column in from_x..to_x.max(from_x + 1).min(inner_width) {
                grid[(row + grow) * width + column + grow] = true;
            }
        }
    }
    let grid = grown(&grid, width, height, grow);
    let mut columns = vec![None; width];
    let mut filled = 0;
    for (column, span) in columns.iter_mut().enumerate() {
        for row in 0..height {
            if grid[row * width + column] {
                filled += 1;
                *span = Some(match *span {
                    None => (row, row),
                    Some((bottom, _)) => (bottom, row),
                });
            }
        }
    }
    Outline {
        turn,
        origin: [low_x - grow as f64 * square, low_y - grow as f64 * square],
        width,
        height,
        columns,
        filled,
    }
}

/// Grows the filled squares by a round brush of `by` squares.
fn grown(grid: &[bool], width: usize, height: usize, by: usize) -> Vec<bool> {
    if by == 0 {
        return grid.to_vec();
    }
    let reach = by as i64;
    let offsets: Vec<(i64, i64)> = (-reach..=reach)
        .flat_map(|dy| {
            let across = ((reach * reach - dy * dy) as f64).sqrt().round() as i64;
            (-across..=across).map(move |dx| (dx, dy))
        })
        .collect();
    let mut out = vec![false; grid.len()];
    for row in 0..height as i64 {
        for column in 0..width as i64 {
            if !grid[(row * width as i64 + column) as usize] {
                continue;
            }
            for &(dx, dy) in &offsets {
                let (x, y) = (column + dx, row + dy);
                if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height {
                    out[y as usize * width + x as usize] = true;
                }
            }
        }
    }
    out
}

/// Moves a unit's parts so that the outline's corner is at `corner` and the
/// lowest point is on the plate.
fn place(new: &mut Model, model: &Model, unit: &Unit, outline: &Outline, corner: [f64; 2]) {
    let (sin, cos) = outline.turn.sin_cos();
    let spin = [[cos, -sin, 0.0], [sin, cos, 0.0], [0.0, 0.0, 1.0]];
    let whole: [[f64; 3]; 3] = std::array::from_fn(|row| {
        std::array::from_fn(|column| (0..3).map(|k| spin[row][k] * unit.lay[k][column]).sum())
    });
    let (low, _) = z_range(&unit_points(model, unit));
    let shift = [
        corner[0] - outline.origin[0],
        corner[1] - outline.origin[1],
        -low,
    ];
    let outer = Placement(std::array::from_fn(|row| {
        [whole[row][0], whole[row][1], whole[row][2], shift[row]]
    }));
    for &index in &unit.parts {
        new.parts[index].placement = model.parts[index].placement.then(&outer);
    }
}

/// A flat face smaller than this share of the whole surface is too small to
/// rest on. A round or rippled part has none, and stays as it is.
const SMALLEST_FLAT: f64 = 0.01;

/// The turn that lays a unit on its largest flat face: the largest set of
/// triangles in one plane that has the whole unit on one side, so that it
/// can rest on it.
fn lay_flat_turn(model: &Model, unit: &Unit) -> [[f64; 3]; 3] {
    let points = unit_points(model, unit);
    // Planes, rounded, with the area of their triangles.
    let mut planes: FxHashMap<[i64; 4], (Point, f64, f64)> = FxHashMap::default();
    for &index in &unit.parts {
        let part = &model.parts[index];
        let placed: Vec<Point> = part
            .mesh
            .points()
            .iter()
            .map(|&point| part.placement.apply(point).map(f64::from))
            .collect();
        for corners in part.facing_triangles() {
            let [a, b, c] = corners.map(|corner| placed[corner as usize]);
            let across = cross(sub(b, a), sub(c, a));
            let twice = length(across);
            if twice <= 0.0 {
                continue;
            }
            let normal = across.map(|value| value / twice);
            let offset = dot(normal, a);
            let key = [
                (normal[0] * 1000.0).round() as i64,
                (normal[1] * 1000.0).round() as i64,
                (normal[2] * 1000.0).round() as i64,
                (offset * 10.0).round() as i64,
            ];
            let entry = planes.entry(key).or_insert((normal, offset, 0.0));
            entry.2 += twice / 2.0;
        }
    }
    let total: f64 = planes.values().map(|plane| plane.2).sum();
    let mut list: Vec<(Point, f64, f64)> = planes
        .into_values()
        .filter(|plane| plane.2 >= SMALLEST_FLAT * total)
        .collect();
    list.sort_by(|a, b| b.2.total_cmp(&a.2));
    let size = points
        .iter()
        .fold(0.0_f64, |most, point| most.max(length(*point)));
    let slack = 1e-4 * size.max(1.0);
    for (normal, offset, _) in list {
        if points
            .iter()
            .all(|&point| dot(normal, point) <= offset + slack)
        {
            return facing_down(normal);
        }
    }
    IDENTITY
}

/// The turn that makes `normal` point straight down.
fn facing_down(normal: Point) -> [[f64; 3]; 3] {
    let down = [0.0, 0.0, -1.0];
    let axis = cross(normal, down);
    let sin = length(axis);
    let cos = dot(normal, down);
    if sin < 1e-12 {
        return if cos > 0.0 {
            IDENTITY
        } else {
            // Upside down: half a turn round the X axis.
            [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]]
        };
    }
    let [x, y, z] = axis.map(|value| value / sin);
    let t = 1.0 - cos;
    // Rodrigues' formula.
    [
        [t * x * x + cos, t * x * y - sin * z, t * x * z + sin * y],
        [t * x * y + sin * z, t * y * y + cos, t * y * z - sin * x],
        [t * x * z - sin * y, t * y * z + sin * x, t * z * z + cos],
    ]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: Point) -> f64 {
    dot(a, a).sqrt()
}
