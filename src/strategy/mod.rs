//! Native execution strategies for a list of parsed routines.

mod parallel;
mod repeat;
mod report;
mod sequential;

pub use parallel::Parallel;
pub use repeat::Repeat;
pub use sequential::Sequential;

use crate::options::Options;
use crate::process::{self, Termination};
use crate::progress::Progress;
use crate::routine::Routine;
use report::{Failure, Report};
use std::io;
use std::sync::Arc;
use std::thread;

const MAX_THREADS: usize = 8;

/// Available parallelism, with a fallback if the host cannot report it.
#[inline]
#[must_use]
pub fn num_cpus() -> usize {
    thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(MAX_THREADS)
}

/// Schedule routines and report progress to a shared observer.
pub trait Strategy {
    /// Run every routine and report the first failure, so callers can turn a
    /// failed command into a non-zero exit status.
    ///
    /// A strategy decides only *when* each routine runs; reporting progress
    /// and deciding whether to keep going are shared.
    fn execute(
        &self,
        routines: &[Routine],
        progress: &Arc<dyn Progress>,
        options: Options,
    ) -> io::Result<Termination>;
}

/// Run the routines one after another.
///
/// The routine's place in the list is its progress slot, so a list that is
/// run more than once keeps every round in the same slots: the rounds run
/// one after another, and only one round is live at a time.
///
/// Returns whether the caller may run more routines: a failure without
/// `--keep-going`, an interrupt, or a command that could not be started
/// ends the run.
pub(crate) fn run_list(
    routines: &[Routine],
    progress: &dyn Progress,
    options: Options,
    report: &Report,
) -> bool {
    for (id, routine) in routines.iter().enumerate() {
        if process::was_interrupted() {
            return false;
        }
        if !run_one(id, routine, progress, options, report) {
            return false;
        }
    }
    true
}

/// Run one routine, reporting progress and recording the first failure.
///
/// Returns `false` when the rest of the list must not be started: an
/// interrupt, a failed spawn, or — unless `keep_going` was asked for — a
/// command that exited non-zero.
pub(crate) fn run_one(
    id: usize,
    routine: &Routine,
    progress: &dyn Progress,
    options: Options,
    report: &Report,
) -> bool {
    let cmd = routine.to_string();
    progress.task_started(id, &cmd);

    // The exit code travels with the report: the process status only carries
    // the first failure's, and with `--keep-going` there can be several.
    let on_output = |data: &[u8]| progress.task_output(id, data);
    let (success, code) = match routine.run(options.verbose, options.fancy, on_output) {
        Ok(Termination::Success) => (true, None),
        Ok(Termination::Failure(code)) => {
            report.record(Failure::Exit(code), options.keep_going);
            (false, Some(code))
        }
        Ok(Termination::Interrupted) => {
            progress.task_interrupted(id, &cmd);
            return false;
        }
        Err(e) => {
            let message = e.to_string();
            report.record(Failure::Spawn(e), options.keep_going);
            progress.task_output(id, message.as_bytes());
            (false, None)
        }
    };

    progress.task_finished(id, &cmd, success, code);
    !report.should_stop()
}
