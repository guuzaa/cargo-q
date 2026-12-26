use crate::process::{self, Termination};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The first thing that went wrong, kept for the final report.
pub(crate) enum Failure {
    Exit(i32),
    Spawn(io::Error),
}

/// The first failure seen while running a list of routines.
///
/// Both strategies share this: the parallel one records into it from several
/// worker threads, and the sequential one uses the same type without ever
/// contending for the lock. "First" means the first *reported*, which in
/// parallel mode is not necessarily the first in command-line order.
#[derive(Default)]
pub(crate) struct Report {
    failure: Mutex<Option<Failure>>,
    stop: AtomicBool,
}

impl Report {
    fn lock(&self) -> MutexGuard<'_, Option<Failure>> {
        self.failure.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep the first error for the shell. A later spawn error still
    /// stops the queue, even when an earlier child failed under -k.
    pub(crate) fn record(&self, failure: Failure, keep_going: bool) {
        let mut first = self.lock();
        if !keep_going || matches!(failure, Failure::Spawn(_)) {
            self.stop.store(true, Ordering::Release);
        }
        first.get_or_insert(failure);
    }

    pub(crate) fn should_stop(&self) -> bool {
        self.stop.load(Ordering::Acquire) || process::was_interrupted()
    }

    /// The outcome to hand back to the caller.
    ///
    /// An interrupt outranks a failure: a command killed by Ctrl-C also leaves
    /// a non-zero status behind, but what the user asked for was to stop.
    pub(crate) fn outcome(&self) -> io::Result<Termination> {
        if process::was_interrupted() {
            return Ok(Termination::Interrupted);
        }
        match self.lock().take() {
            Some(Failure::Exit(code)) => Ok(Termination::Failure(code)),
            Some(Failure::Spawn(e)) => Err(e),
            None => Ok(Termination::Success),
        }
    }
}
