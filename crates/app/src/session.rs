//! What is open, what is being opened, and what went wrong.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::{self, JoinHandle};

use stowbench_engine::{
    Bounds, Command, EditError, Format, History, Mesh, MeshCheck, Model, Place, ProblemKind,
    open_file, save_copy,
};

use crate::text;
use crate::viewport::ViewModel;

/// A model that is open, with what the panels and the 3D view need from it.
pub struct OpenModel {
    pub file_name: String,
    pub bounds: Bounds,
    /// The folder the file is in.
    pub folder: PathBuf,
    pub history: History,
    /// Whether each part is shown in the 3D view.
    pub visible: Vec<bool>,
    /// What the person should know about how the file was opened.
    pub notes: Vec<String>,
    pub view: Arc<ViewModel>,
    /// The result for every mesh that was checked, also for those that are
    /// only in the history.
    checked: Vec<Checked>,
    check: CheckState,
    checking: Option<Receiver<Checked>>,
}

type Checked = (Arc<Mesh>, Arc<MeshCheck>);

pub enum CheckState {
    Running,
    Failed,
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
        self.check = CheckState::Running;
        let (sender, checking) = channel();
        self.checking = Some(checking);
        thread::spawn(move || {
            let _done = OnDrop(Some(on_done));
            let sender = sender;
            for mesh in wanted {
                let check = Arc::new(MeshCheck::of(&mesh));
                // Stop if the model was closed or changed.
                if sender.send((mesh, check)).is_err() {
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
            match checking.try_recv() {
                Ok(checked) => self.checked.push(checked),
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
            self.check = CheckState::Failed;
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
        let model = self.history.model();
        if let Some(bounds) = model.bounds() {
            self.bounds = bounds;
        }
        self.view = Arc::new(ViewModel::new(model, self.bounds, Some(&self.view)));
        self.visible.resize(model.parts.len(), true);
    }
}

pub struct Problem {
    pub title: String,
    pub explanation: String,
}

struct Opening {
    file_name: String,
    result: Receiver<Result<OpenModel, String>>,
}

struct Saving {
    file_name: String,
    result: Receiver<Result<(), String>>,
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
        self.opening = Some(Opening {
            file_name: file_name.clone(),
            result,
        });
        thread::spawn(move || {
            // Runs even if opening panics, so the window is never left waiting.
            // Declared first so that the sender is already gone by then.
            let _done = OnDrop(Some(on_done));
            let sender = sender;
            // The receiver is gone if another file was opened since.
            let _ = sender.send(prepare(&path, file_name));
        });
    }

    /// Starts saving a copy in the background. `on_done` works as it does for
    /// [`Session::open`]. Does nothing if a copy is already being saved.
    pub fn save(
        &mut self,
        path: PathBuf,
        format: Format,
        may_replace: bool,
        on_done: impl FnOnce() + Send + 'static,
    ) {
        let Some(open) = &self.model else {
            return;
        };
        if self.saving.is_some() {
            return;
        }
        let model = Arc::clone(open.model());
        let (sender, result) = channel();
        self.problem = None;
        self.saved = None;
        let file_name = file_name(&path);
        let thread = thread::spawn(move || {
            let _done = OnDrop(Some(on_done));
            let sender = sender;
            let result = save_copy(&model, &path, format, may_replace);
            let _ = sender.send(result.map_err(|error| error.to_string()));
        });
        self.saving = Some(Saving {
            file_name,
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
        let Some(saving) = &self.saving else {
            return;
        };
        let result = match saving.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(text::ERROR_SAVE_UNEXPECTED.to_owned()),
        };
        match result {
            Ok(()) => self.saved = Some(saving.file_name.clone()),
            Err(explanation) => {
                self.problem = Some(Problem {
                    title: text::could_not_save(&saving.file_name),
                    explanation,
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

    /// The name of the file being opened, if there is one.
    pub fn opening(&self) -> Option<&str> {
        self.opening.as_ref().map(|o| o.file_name.as_str())
    }

    /// The name of the copy being saved, if there is one.
    pub fn saving(&self) -> Option<&str> {
        self.saving.as_ref().map(|s| s.file_name.as_str())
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

    pub fn dismiss_problem(&mut self) {
        self.problem = None;
    }
}

struct OnDrop<F: FnOnce()>(Option<F>);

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

fn prepare(path: &Path, file_name: String) -> Result<OpenModel, String> {
    let opened = open_file(path).map_err(|error| error.to_string())?;
    let model = opened.model;
    let bounds = model
        .bounds()
        .ok_or_else(|| text::ERROR_UNEXPECTED.to_owned())?;
    Ok(OpenModel {
        file_name,
        folder: path.parent().unwrap_or(Path::new("")).to_owned(),
        bounds,
        view: Arc::new(ViewModel::new(&model, bounds, None)),
        visible: vec![true; model.parts.len()],
        notes: opened.notes.iter().map(ToString::to_string).collect(),
        history: History::new(model),
        checked: Vec::new(),
        check: CheckState::Running,
        checking: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
        session.save(path, Format::Stl, may_replace, move || {
            sender.send(()).unwrap();
        });
        assert!(session.saving().is_some());
        done.recv().unwrap();
        session.update();
        assert!(session.saving().is_none());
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
        assert!(matches!(model.check_state(), CheckState::Running));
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
    fn closing_waits_for_the_copy() {
        let mut session = Session::default();
        assert!(open_and_wait(&mut session, file("closing.stl", TRIANGLE)));
        let target = file("closing copy.stl", "old");
        session.save(target.clone(), Format::Stl, true, || {});
        session.finish_saving();
        assert_eq!(fs::read(target).unwrap().len(), 134);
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
