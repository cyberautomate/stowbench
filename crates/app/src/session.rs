//! What is open, what is being opened, and what went wrong.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use stowbench_engine::{Bounds, Filament, open_file};

use crate::text;
use crate::viewport::ViewModel;

/// A model that is open, with what the panels and the 3D view need from it.
pub struct OpenModel {
    pub file_name: String,
    pub triangle_count: usize,
    pub bounds: Bounds,
    pub palette: Vec<Filament>,
    pub part_names: Vec<String>,
    /// Whether each part is shown in the 3D view.
    pub visible: Vec<bool>,
    /// What the person should know about how the file was opened.
    pub notes: Vec<String>,
    pub view: Arc<ViewModel>,
}

pub struct Problem {
    pub title: String,
    pub explanation: String,
}

struct Opening {
    file_name: String,
    result: Receiver<Result<OpenModel, String>>,
}

#[derive(Default)]
pub struct Session {
    model: Option<OpenModel>,
    opening: Option<Opening>,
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

    /// Collects a finished result. Returns true if a new model is now open.
    pub fn update(&mut self) -> bool {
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
        triangle_count: model.triangle_count(),
        bounds,
        view: Arc::new(ViewModel::new(&model, bounds)),
        palette: model.palette,
        visible: vec![true; model.parts.len()],
        part_names: model.parts.into_iter().map(|part| part.name).collect(),
        notes: opened.notes.iter().map(ToString::to_string).collect(),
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

    #[test]
    fn the_last_file_asked_for_wins() {
        let mut session = Session::default();
        session.open(file("first.stl", TRIANGLE), || {});
        assert!(open_and_wait(&mut session, file("second.stl", TRIANGLE)));
        assert_eq!(session.model().unwrap().file_name, "second.stl");
        assert!(!session.update());
    }
}
