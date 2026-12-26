//! How a list of routines should be run.
//!
//! This is plain data with no dependencies on the executor, the strategies,
//! or the progress reporter. Those layers all read it, so it lives on its own
//! to keep them from depending on each other.

/// How a list of routines should be run.
///
/// Grouped into one value so that adding a knob does not add another `bool`
/// to every layer between the CLI and a strategy.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Let commands inherit this process's stdio instead of capturing it.
    ///
    /// Ignored when `parallel` is set: the TTY cannot be shared, so the run
    /// stays quiet.
    pub verbose: bool,
    /// Run all commands at once instead of one after another.
    pub parallel: bool,
    /// Keep running the remaining commands after one fails.
    pub keep_going: bool,
    /// Print the commands that would run, and run nothing.
    pub dry_run: bool,
    /// Include per-command elapsed times in the summary.
    pub timings: bool,
    /// Allow the overprinting "fancy" console, and the colored captured
    /// output that goes with it, on a terminal.
    pub fancy: bool,
    /// Run the whole list of commands this many times.
    ///
    /// One means a single pass, which is what every run does without
    /// `--repeat`. The rounds run one after another, so this cannot be
    /// combined with `parallel`: the executor rejects that, and so does the
    /// command line. The count is a `u32`, which is more rounds than any
    /// run sits through.
    pub repeat: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            verbose: false,
            parallel: false,
            keep_going: false,
            dry_run: false,
            timings: false,
            fancy: true,
            repeat: 1,
        }
    }
}

impl Options {
    /// Return the effective options and any warning to show before execution.
    #[must_use]
    pub fn supported(mut self) -> (Self, Option<&'static str>) {
        if self.verbose && self.parallel {
            self.verbose = false;
            return (
                self,
                Some(
                    "warning: -v/--verbose is not supported with -p/--parallel; running quietly\n\
                 help: use -v/--verbose only to watch each command's output",
                ),
            );
        }
        (self, None)
    }
}
