//! What is open, what is being opened, and what went wrong.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use stowbench_engine::{
    Amount, Bounds, CheckError, Command, Dab, EditError, Format, History, Mesh, MeshCheck, Model,
    OpenError, PaletteChange, Place, ProblemKind, Progress, SaveError, Surfaces, expect_memory,
    open_file_with, plate_path, save_copy_with, save_plates, simplify_model,
};

use crate::text;
use crate::viewport::{self, ViewModel};

/// The most triangles that StowBench promises to handle smoothly.
pub const MOST_SMOOTH_TRIANGLES: usize = 2_000_000;
/// What it takes to send a model to the graphics card and check it, once it is
/// open.
const BYTES_FOR_EACH_TRIANGLE: usize = 160;

/// A model that is open, with what the panels and the 3D view need from it.
pub struct OpenModel {
    pub file_name: String,
    pub bounds: Bounds,
    /// The folder the file is in.
    pub folder: PathBuf,
    pub history: History,
    /// The model as it is in a file: the one that was opened, or the last copy.
    in_file: Arc<Model>,
    /// Whether each part is shown in the 3D view.
    pub visible: Vec<bool>,
    /// What the person should know about how the file was opened.
    pub notes: Vec<String>,
    pub view: Arc<ViewModel>,
    /// The result for every mesh that was checked, also for those that are
    /// only in the history.
    checked: Vec<Checked>,
    check: CheckState,
    checking: Option<Checking>,
    changing: Option<Changing>,
    report: Option<Report>,
    rebuilt: Option<Rebuilt>,
    preview: Option<Preview>,
    paint_preview: Option<PaintPreview>,
    /// The model after the last change that can go on, with the step it
    /// belongs to.
    last_step: Option<(u64, Arc<Model>)>,
}

/// A fill is usually done sooner than this. Showing its progress would only
/// make the window flicker.
const SOON: Duration = Duration::from_millis(300);

type Checked = (Arc<Mesh>, Arc<MeshCheck>);

/// A change that is made in the background. It stops when this is dropped.
struct Changing {
    command: Command,
    started: Instant,
    progress: Progress,
    result: Receiver<Result<(Model, ViewModel, f64), String>>,
    /// The problems from before the change.
    before: Vec<(ProblemKind, usize)>,
}

impl Drop for Changing {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

/// What a repair is compared with, to say what it did.
struct Report {
    /// The model that came out of the repair.
    model: Arc<Model>,
    before: Vec<(ProblemKind, usize)>,
    removed: usize,
}

/// The model from before a rebuild, to compare it with.
pub struct Rebuilt {
    /// The model that came out of the rebuild.
    model: Arc<Model>,
    pub old_view: Arc<ViewModel>,
    pub old_triangles: usize,
    pub shows_old: bool,
}

/// A simpler model that is only shown so far.
pub struct Preview {
    amount: Amount,
    /// The model it was made from.
    base: Arc<Model>,
    model: Arc<Model>,
    pub view: Arc<ViewModel>,
    /// How far the surface has moved at most, in millimetres.
    pub moved: f64,
    pub shows_old: bool,
}

impl Preview {
    pub fn triangles(&self) -> usize {
        self.model.triangle_count()
    }
}

/// What a change to the paint would give, shown before it is made.
pub struct PaintPreview {
    pub command: Command,
    /// The model it was made from.
    base: Arc<Model>,
    model: Arc<Model>,
    pub view: Arc<ViewModel>,
}

impl PaintPreview {
    /// False if it would change nothing.
    pub fn changes(&self) -> bool {
        !is_same(&self.base, &self.model)
    }
}

/// What a repair did.
#[derive(Debug, PartialEq, Eq)]
pub struct Repaired {
    /// How many problems of each kind are gone.
    pub fixed: Vec<(ProblemKind, usize)>,
    /// How many loose pieces were removed.
    pub removed: usize,
    /// How many serious problems are left.
    pub left: usize,
}

/// A check that runs in the background. It stops when this is dropped.
struct Checking {
    progress: Progress,
    results: Receiver<Result<Checked, CheckError>>,
}

impl Drop for Checking {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

pub enum CheckState {
    Running(Progress),
    /// There is no result, for this reason.
    Stopped(&'static str),
    /// One for each kind of problem in the whole model.
    Done(Arc<Vec<Finding>>),
}

/// Every problem of one kind, in all parts together.
pub struct Finding {
    pub kind: ProblemKind,
    pub count: usize,
    pub places: Vec<Spot>,
}

/// One place where a problem is.
pub struct Spot {
    pub part: usize,
    check: Arc<MeshCheck>,
    /// The position in the list for its kind in `check`.
    index: usize,
}

impl Spot {
    pub fn place(&self, kind: ProblemKind) -> &Place {
        let mut problems = self.check.problems.iter();
        let problem = problems.find(|problem| problem.kind == kind);
        &problem.expect("a spot is made from its check").places[self.index]
    }
}

impl OpenModel {
    pub fn model(&self) -> &Arc<Model> {
        self.history.model()
    }

    /// True if closing the model would lose something.
    pub fn is_changed(&self) -> bool {
        !Arc::ptr_eq(self.model(), &self.in_file)
    }

    pub fn apply(&mut self, command: Command) -> Result<(), EditError> {
        self.history.apply(command)?;
        self.refresh();
        Ok(())
    }

    pub fn check_state(&self) -> &CheckState {
        &self.check
    }

    /// Checks the meshes that are new, in the background. `on_done` is called
    /// from another thread when there is something to collect.
    pub fn start_check(&mut self, on_done: impl FnOnce() + Send + 'static) {
        let mut wanted: Vec<Arc<Mesh>> = Vec::new();
        let mut known: HashSet<*const Mesh> = self
            .checked
            .iter()
            .map(|(mesh, _)| Arc::as_ptr(mesh))
            .collect();
        for part in &self.model().parts {
            if known.insert(Arc::as_ptr(&part.mesh)) {
                wanted.push(Arc::clone(&part.mesh));
            }
        }
        if wanted.is_empty() {
            self.checking = None;
            self.collect_findings();
            return;
        }
        let progress = Progress::default();
        self.check = CheckState::Running(progress.clone());
        let (sender, results) = channel();
        self.checking = Some(Checking {
            progress: progress.clone(),
            results,
        });
        thread::spawn(move || {
            let _done = OnDrop::new(on_done);
            let sender = sender;
            let total: usize = wanted.iter().map(|mesh| mesh.triangles().len()).sum();
            let share = |done: usize| done as f32 / total as f32;
            let mut done = 0;
            for mesh in wanted {
                let start = done;
                done += mesh.triangles().len();
                let progress = progress.part(share(start), share(done));
                let result = MeshCheck::of_with(&mesh, &progress);
                let is_stopped = result.is_err();
                let result = result.map(|check| (mesh, Arc::new(check)));
                // The receiver is gone if the model was closed or changed.
                if sender.send(result).is_err() || is_stopped {
                    break;
                }
            }
        });
    }

    fn update_check(&mut self) {
        let Some(checking) = &self.checking else {
            return;
        };
        loop {
            match checking.results.try_recv() {
                Ok(Ok(checked)) => self.checked.push(checked),
                Ok(Err(error)) => {
                    self.check = CheckState::Stopped(match error {
                        CheckError::Cancelled => text::CHECK_SKIPPED,
                        CheckError::OutOfMemory => text::CHECK_NO_MEMORY,
                    });
                    self.checking = None;
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        self.checking = None;
        self.collect_findings();
    }

    /// Puts the results for all parts together.
    fn collect_findings(&mut self) {
        let known: HashMap<_, _> = self
            .checked
            .iter()
            .map(|(mesh, check)| (Arc::as_ptr(mesh), check))
            .collect();
        let parts = self.history.model().parts.iter();
        let checks: Option<Vec<_>> = parts
            .map(|part| known.get(&Arc::as_ptr(&part.mesh)).copied())
            .collect();
        let Some(checks) = checks else {
            self.check = CheckState::Stopped(text::CHECK_FAILED);
            return;
        };
        let mut findings = Vec::new();
        for kind in ProblemKind::ALL {
            let mut finding = Finding {
                kind,
                count: 0,
                places: Vec::new(),
            };
            for (part, check) in checks.iter().enumerate() {
                for problem in check.problems.iter().filter(|p| p.kind == kind) {
                    finding.count += problem.count;
                    let places = 0..problem.places.len();
                    finding.places.extend(places.map(|index| Spot {
                        part,
                        check: Arc::clone(check),
                        index,
                    }));
                }
            }
            if finding.count > 0 {
                findings.push(finding);
            }
        }
        self.check = CheckState::Done(Arc::new(findings));
    }

    /// Makes a change in the background. Simplifying only gives a
    /// [`Preview`], and leaves the model as it is. `on_done` is called from another
    /// thread when there is something to collect.
    pub fn start_change(&mut self, command: Command, on_done: impl FnOnce() + Send + 'static) {
        let progress = Progress::default();
        let (sender, result) = channel();
        let before = match &self.check {
            CheckState::Done(findings) => findings.iter().map(|f| (f.kind, f.count)).collect(),
            _ => Vec::new(),
        };
        self.changing = Some(Changing {
            command: command.clone(),
            started: Instant::now(),
            progress: progress.clone(),
            result,
            before,
        });
        let model = Arc::clone(self.model());
        let (old_view, bounds) = (Arc::clone(&self.view), self.bounds);
        thread::spawn(move || {
            let _done = OnDrop::new(on_done);
            let sender = sender;
            let progress = progress.part(0.0, 0.9);
            let changed = match command {
                Command::Simplify(amount) => simplify_model(&model, amount, &progress),
                _ => command
                    .run_with(&model, &progress)
                    .map(|changed| (changed, 0.0)),
            };
            // The receiver is gone if the change is no longer wanted.
            let _ = sender.send(changed.map_err(|error| error.to_string()).and_then(
                |(changed, moved)| {
                    // It still has to be drawn and checked.
                    let needed = changed
                        .triangle_count()
                        .saturating_mul(BYTES_FOR_EACH_TRIANGLE);
                    expect_memory(needed).map_err(|_| EditError::OutOfMemory.to_string())?;
                    let bounds = changed.bounds().unwrap_or(bounds);
                    let view = ViewModel::new(&changed, bounds, Some(&old_view));
                    if !viewport::can_show(&view) {
                        return Err(text::ERROR_CHANGE_GRAPHICS_LIMIT.to_owned());
                    }
                    Ok((changed, view, moved))
                },
            ));
        });
    }

    /// True if a change is being made that takes a while.
    pub fn is_busy(&self) -> bool {
        self.changing.as_ref().is_some_and(|changing| {
            !matches!(changing.command, Command::Fill { .. }) || changing.started.elapsed() > SOON
        })
    }

    /// Changes the palette. Changes with the same `step` are undone together.
    pub fn change_palette(&mut self, change: PaletteChange, step: u64) -> bool {
        let command = Command::Palette(change);
        let Ok(changed) = command.run(self.model()) else {
            return false;
        };
        self.put_step(command, changed, step);
        self.refresh();
        true
    }

    /// Puts a change in the history. If the last one has the same step, this
    /// takes its place.
    fn put_step(&mut self, command: Command, changed: Model, step: u64) {
        let last = self.last_step.take();
        let continues =
            last.is_some_and(|(last, model)| last == step && Arc::ptr_eq(&model, self.model()));
        if continues {
            self.history.put_instead(command, changed);
        } else {
            self.history.put(command, changed);
        }
        self.last_step = Some((step, Arc::clone(self.model())));
    }

    /// Paints the last dab of a stroke. All dabs are undone together. It is
    /// not on the screen until [`Self::show_brush`].
    pub fn brush(&mut self, surfaces: &Surfaces, stroke: &[Dab], step: u64) {
        let mut model = Model::clone(self.model());
        let is_changed = stroke
            .last()
            .is_some_and(|dab| surfaces.paint(&mut model, dab));
        if !is_changed {
            return;
        }
        self.put_step(Command::Brush(stroke.to_vec()), model, step);
        self.rebuilt = None;
        self.preview = None;
    }

    /// Shows what a change to the paint would give, without making it.
    pub fn show_paint(&mut self, command: Command, model: Model) {
        let view = ViewModel::new(&model, self.bounds, Some(&self.view));
        self.paint_preview = Some(PaintPreview {
            command,
            base: Arc::clone(self.model()),
            model: Arc::new(model),
            view: Arc::new(view),
        });
    }

    /// The change to the paint that is shown, if it was made from the model
    /// that is open now.
    pub fn paint_preview(&self) -> Option<&PaintPreview> {
        let preview = self.paint_preview.as_ref()?;
        Arc::ptr_eq(&preview.base, self.model()).then_some(preview)
    }

    pub fn hide_paint(&mut self) {
        self.paint_preview = None;
    }

    /// Makes the change to the paint that is shown. Returns false if there is
    /// none, or if it changes nothing.
    pub fn apply_paint(&mut self) -> bool {
        if !self.paint_preview().is_some_and(PaintPreview::changes) || self.is_busy() {
            return false;
        }
        let Some(preview) = self.paint_preview.take() else {
            return false;
        };
        self.history.put(preview.command, preview.model);
        self.view = preview.view;
        self.rebuilt = None;
        self.preview = None;
        true
    }

    /// Shows what the brush painted. The shape is the same, so nothing else has
    /// to follow. This happens many times in a second.
    pub fn show_brush(&mut self) {
        let view = ViewModel::new(self.model(), self.bounds, Some(&self.view));
        self.view = Arc::new(view);
    }

    /// The change that is being made, and how far it is.
    pub fn changing(&self) -> Option<(&Command, &Progress)> {
        let changing = self.changing.as_ref()?;
        Some((&changing.command, &changing.progress))
    }

    pub fn cancel_change(&mut self) {
        self.changing = None;
    }

    /// Collects a finished change. Returns what went wrong if it failed, and
    /// `None` if there is nothing new.
    pub fn update_change(&mut self) -> Option<Result<(), String>> {
        let result = match self.changing.as_ref()?.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(text::ERROR_CHANGE_UNEXPECTED.to_owned()),
        };
        let mut changing = self.changing.take()?;
        Some(result.map(|(model, view, moved)| {
            if let Command::Simplify(amount) = changing.command {
                self.preview = Some(Preview {
                    amount,
                    base: Arc::clone(self.model()),
                    model: Arc::new(model),
                    view: Arc::new(view),
                    moved,
                    shows_old: false,
                });
                return;
            }
            let old_triangles = self.model().triangle_count();
            // A repair that found nothing it could do is not a step to undo,
            // and neither is a fill of an area that has that color.
            let can_be_nothing = matches!(
                changing.command,
                Command::Repair { .. } | Command::Fill { .. }
            );
            if let Command::Cut { parts, .. } = &changing.command {
                self.visible = visible_after_cut(self.model(), &model, parts, &self.visible);
            }
            if let Command::Split { .. } = &changing.command {
                self.visible = visible_after_split(self.model(), &model, &self.visible);
            }
            if !can_be_nothing || !is_same(self.model(), &model) {
                self.history.put(changing.command.clone(), model);
            }
            let model = self.history.model();
            self.visible.resize(model.parts.len(), true);
            if let Some(bounds) = model.bounds() {
                self.bounds = bounds;
            }
            let old_view = std::mem::replace(&mut self.view, Arc::new(view));
            self.report = match &changing.command {
                Command::Repair { remove } => Some(Report {
                    model: Arc::clone(model),
                    before: std::mem::take(&mut changing.before),
                    removed: remove.len(),
                }),
                _ => None,
            };
            self.rebuilt = match &changing.command {
                Command::Rebuild { .. } => Some(Rebuilt {
                    model: Arc::clone(model),
                    old_view,
                    old_triangles,
                    shows_old: false,
                }),
                _ => None,
            };
        }))
    }

    /// The simpler model, if it was made from the model that is open now.
    pub fn preview(&self) -> Option<&Preview> {
        let preview = self.preview.as_ref()?;
        Arc::ptr_eq(&preview.base, self.model()).then_some(preview)
    }

    pub fn preview_mut(&mut self) -> Option<&mut Preview> {
        self.preview().is_some().then_some(self.preview.as_mut())?
    }

    pub fn discard_preview(&mut self) {
        self.preview = None;
    }

    /// Makes the simpler model the real one. Returns false if there is none.
    pub fn apply_preview(&mut self) -> bool {
        if self.preview().is_none() {
            return false;
        }
        let Some(preview) = self.preview.take() else {
            return false;
        };
        let command = Command::Simplify(preview.amount);
        self.history.put(command, preview.model);
        self.view = preview.view;
        self.refresh();
        true
    }

    /// The last rebuild, if the model is still as it left it.
    pub fn rebuilt(&self) -> Option<&Rebuilt> {
        let rebuilt = self.rebuilt.as_ref()?;
        Arc::ptr_eq(&rebuilt.model, self.model()).then_some(rebuilt)
    }

    pub fn rebuilt_mut(&mut self) -> Option<&mut Rebuilt> {
        self.rebuilt().is_some().then_some(self.rebuilt.as_mut())?
    }

    /// What the last repair did, if the model is still as it left it and the
    /// new check is done.
    pub fn repaired(&self) -> Option<Repaired> {
        let report = self.report.as_ref()?;
        let CheckState::Done(findings) = &self.check else {
            return None;
        };
        if !Arc::ptr_eq(&report.model, self.model()) {
            return None;
        }
        let now = |kind| {
            let found = findings.iter().find(|found| found.kind == kind);
            found.map_or(0, |found| found.count)
        };
        Some(Repaired {
            fixed: report
                .before
                .iter()
                .filter(|(kind, _)| *kind != ProblemKind::LoosePiece)
                .map(|&(kind, before)| (kind, before.saturating_sub(now(kind))))
                .filter(|&(_, fixed)| fixed > 0)
                .collect(),
            removed: report.removed,
            left: findings
                .iter()
                .filter(|found| found.kind.is_serious())
                .map(|found| found.count)
                .sum(),
        })
    }

    /// Returns false if there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let is_undone = self.history.undo();
        self.refresh();
        is_undone
    }

    /// Returns false if there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let is_redone = self.history.redo();
        self.refresh();
        is_redone
    }

    /// Brings everything else up to date with the model.
    fn refresh(&mut self) {
        // After undo and redo it is another model, so this only takes memory.
        self.rebuilt = None;
        self.preview = None;
        let model = self.history.model();
        if let Some(bounds) = model.bounds() {
            self.bounds = bounds;
        }
        self.view = Arc::new(ViewModel::new(model, self.bounds, Some(&self.view)));
        self.visible.resize(model.parts.len(), true);
    }
}

/// Which parts are shown after a split. A part that was split became several,
/// one after the other, which are shown as it was.
fn visible_after_split(old: &Model, new: &Model, visible: &[bool]) -> Vec<bool> {
    let mut shown = Vec::with_capacity(new.parts.len());
    let mut next = 0;
    for (index, part) in old.parts.iter().enumerate() {
        let is_visible = visible.get(index) != Some(&false);
        let Some(first) = new.parts.get(next) else {
            break;
        };
        shown.push(is_visible);
        next += 1;
        if Arc::ptr_eq(&first.mesh, &part.mesh) {
            continue;
        }
        // The new parts go on until the next old one, which is unchanged.
        let following = old.parts.get(index + 1);
        while let Some(new_part) = new.parts.get(next) {
            if following.is_some_and(|following| Arc::ptr_eq(&following.mesh, &new_part.mesh)) {
                break;
            }
            shown.push(is_visible);
            next += 1;
        }
    }
    shown
}

/// Which parts are shown after a cut. Each part that was cut became two, which
/// are shown as it was.
fn visible_after_cut(old: &Model, new: &Model, cut: &[usize], visible: &[bool]) -> Vec<bool> {
    let mut shown = Vec::with_capacity(new.parts.len());
    let mut next = new.parts.iter();
    for (index, part) in old.parts.iter().enumerate() {
        let is_visible = visible.get(index) != Some(&false);
        let Some(first) = next.next() else {
            break;
        };
        shown.push(is_visible);
        if cut.contains(&index) && !Arc::ptr_eq(&first.mesh, &part.mesh) {
            next.next();
            shown.push(is_visible);
        }
    }
    shown
}

/// True if a change left everything as it was.
fn is_same(old: &Model, new: &Model) -> bool {
    let mut parts = old.parts.iter().zip(&new.parts);
    parts.all(|(old, new)| {
        Arc::ptr_eq(&old.mesh, &new.mesh)
            && old.filament == new.filament
            && old.paint.as_ref().map(Arc::as_ptr) == new.paint.as_ref().map(Arc::as_ptr)
    })
}

pub struct Problem {
    pub title: String,
    pub explanation: String,
}

struct Opening {
    file_name: String,
    progress: Progress,
    result: Receiver<Result<OpenModel, String>>,
}

impl Drop for Opening {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

struct Saving {
    file_name: String,
    /// What is being saved. `None` if another file was opened since.
    model: Option<Arc<Model>>,
    progress: Progress,
    result: Receiver<Result<(), SaveError>>,
    thread: JoinHandle<()>,
}

#[derive(Default)]
pub struct Session {
    model: Option<OpenModel>,
    opening: Option<Opening>,
    saving: Option<Saving>,
    /// The name of the last copy, until the person closes the message.
    saved: Option<String>,
    problem: Option<Problem>,
}

impl Session {
    /// Starts opening a file in the background. `on_done` is called from
    /// another thread when [`Session::update`] has something to collect.
    ///
    /// The model that is already open stays until the new one is ready. If
    /// another file is still being opened, this one takes its place.
    pub fn open(&mut self, path: PathBuf, on_done: impl FnOnce() + Send + 'static) {
        let file_name = file_name(&path);
        let (sender, result) = channel();
        self.problem = None;
        self.saved = None;
        let progress = Progress::default();
        self.opening = Some(Opening {
            file_name: file_name.clone(),
            progress: progress.clone(),
            result,
        });
        thread::spawn(move || {
            // Runs even if opening panics, so the window is never left waiting.
            // Declared first so that the sender is already gone by then.
            let _done = OnDrop::new(on_done);
            let sender = sender;
            // The receiver is gone if another file was opened since.
            let _ = sender.send(prepare(&path, file_name, &progress));
        });
    }

    /// Starts saving a copy in the background. `on_done` works as it does for
    /// [`Session::open`]. Does nothing if a copy is already being saved.
    #[cfg(test)]
    pub fn save(
        &mut self,
        path: PathBuf,
        format: Format,
        may_replace: bool,
        keep: Option<Vec<bool>>,
        on_done: impl FnOnce() + Send + 'static,
    ) {
        self.save_as(path, format, may_replace, keep, false, on_done);
    }

    /// Works like [`Session::save`]. With `by_plate`, saves one file for
    /// each print plate, named after `path`.
    pub fn save_as(
        &mut self,
        path: PathBuf,
        format: Format,
        may_replace: bool,
        keep: Option<Vec<bool>>,
        by_plate: bool,
        on_done: impl FnOnce() + Send + 'static,
    ) {
        let Some(open) = &self.model else {
            return;
        };
        if self.saving.is_some() {
            return;
        }
        let mut model = Arc::clone(open.model());
        // Only some of the parts: the file then holds less than the model.
        let by_plate = by_plate
            && open
                .model()
                .plates
                .as_ref()
                .is_some_and(|plates| plates.count > 1);
        let is_part = keep.is_some() || by_plate;
        if let Some(keep) = keep {
            let mut some = Model::clone(&model);
            let mut index = 0;
            some.parts.retain(|_| {
                index += 1;
                keep.get(index - 1) != Some(&false)
            });
            model = Arc::new(some);
        }
        let (sender, result) = channel();
        self.problem = None;
        self.saved = None;
        let file_name = if by_plate {
            let count = model.plates.as_ref().map_or(1, |plates| plates.count);
            let [first, last] = [1, count].map(|plate| file_name(&plate_path(&path, plate)));
            text::plate_files(&first, &last)
        } else {
            file_name(&path)
        };
        let progress = Progress::default();
        let shown = progress.clone();
        let saved = Arc::clone(&model);
        let thread = thread::spawn(move || {
            let _done = OnDrop::new(on_done);
            let sender = sender;
            let result = if by_plate {
                save_plates(&model, &path, format, may_replace, &progress).map(drop)
            } else {
                save_copy_with(&model, &path, format, may_replace, &progress)
            };
            let _ = sender.send(result);
        });
        self.saving = Some(Saving {
            file_name,
            model: (!is_part).then_some(saved),
            progress: shown,
            result,
            thread,
        });
    }

    /// Waits until a copy that is being saved is finished.
    pub fn finish_saving(&mut self) {
        if let Some(saving) = self.saving.take() {
            let _ = saving.thread.join();
        }
    }

    fn update_saving(&mut self) {
        let Some(saving) = &mut self.saving else {
            return;
        };
        let result = match saving.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.problem = Some(Problem {
                    title: text::could_not_save(&saving.file_name),
                    explanation: text::ERROR_SAVE_UNEXPECTED.to_owned(),
                });
                self.saving = None;
                return;
            }
        };
        match result {
            Ok(()) => {
                self.saved = Some(saving.file_name.clone());
                if let (Some(open), Some(saved)) = (&mut self.model, saving.model.take()) {
                    open.in_file = saved;
                }
            }
            Err(SaveError::Cancelled) => {}
            Err(error) => {
                self.problem = Some(Problem {
                    title: text::could_not_save(&saving.file_name),
                    explanation: error.to_string(),
                });
            }
        }
        self.saving = None;
    }

    /// Collects finished results. Returns true if a new model is now open.
    pub fn update(&mut self) -> bool {
        self.update_saving();
        if let Some(model) = &mut self.model {
            model.update_check();
        }
        let Some(opening) = &self.opening else {
            return false;
        };
        let result = match opening.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(text::ERROR_UNEXPECTED.to_owned()),
        };
        let title = text::could_not_open(&opening.file_name);
        self.opening = None;
        match result {
            Ok(model) => {
                self.model = Some(model);
                if let Some(saving) = &mut self.saving {
                    saving.model = None;
                }
                true
            }
            Err(explanation) => {
                self.problem = Some(Problem { title, explanation });
                false
            }
        }
    }

    pub fn model(&self) -> Option<&OpenModel> {
        self.model.as_ref()
    }

    pub fn model_mut(&mut self) -> Option<&mut OpenModel> {
        self.model.as_mut()
    }

    /// The name of the file being opened, if there is one, and how far it is.
    pub fn opening(&self) -> Option<(&str, &Progress)> {
        let opening = self.opening.as_ref();
        opening.map(|opening| (opening.file_name.as_str(), &opening.progress))
    }

    /// Stops opening a file. The model that was open stays.
    pub fn cancel_opening(&mut self) {
        self.opening = None;
    }

    /// The name of the copy being saved, if there is one, and how far it is.
    /// Cancelling the progress stops it.
    pub fn saving(&self) -> Option<(&str, &Progress)> {
        let saving = self.saving.as_ref();
        saving.map(|saving| (saving.file_name.as_str(), &saving.progress))
    }

    /// The name of the copy that was just saved, if there is one.
    pub fn saved(&self) -> Option<&str> {
        self.saved.as_deref()
    }

    pub fn dismiss_saved(&mut self) {
        self.saved = None;
    }

    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    pub fn show_problem(&mut self, title: &str, explanation: String) {
        self.problem = Some(Problem {
            title: title.to_owned(),
            explanation,
        });
    }

    pub fn dismiss_problem(&mut self) {
        self.problem = None;
    }
}

/// Does something when it is dropped, also after a fault.
pub struct OnDrop<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> OnDrop<F> {
    pub fn new(action: F) -> Self {
        Self(Some(action))
    }
}

impl<F: FnOnce()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        if let Some(action) = self.0.take() {
            action();
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn prepare(path: &Path, file_name: String, progress: &Progress) -> Result<OpenModel, String> {
    let opened = open_file_with(path, &progress.part(0.0, 0.9));
    let opened = opened.map_err(|error: OpenError| error.to_string())?;
    let model = opened.model;
    let bounds = model
        .bounds()
        .ok_or_else(|| text::ERROR_UNEXPECTED.to_owned())?;
    let view = ViewModel::new(&model, bounds, None);

    if !viewport::can_show(&view) {
        return Err(text::ERROR_GRAPHICS_LIMIT.to_owned());
    }
    // The model still has to be drawn and checked. There is no way back from
    // running out of memory then.
    expect_memory(
        model
            .triangle_count()
            .saturating_mul(BYTES_FOR_EACH_TRIANGLE),
    )
    .map_err(|error| OpenError::Unreadable(error).to_string())?;
    let visible = vec![true; model.parts.len()];
    let history = History::new(model);
    Ok(OpenModel {
        file_name,
        folder: path.parent().unwrap_or(Path::new("")).to_owned(),
        bounds,
        view: Arc::new(view),
        visible,
        notes: opened.notes.iter().map(ToString::to_string).collect(),
        in_file: Arc::clone(history.model()),
        history,
        checked: Vec::new(),
        check: CheckState::Running(Progress::default()),
        checking: None,
        changing: None,
        report: None,
        rebuilt: None,
        preview: None,
        paint_preview: None,
        last_step: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use stowbench_engine::{Band, Filament, FilamentNumber, FillArea, Mesh, Part, Plane, Target};

    const TRIANGLE: &str = "solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 4 0 0\nvertex 0 3 0\nendloop\nendfacet\nendsolid a\n";

    fn file(name: &str, contents: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("stowbench-session-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        fs::write(&path, contents).unwrap();
        path
    }

    fn open_and_wait(session: &mut Session, path: PathBuf) -> bool {
        let (sender, done) = channel();
        session.open(path, move || sender.send(()).unwrap());
        assert!(session.opening().is_some());
        done.recv().unwrap();
        session.update()
    }

    #[test]
    fn a_problem_leaves_the_open_model_alone() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("good.stl", TRIANGLE)));
        assert!(!open_and_wait(&mut session, file("bad.stl", "")));

        assert_eq!(session.model().unwrap().file_name, "good.stl");
        assert_eq!(session.model().unwrap().bounds.size(), [4.0, 3.0, 0.0]);
        assert!(session.opening().is_none());
        assert!(session.problem().unwrap().title.contains("bad.stl"));

        // Opening something else clears the old message.
        assert!(open_and_wait(&mut session, file("next.stl", TRIANGLE)));
        assert!(session.problem().is_none());
        assert_eq!(session.model().unwrap().file_name, "next.stl");
    }

    fn save_and_wait(session: &mut Session, path: PathBuf, may_replace: bool) {
        let (sender, done) = channel();
        session.save(path, Format::Stl, may_replace, None, move || {
            sender.send(()).unwrap();
        });
        assert!(session.saving().is_some());
        done.recv().unwrap();
        session.update();
        assert!(session.saving().is_none());
    }

    /// A closed box, 10 mm on each side, as an STL file.
    fn cube() -> String {
        let corner = |bits: usize| [bits & 1, (bits >> 1) & 1, (bits >> 2) & 1].map(|bit| bit * 10);
        // Two triangles for each side, facing out
        let sides = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let mut text = String::from("solid cube\n");
        for [a, b, c, d] in sides {
            for triangle in [[a, b, c], [a, c, d]] {
                text += "facet normal 0 0 0\nouter loop\n";
                for at in triangle {
                    let [x, y, z] = corner(at);
                    text += &format!("vertex {x} {y} {z}\n");
                }
                text += "endloop\nendfacet\n";
            }
        }
        text + "endsolid cube\n"
    }

    #[test]
    fn the_parts_that_are_shown_can_be_saved_alone() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("cube.stl", &cube())));
        let model = session.model_mut().unwrap();
        let plane = Plane {
            point: [0.0, 0.0, 4.0],
            normal: [0.0, 0.0, 1.0],
        };
        change_and_wait(
            model,
            Command::Cut {
                plane,
                parts: vec![0],
            },
        );
        assert_eq!(model.model().parts.len(), 2);
        assert_eq!(model.visible, [true, true]);
        model.visible[1] = false;
        let target = file("top.3mf", "");
        let (sender, done) = channel();
        let format = Format::ThreeMf(None);
        session.save(
            target.clone(),
            format,
            true,
            Some(vec![true, false]),
            move || {
                sender.send(()).unwrap();
            },
        );
        done.recv().unwrap();
        session.update();
        assert!(session.problem().is_none());
        let saved = stowbench_engine::open_file(&target).unwrap().model;
        assert_eq!(saved.parts.len(), 1);
        let height = saved.bounds().unwrap().size()[2];
        assert!((height - 6.0).abs() < 1e-4, "{height}");
        // The whole model is not in a file yet.
        assert!(session.model().unwrap().is_changed());
    }

    #[test]
    fn says_whether_a_copy_was_saved() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("source.stl", TRIANGLE)));
        let target = file("target.stl", "precious");

        save_and_wait(&mut session, target.clone(), false);
        assert!(session.problem().unwrap().title.contains("target.stl"));
        assert!(session.saved().is_none());
        assert_eq!(fs::read(&target).unwrap(), b"precious");

        save_and_wait(&mut session, target.clone(), true);
        assert!(session.problem().is_none());
        assert_eq!(session.saved(), Some("target.stl"));
        // The open model is still the original.
        assert_eq!(session.model().unwrap().file_name, "source.stl");
        assert!(open_and_wait(&mut session, target));
        assert!(session.saved().is_none());
    }

    #[test]
    fn a_resized_model_is_what_gets_saved() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("small.stl", TRIANGLE)));
        let model = session.model_mut().unwrap();
        model.apply(Command::Resize([2.0; 3])).unwrap();
        assert_eq!(model.bounds.size(), [8.0, 6.0, 0.0]);
        let target = file("large.stl", "");
        save_and_wait(&mut session, target.clone(), true);

        let model = session.model_mut().unwrap();
        assert!(model.undo());
        assert_eq!(model.bounds.size(), [4.0, 3.0, 0.0]);
        assert!(model.redo());
        assert!(open_and_wait(&mut session, target));
        let model = session.model_mut().unwrap();
        assert_eq!(model.bounds.size(), [8.0, 6.0, 0.0]);
        // The history belongs to the model that was open before.
        assert!(!model.undo());
    }

    fn check_and_wait(model: &mut OpenModel) {
        let (sender, done) = channel();
        model.start_check(move || sender.send(()).unwrap());
        // Nothing runs if every mesh was checked before.
        if matches!(model.check_state(), CheckState::Running(_)) {
            done.recv().unwrap();
            model.update_check();
        }
    }

    #[test]
    fn a_paint_preview_is_applied_as_one_step() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("band.stl", TRIANGLE)));
        let model = session.model_mut().unwrap();
        let white = Filament {
            name: None,
            profile: None,
            color: [255; 3],
        };
        assert!(model.change_palette(PaletteChange::Add(vec![white.clone(), white]), 1));
        let bare = Arc::clone(model.model());
        let band = |from| {
            Command::Band(Band {
                from,
                to: 9.0,
                filament: FilamentNumber::new(2).unwrap(),
            })
        };
        // Above the model, it changes nothing.
        let above = band(5.0);
        model.show_paint(above.clone(), above.run(&bare).unwrap());
        assert!(!model.paint_preview().unwrap().changes());
        assert!(!model.apply_paint());

        let around = band(-1.0);
        model.show_paint(around.clone(), around.run(&bare).unwrap());
        assert_eq!(**model.model(), *bare);
        assert!(model.apply_paint());
        assert_ne!(**model.model(), *bare);
        assert!(model.paint_preview().is_none() && !model.apply_paint());
        // A preview of another model is of no use.
        model.show_paint(above.clone(), above.run(model.model()).unwrap());
        assert!(model.undo());
        assert_eq!(**model.model(), *bare);
        assert!(model.paint_preview().is_none() && !model.apply_paint());
    }

    #[test]
    fn a_brush_stroke_is_one_step() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("brush.stl", TRIANGLE)));
        let model = session.model_mut().unwrap();
        let white = Filament {
            name: None,
            profile: None,
            color: [255; 3],
        };
        assert!(model.change_palette(PaletteChange::Add(vec![white.clone(), white]), 1));
        let bare = Arc::clone(model.model());
        let surfaces = Surfaces::new(&bare, &Progress::default()).unwrap();
        let paint = |model: &mut OpenModel, step| {
            let mut stroke = Vec::new();
            for x in [0.5, 1.0, 1.5] {
                let eye = [x, 0.5, 9.0];
                let hit = surfaces.first_hit(model.model(), eye, [0.0, 0.0, -1.0], &[]);
                let hit = hit.unwrap();
                stroke.push(Dab {
                    hit,
                    from: stroke.last().map_or(hit.point, |last: &Dab| last.hit.point),
                    eye,
                    radius: 0.2,
                    filament: FilamentNumber::new(step as u16).unwrap(),
                });
                model.brush(&surfaces, &stroke, step);
            }
            Arc::clone(model.model())
        };
        let one = paint(model, 2);
        assert_ne!(one, bare);
        let two = paint(model, 1);
        assert_ne!(two, one);

        model.undo();
        assert_eq!(*model.model(), one);
        model.undo();
        assert_eq!(*model.model(), bare);
        model.redo();
        assert_eq!(*model.model(), one);
    }

    #[test]
    fn painting_is_undone_step_by_step() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("paint.stl", TRIANGLE)));
        let model = session.model_mut().unwrap();
        let filament = |green| Filament {
            name: None,
            profile: None,
            color: [255, green, 0],
        };
        let add = PaletteChange::Add(vec![filament(0), filament(1)]);
        assert!(model.change_palette(add, 1));
        // Dragging through colors is one step.
        let number = FilamentNumber::new(2).unwrap();
        for green in 2..9 {
            let filament = filament(green);
            model.change_palette(PaletteChange::Change { number, filament }, 2);
        }
        assert_eq!(model.model().palette[1].color, [255, 8, 0]);

        let fill = Command::Fill {
            target: Target {
                part: 0,
                triangle: 0,
                along: [0.3; 2],
            },
            filament: number,
            area: FillArea::Connected,
        };
        change_and_wait(model, fill.clone());
        assert!(model.model().uses(number));
        // It has that color now, so there is nothing more to undo.
        change_and_wait(model, fill);
        assert!(model.undo());
        assert!(!model.model().uses(number));
        assert_eq!(model.model().palette[1].color, [255, 8, 0]);
        assert!(model.undo());
        assert_eq!(model.model().palette[1].color, [255, 1, 0]);
        // After undo, the same step does not go on.
        let filament = filament(20);
        model.change_palette(PaletteChange::Change { number, filament }, 2);
        assert!(model.undo() && model.undo());
        assert!(model.model().palette.is_empty() && !model.is_changed());
        assert!(!model.undo());
    }

    fn repair_and_wait(model: &mut OpenModel) {
        change_and_wait(model, Command::Repair { remove: Vec::new() });
    }

    fn change_and_wait(model: &mut OpenModel, command: Command) {
        check_and_wait(model);
        let (sender, done) = channel();
        model.start_change(command, move || sender.send(()).unwrap());
        assert!(model.changing().is_some());
        done.recv().unwrap();
        assert_eq!(model.update_change(), Some(Ok(())));
        assert!(model.changing().is_none());
        check_and_wait(model);
    }

    #[test]
    fn a_rebuild_can_be_compared_until_it_is_undone() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/problems.stl");
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, path.into()));
        let model = session.model_mut().unwrap();
        let (old, old_view) = (Arc::clone(model.model()), Arc::clone(&model.view));
        let parts = vec![0];
        change_and_wait(model, Command::Rebuild { detail: 2.0, parts });
        let rebuilt = model.rebuilt().unwrap();
        assert!(Arc::ptr_eq(&rebuilt.old_view, &old_view) && !rebuilt.shows_old);
        assert_eq!(rebuilt.old_triangles, old.triangle_count());
        let CheckState::Done(findings) = model.check_state() else {
            panic!("the check is not done");
        };
        assert!(findings.iter().all(|found| !found.kind.is_serious()));

        assert!(model.undo());
        assert!(model.rebuilt().is_none());
        assert!(Arc::ptr_eq(model.model(), &old));
    }

    #[test]
    fn a_simpler_model_is_only_shown_until_it_is_applied() {
        let mut session = Session::default();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/problems.stl");
        assert!(open_and_wait(&mut session, path.into()));
        let model = session.model_mut().unwrap();
        let old = Arc::clone(model.model());
        let simplify = Command::Simplify(Amount::Change(0.05));
        change_and_wait(model, simplify.clone());
        assert!(Arc::ptr_eq(model.model(), &old) && !model.is_changed());
        let preview = model.preview().unwrap();
        let triangles = preview.triangles();
        assert!(triangles < old.triangle_count() && preview.moved <= 0.05);

        assert!(model.apply_preview());
        assert_eq!(model.model().triangle_count(), triangles);
        assert!(model.preview().is_none() && !model.apply_preview());
        assert_eq!(model.history.can_undo(), Some(&simplify));
        assert!(model.undo());
        assert!(Arc::ptr_eq(model.model(), &old));

        // A preview of another model is of no use.
        change_and_wait(model, simplify);
        model.apply(Command::Resize([2.0; 3])).unwrap();
        assert!(model.preview().is_none());
    }

    #[test]
    fn a_repair_says_what_it_did_until_it_is_undone() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/problems.stl");
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, path.into()));
        let model = session.model_mut().unwrap();
        let before = Arc::clone(model.model());
        repair_and_wait(model);
        let expected = Repaired {
            fixed: vec![
                (ProblemKind::Hole, 2),
                (ProblemKind::FlippedFace, 4),
                (ProblemKind::EmptyFace, 1),
            ],
            removed: 0,
            left: 1,
        };
        assert_eq!(model.repaired(), Some(expected));
        assert!(model.is_changed());

        // Doing it again changes nothing, so there is no second step.
        let after = Arc::clone(model.model());
        repair_and_wait(model);
        assert!(Arc::ptr_eq(model.model(), &after));
        assert_eq!(model.repaired().unwrap().fixed, []);

        // All of it is one step.
        model.undo();
        assert!(Arc::ptr_eq(model.model(), &before));
        assert_eq!(model.repaired(), None);
        assert_eq!(model.history.can_undo(), None);
    }

    #[test]
    fn a_cancelled_change_leaves_the_model_alone() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("calm.stl", TRIANGLE)));
        let model = session.model_mut().unwrap();
        let (sender, done) = channel();
        let repair = Command::Repair { remove: Vec::new() };
        model.start_change(repair, move || sender.send(()).unwrap());
        model.cancel_change();
        done.recv().unwrap();
        assert_eq!(model.update_change(), None);
        assert!(!model.is_changed());
    }

    #[test]
    fn knows_what_is_not_saved() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("plain.stl", TRIANGLE)));
        let is_changed = |session: &Session| session.model().unwrap().is_changed();
        let twice = Command::Resize([2.0; 3]);
        assert!(!is_changed(&session));
        session.model_mut().unwrap().apply(twice.clone()).unwrap();
        assert!(is_changed(&session));
        session.model_mut().unwrap().undo();
        assert!(!is_changed(&session));
        session.model_mut().unwrap().redo();
        assert!(is_changed(&session));

        // A copy that could not be saved changes nothing.
        let target = file("changed.stl", "precious");
        save_and_wait(&mut session, target.clone(), false);
        assert!(is_changed(&session));
        save_and_wait(&mut session, target.clone(), true);
        assert!(!is_changed(&session));
        // The copy is different from the model before the change.
        session.model_mut().unwrap().undo();
        assert!(is_changed(&session));
        session.model_mut().unwrap().redo();
        assert!(!is_changed(&session));

        // A change while the copy is being saved is not in it.
        let (sender, done) = channel();
        session.save(target.clone(), Format::Stl, true, None, move || {
            sender.send(()).unwrap();
        });
        session.model_mut().unwrap().apply(twice.clone()).unwrap();
        done.recv().unwrap();
        session.update();
        assert!(is_changed(&session));

        // A copy of the last model says nothing about the next one.
        let (sender, done) = channel();
        session.save(target, Format::Stl, true, None, move || {
            sender.send(()).unwrap();
        });
        done.recv().unwrap();
        session.open(file("later.stl", TRIANGLE), || {});
        while session.model().unwrap().file_name != "later.stl" {
            session.update();
        }
        session.update();
        assert!(!is_changed(&session));
    }

    #[test]
    fn a_check_covers_all_parts_and_outlives_a_resize() {
        let object = "o NAME\nv 0 0 0\nv 4 0 0\nv 0 3 0\nv 0 0 5\nf 1 2 4\nf 2 3 4\nf 3 1 4\n";
        let second = object.replace("NAME", "b").replace("f 1 2 4", "f 5 6 8");
        let second = second
            .replace("f 2 3 4", "f 6 7 8")
            .replace("f 3 1 4", "f 7 5 8");
        let both = object.replace("NAME", "a") + &second;
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("open.obj", &both)));
        let (sender, done) = channel();
        let model = session.model_mut().unwrap();
        assert!(matches!(model.check_state(), CheckState::Running(_)));
        model.start_check(move || sender.send(()).unwrap());
        done.recv().unwrap();
        session.update();

        let model = session.model_mut().unwrap();
        let CheckState::Done(findings) = model.check_state() else {
            panic!("the check is not done");
        };
        // Each is missing its bottom.
        assert_eq!(findings.len(), 1);
        assert_eq!(
            (findings[0].kind, findings[0].count),
            (ProblemKind::Hole, 2)
        );
        assert_eq!(findings[0].places[1].part, 1);
        assert_eq!(
            findings[0].places[1].place(ProblemKind::Hole).edges.len(),
            3
        );

        // Resizing doesn't change the mesh, so the result is there at once.
        model.apply(Command::Resize([2.0; 3])).unwrap();
        model.start_check(|| panic!("nothing had to be checked"));
        assert!(matches!(model.check_state(), CheckState::Done(found) if found.len() == 1));
    }

    #[test]
    fn a_check_can_be_skipped_and_started_again() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("skip.stl", TRIANGLE)));
        let model = session.model_mut().unwrap();
        // Too fast to stop in time, so stop it from the start.
        let mut skipped = false;
        for _ in 0..1000 {
            let (sender, done) = channel();
            model.checked.clear();
            model.start_check(move || sender.send(()).unwrap());
            if let CheckState::Running(progress) = model.check_state() {
                progress.cancel();
            }
            done.recv().unwrap();
            model.update_check();
            if matches!(
                model.check_state(),
                CheckState::Stopped(text::CHECK_SKIPPED)
            ) {
                skipped = true;
                break;
            }
        }
        assert!(skipped);

        let (sender, done) = channel();
        model.start_check(move || sender.send(()).unwrap());
        done.recv().unwrap();
        model.update_check();
        assert!(matches!(model.check_state(), CheckState::Done(_)));
    }

    #[test]
    fn cancelling_keeps_the_open_model() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("kept.stl", TRIANGLE)));
        let (sender, done) = channel();
        session.open(file("other.stl", TRIANGLE), move || {
            sender.send(()).unwrap();
        });
        session.cancel_opening();
        done.recv().unwrap();
        assert!(!session.update());
        assert!(session.opening().is_none() && session.problem().is_none());
        assert_eq!(session.model().unwrap().file_name, "kept.stl");
    }

    #[test]
    fn closing_waits_for_the_copy() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("closing.stl", TRIANGLE)));
        let target = file("closing copy.stl", "old");
        session.save(target.clone(), Format::Stl, true, None, || {});
        session.finish_saving();
        assert_eq!(fs::read(target).unwrap().len(), 134);
    }

    #[test]
    fn the_parts_of_a_split_part_are_shown_as_it_was() {
        let ring = Model::ring(1_000);
        let part = |mesh: &Arc<Mesh>| Part {
            mesh: Arc::clone(mesh),
            ..ring.parts[0].clone()
        };
        let mesh = |_| Arc::new((*ring.parts[0].mesh).clone());
        let [a, b, c, a1, a2, c1, c2, c3] = [0; 8].map(mesh);
        let old = Model {
            parts: vec![part(&a), part(&b), part(&c)],
            ..ring.clone()
        };
        // The first and last were split, the middle one was not.
        let new = Model {
            parts: [&a1, &a2, &b, &c1, &c2, &c3].map(part).to_vec(),
            ..ring.clone()
        };
        let shown = visible_after_split(&old, &new, &[false, true, true]);
        assert_eq!(shown, [false, false, true, true, true, true]);
    }

    #[test]
    fn the_last_file_asked_for_wins() {
        let mut session = Session::default();
        session.open(file("first.stl", TRIANGLE), || {});
        assert!(open_and_wait(&mut session, file("second.stl", TRIANGLE)));
        assert_eq!(session.model().unwrap().file_name, "second.stl");
        assert!(!session.update());
    }
}
