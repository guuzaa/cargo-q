//! Progress reporting for a "dumb" console, without any overprinting.

use super::{append_stream, Colored, Completion, Progress, RunReport, Tail};
use std::io::{self, Write};
use std::sync::Mutex;

/// Progress implementation for "dumb" console, without any overprinting.
pub struct ConsoleProgress {
    verbose: bool,
    state: Mutex<RunReport>,
    outputs: Vec<Mutex<Tail>>,
}

impl ConsoleProgress {
    pub fn new(total: usize, slots: usize, verbose: bool, timings: bool) -> Self {
        Self {
            verbose,
            state: Mutex::new(RunReport::new(total, slots, timings)),
            outputs: (0..slots).map(|_| Mutex::new(Tail::new())).collect(),
        }
    }
}

impl Progress for ConsoleProgress {
    fn task_started(&self, id: usize, cmd: &str) {
        let mut state = self.state.lock().unwrap();
        state.start(id);
        // Progress is best effort. A closed reader must not mask the
        // command's exit code or poison the report lock.
        let _ = writeln!(
            io::stdout().lock(),
            "{} {}",
            format!("[{}/{}]", state.started, state.total).bold(),
            cmd
        );
    }

    fn task_output(&self, id: usize, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        if self.verbose {
            let mut out = io::stdout().lock();
            let _ = out.write_all(data);
            let _ = out.flush();
            return;
        }
        if let Some(buf) = self.outputs.get(id) {
            buf.lock().unwrap().push(data);
        }
    }

    fn task_finished(&self, id: usize, cmd: &str, success: bool, code: Option<i32>) {
        self.complete(id, cmd, Completion::finished(success, code));
    }

    fn task_interrupted(&self, id: usize, cmd: &str) {
        self.complete(id, cmd, Completion::Interrupted);
    }
}

impl ConsoleProgress {
    fn complete(&self, id: usize, cmd: &str, result: Completion) {
        let heading = self.state.lock().unwrap().finish(id, cmd, result);
        let Some(head) = heading else {
            if let Some(buf) = self.outputs.get(id) {
                buf.lock().unwrap().clear();
            }
            return;
        };

        if self.verbose {
            let _ = writeln!(io::stdout().lock(), "{head}");
            return;
        }

        let tail = self
            .outputs
            .get(id)
            .map_or_else(Tail::new, |buf| buf.lock().unwrap().take());
        let mut buf = Vec::with_capacity(head.len() + 32);
        append_stream(&mut buf, head.as_bytes());
        tail.append_to(&mut buf);
        let _ = write!(io::stdout().lock(), "{}", String::from_utf8_lossy(&buf));
    }
}

impl Drop for ConsoleProgress {
    fn drop(&mut self) {
        self.state.lock().unwrap().print();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::Progress;

    impl ConsoleProgress {
        fn success_count(&self) -> usize {
            self.state.lock().unwrap().succeeded
        }

        fn total(&self) -> usize {
            self.state.lock().unwrap().total
        }
    }

    #[test]
    fn tracks_count() {
        let progress = ConsoleProgress::new(4, 4, false, false);
        assert_eq!(progress.success_count(), 0);
        assert_eq!(progress.total(), 4);

        progress.task_started(0, "check");
        progress.task_finished(0, "check", true, None);
        assert_eq!(progress.success_count(), 1);

        progress.task_started(1, "test");
        progress.task_finished(1, "test", true, None);
        assert_eq!(progress.success_count(), 2);

        progress.task_started(2, "run");
        progress.task_finished(2, "run", true, None);
        assert_eq!(progress.success_count(), 3);

        progress.task_started(3, "fmt");
        progress.task_output(3, b"error");
        progress.task_finished(3, "fmt", false, Some(101));
        assert_eq!(progress.success_count(), 3);
    }

    /// A repeated run reuses the slots of the list, so a slot must be empty
    /// again by the time the next round reaches it.
    #[test]
    fn a_slot_is_empty_again_after_a_command_finished() {
        let progress = ConsoleProgress::new(2, 2, false, false);

        progress.task_started(0, "check");
        progress.task_output(0, b"some output");
        progress.task_finished(0, "check", true, None);

        let mut buf = Vec::new();
        progress.outputs[0].lock().unwrap().append_to(&mut buf);
        assert!(buf.is_empty(), "the slot kept the output of the last round");
    }
}
