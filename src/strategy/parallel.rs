use super::{num_cpus, run_one, Report, Sequential, Strategy};
use crate::options::Options;
use crate::process::{self, Termination};
use crate::progress::Progress;
use crate::routine::Routine;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

pub struct Parallel;

impl Strategy for Parallel {
    /// Run every routine at once, as far as the worker count allows.
    ///
    /// Stopping early can only mean "start nothing more": a command that is
    /// already running is left to finish, since killing it would leave a
    /// half-written target directory behind. With more routines than workers,
    /// a failure therefore still skips whatever is left in the queue.
    fn execute(
        &self,
        routines: &[Routine],
        progress: &Arc<dyn Progress>,
        options: Options,
    ) -> io::Result<Termination> {
        if routines.len() <= 1 {
            return Sequential.execute(routines, progress, options);
        }

        // The caller can run one worker instead of waiting for the others.
        let report = Report::default();
        let workers = routines.len().min(num_cpus());
        let next = AtomicUsize::new(0);
        let worker = || loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= routines.len() {
                break;
            }
            if process::was_interrupted() || (!options.keep_going && report.failed()) {
                next.store(routines.len(), Ordering::Relaxed);
                break;
            }
            run_one(i, &routines[i], progress.as_ref(), options, &report);
        };
        std::thread::scope(|s| {
            for _ in 1..workers {
                s.spawn(worker);
            }
            worker();
        });

        report.outcome()
    }
}
