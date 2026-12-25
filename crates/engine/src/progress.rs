//! How far a slow job is, and a way to stop it.

use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::open::OpenError;

/// Shared between the thread that does a job and the one that shows it.
#[derive(Clone, Debug)]
pub struct Progress {
    state: Arc<State>,
    /// The part of the whole job that this is about.
    from: f32,
    to: f32,
}

#[derive(Debug, Default)]
struct State {
    /// In thousandths.
    share: AtomicU32,
    is_cancelled: AtomicBool,
}

/// The person asked to stop.
#[derive(Debug)]
pub(crate) struct Cancelled;

impl Default for Progress {
    fn default() -> Self {
        Self {
            state: Arc::default(),
            from: 0.0,
            to: 1.0,
        }
    }
}

impl Progress {
    /// How much of the whole job is done, from 0 to 1. This is an estimate.
    pub fn share(&self) -> f32 {
        self.state.share.load(Ordering::Relaxed) as f32 / 1000.0
    }

    /// Asks the job to stop. It does so within a moment, and then says that it
    /// was cancelled.
    pub fn cancel(&self) {
        self.state.is_cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.state.is_cancelled.load(Ordering::Relaxed)
    }

    /// For one step of the job, which goes from one share of it to another.
    pub fn part(&self, from: f32, to: f32) -> Self {
        let length = self.to - self.from;
        Self {
            state: Arc::clone(&self.state),
            from: self.from + length * from,
            to: self.from + length * to,
        }
    }

    /// Says how far this step is. Call it often, but not for every triangle.
    pub(crate) fn at(&self, done: usize, total: usize) -> Result<(), Cancelled> {
        if self.is_cancelled() {
            return Err(Cancelled);
        }
        let share = (done as f32 / total.max(1) as f32).min(1.0);
        let share = self.from + (self.to - self.from) * share;
        // Totals can be guesses, but it should never seem to go back.
        let share = (share * 1000.0) as u32;
        self.state.share.fetch_max(share, Ordering::Relaxed);
        Ok(())
    }

    /// Calls [`Progress::at`] for a few of the steps of a long loop.
    pub(crate) fn step(&self, index: usize, total: usize) -> Result<(), Cancelled> {
        if index.is_multiple_of(1 << 14) {
            self.at(index, total)
        } else {
            Ok(())
        }
    }
}

impl From<Cancelled> for OpenError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl From<Cancelled> for io::Error {
    fn from(_: Cancelled) -> Self {
        Self::other("cancelled")
    }
}

/// Counts the bytes that go through, and stops when the job is cancelled.
pub(crate) struct Watched<T> {
    inner: T,
    progress: Progress,
    done: usize,
    total: usize,
}

impl<T> Watched<T> {
    pub fn new(inner: T, progress: Progress, total: usize) -> Self {
        Self {
            inner,
            progress,
            done: 0,
            total,
        }
    }

    pub fn into_inner(self) -> T {
        self.inner
    }

    fn add(&mut self, count: usize) -> io::Result<usize> {
        self.done += count;
        self.progress.at(self.done, self.total)?;
        Ok(count)
    }
}

impl<T: Read> Read for Watched<T> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buffer)?;
        self.add(count)
    }
}

impl<T: Write> Write for Watched<T> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = self.inner.write(bytes)?;
        self.add(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<T: Seek> Seek for Watched<T> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}

/// Fails if this much memory is not free. A program that runs out in the middle
/// of its work is stopped by the system, so find out before starting.
pub fn expect_memory(bytes: usize) -> io::Result<()> {
    Vec::<u8>::new()
        .try_reserve_exact(bytes)
        .map_err(|_| io::ErrorKind::OutOfMemory.into())
}
