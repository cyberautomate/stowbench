//! Shares work between the processor cores.

use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use crate::progress::{Cancelled, Progress};

/// How much work a thread takes at a time.
const BATCH: usize = 1 << 12;

/// Works out something for every number below `count`, on all processor cores.
pub(crate) fn in_parallel<T: Send>(
    count: usize,
    progress: &Progress,
    work: impl Fn(usize) -> T + Sync,
) -> Result<Vec<T>, Cancelled> {
    let batches = batches_in_parallel(count, progress, |range| {
        range.map(&work).collect::<Vec<T>>()
    })?;
    let mut all = Vec::with_capacity(count);
    for batch in batches {
        all.extend(batch);
    }
    Ok(all)
}

/// Does the same with a stretch of numbers at a time, for work that can use
/// what it found out about the number before.
pub(crate) fn batches_in_parallel<T: Send>(
    count: usize,
    progress: &Progress,
    work: impl Fn(Range<usize>) -> T + Sync,
) -> Result<Vec<T>, Cancelled> {
    let batches = count.div_ceil(BATCH);
    let next = AtomicUsize::new(0);
    let run = || {
        let mut done = Vec::new();
        loop {
            let batch = next.fetch_add(1, Ordering::Relaxed);
            if batch >= batches {
                return Ok(done);
            }
            progress.at(batch, batches)?;
            let range = batch * BATCH..((batch + 1) * BATCH).min(count);
            done.push((batch, work(range)));
        }
    };
    let cores = thread::available_parallelism().map_or(1, usize::from);
    let mut done = thread::scope(|scope| {
        let others: Vec<_> = (1..cores.min(batches)).map(|_| scope.spawn(run)).collect();
        let mut all = run()?;
        for other in others {
            match other.join() {
                Ok(done) => all.extend(done?),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        Ok(all)
    })?;
    done.sort_unstable_by_key(|(batch, _)| *batch);
    Ok(done.into_iter().map(|(_, result)| result).collect())
}
