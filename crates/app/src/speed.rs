//! The speed test: opens a large model the usual way, turns it for a few
//! seconds, and says how smooth that was.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};
use stowbench_engine::{Format, Model, save_copy};

use crate::text::{self, SpeedReport};

/// Starts the app with a speed test.
pub const ARGUMENT: &str = "--speed-test";
/// The size that StowBench promises to handle smoothly.
const TRIANGLES: usize = 2_000_000;
const TURNING: Duration = Duration::from_secs(5);
/// The first few pictures also send the model to the graphics card.
const WARM_UP: usize = 5;

pub struct SpeedTest {
    stage: Stage,
    graphics: String,
    opening: Duration,
    check: Duration,
}

enum Stage {
    /// Waiting for a large model to be made.
    Preparing(Receiver<Result<Source, String>>),
    Opening {
        since: Instant,
        /// Kept until the file has been read.
        _source: Source,
    },
    Checking {
        since: Instant,
    },
    Turning {
        since: Instant,
        frames: Vec<Instant>,
    },
    Done(String),
}

enum Source {
    /// The person's own file.
    Theirs(PathBuf),
    Made(Temporary),
}

/// A file that is removed when it is no longer needed.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// How the rest of the app is doing.
pub struct Now {
    pub is_opening: bool,
    pub is_checking: bool,
    pub triangles: Option<usize>,
    /// The size of the 3D view, in dots on the screen.
    pub view: [f32; 2],
}

/// What the rest of the app has to do for the test.
#[derive(Default)]
pub struct Wanted {
    pub open: Option<PathBuf>,
    /// How far to turn the model, in seconds of turning.
    pub turn: f32,
}

impl SpeedTest {
    /// Tests with this file, or with a model made for it.
    pub fn new(file: Option<PathBuf>, graphics: String, context: &egui::Context) -> Self {
        let (sender, prepared) = channel();
        if let Some(file) = file {
            let _ = sender.send(Ok(Source::Theirs(file)));
        } else {
            let context = context.clone();
            std::thread::spawn(move || {
                let name = format!("stowbench-speed-test-{}.stl", std::process::id());
                let path = std::env::temp_dir().join(name);
                let result = save_copy(&Model::ring(TRIANGLES), &path, Format::Stl, true);
                let result = result.map(|()| Source::Made(Temporary(path)));
                let _ = sender.send(result.map_err(|error| error.to_string()));
                context.request_repaint();
            });
        }
        Self {
            stage: Stage::Preparing(prepared),
            graphics,
            opening: Duration::ZERO,
            check: Duration::ZERO,
        }
    }

    /// Call this once for every picture.
    pub fn update(&mut self, now: &Now) -> Wanted {
        let mut wanted = Wanted::default();
        let time = Instant::now();
        match &mut self.stage {
            Stage::Preparing(prepared) => match prepared.try_recv() {
                Ok(Ok(source)) => {
                    wanted.open = Some(match &source {
                        Source::Theirs(path) | Source::Made(Temporary(path)) => path.clone(),
                    });
                    self.stage = Stage::Opening {
                        since: time,
                        _source: source,
                    };
                }
                Ok(Err(problem)) => self.stage = Stage::Done(problem),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.stage = Stage::Done(text::SPEED_FAILED.to_owned());
                }
            },
            Stage::Opening { since, .. } if !now.is_opening => {
                self.opening = time - *since;
                self.stage = if now.triangles.is_some() {
                    Stage::Checking { since: time }
                } else {
                    Stage::Done(text::SPEED_FAILED.to_owned())
                };
            }
            Stage::Checking { since } if !now.is_checking => {
                self.check = time - *since;
                self.stage = Stage::Turning {
                    since: time,
                    frames: Vec::new(),
                };
            }
            Stage::Turning { since, frames } => {
                let last = frames.last().copied().unwrap_or(*since);
                wanted.turn = (time - last).as_secs_f32();
                frames.push(time);
                // A very slow computer still has to draw a few.
                if time - *since > TURNING && frames.len() > WARM_UP + 5 {
                    let (average, slowest) = smoothness(&frames[WARM_UP..]);
                    let report = text::speed_report(&SpeedReport {
                        triangles: now.triangles.unwrap_or_default(),
                        opening: self.opening,
                        check: self.check,
                        average,
                        slowest,
                        view: now.view,
                        graphics: &self.graphics,
                    });
                    // For scripts. There is nobody to tell if this fails.
                    let _ = writeln!(std::io::stdout(), "{report}");
                    self.stage = Stage::Done(report);
                }
            }
            Stage::Opening { .. } | Stage::Checking { .. } | Stage::Done(_) => {}
        }
        wanted
    }

    /// True if the next picture is needed at once.
    pub fn is_running(&self) -> bool {
        !matches!(self.stage, Stage::Done(_))
    }

    /// Returns true if the person is done with it.
    pub fn show(&self, ui: &mut egui::Ui) -> bool {
        ui.label(RichText::new(text::SPEED_TITLE).heading());
        let Stage::Done(report) = &self.stage else {
            ui.label(match self.stage {
                Stage::Preparing(_) => text::SPEED_PREPARING,
                Stage::Turning { .. } => text::SPEED_TURNING,
                _ => text::SPEED_OPENING,
            });
            return false;
        };
        ui.label(report);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(text::SPEED_COPY).clicked() {
                ui.ctx().copy_text(report.clone());
            }
            ui.button(text::DISMISS).clicked()
        })
        .inner
    }
}

/// The average number of pictures in a second, and what it comes to in the
/// slowest twentieth of them.
fn smoothness(frames: &[Instant]) -> (f64, f64) {
    let mut lengths: Vec<f64> = frames
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).as_secs_f64())
        .collect();
    lengths.sort_by(|a, b| b.total_cmp(a));
    let rate = |lengths: &[f64]| lengths.len() as f64 / lengths.iter().sum::<f64>();
    let slowest = lengths.len().div_ceil(20);
    (rate(&lengths), rate(&lengths[..slowest]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothness_shows_the_slow_moments() {
        // 95 fast pictures and 5 slow ones.
        let start = Instant::now();
        let mut frames = vec![start];
        for index in 0..100 {
            let length = if index % 20 == 0 { 100 } else { 10 };
            frames.push(*frames.last().unwrap() + Duration::from_millis(length));
        }
        let (average, slowest) = smoothness(&frames);
        assert!((average - 100.0 / 1.45).abs() < 0.01, "{average}");
        assert!((slowest - 10.0).abs() < 0.01, "{slowest}");
    }
}
