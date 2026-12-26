//! The help and version text, and the functions that print them.

/// Which help text to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Help {
    /// `-h`: a summary of the options.
    Short,
    /// `--help`: the full text.
    Long,
}

impl Help {
    /// The text of the help: the summary, or the full text.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Help::Short => HELP_SHORT,
            Help::Long => HELP_LONG,
        }
    }
}

/// Print the help text, then end the process.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn print_help(help: Help) -> ! {
    print_and_exit(format_args!("{}", help.text()))
}

/// Print the version, then end the process.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn print_version() -> ! {
    print_and_exit(format_args!("cargo-q {}\n", crate::VERSION))
}

// Like a dry run, these commands have no child status to preserve. Report
// failure if stdout could not deliver the requested output.
#[cfg(not(target_arch = "wasm32"))]
fn print_and_exit(text: std::fmt::Arguments<'_>) -> ! {
    use std::io::{self, Write};
    let mut out = io::stdout().lock();
    if let Err(error) = out.write_fmt(text).and_then(|()| out.flush()) {
        let _ = writeln!(io::stderr().lock(), "{error}");
        std::process::exit(1);
    }
    std::process::exit(0);
}

/// The summary `-h` shows.
const HELP_SHORT: &str = r"Run Cargo only once.

Usage: cargo-q [OPTIONS] <COMMANDS>...

Arguments:
  <COMMANDS>...  Commands to execute

Options:
  -v, --verbose     Show each command's output as it runs
  -p, --parallel    Run all commands at once instead of one after another (experimental)
  -k, --keep-going  Keep running the remaining commands after one fails
  -n, --dry-run     Print the commands that would run, without running them
      --timings     Summarize elapsed time per command
      --strict      Reject likely argument/command collisions
      --no-fancy    Print plain output, without the overprinting status display
      --repeat <N>  Run the whole list of commands this many times
  -h, --help        Print help (see more with '--help')
  -V, --version     Print version
";

/// The full text `--help` shows.
const HELP_LONG: &str = r#"Run Cargo only once.

Usage: cargo-q [OPTIONS] <COMMANDS>...

Arguments:
  <COMMANDS>...
          Commands to execute

          A bare word starts a new command. Flags and a standalone `q` belong to the preceding command.

          check test, build -r test --no-run

          An argument that does not start with `-` needs quoting or `=`, even when it collides with a subcommand name (e.g. a feature called `test`):

          "test --features f1", build --features=f1, "build --features test"

          Quote values with spaces inside a grouped command, or attach a value with `=`:

          'run -- "hello world" ""', build --manifest-path="my project/Cargo.toml"

Options:
  -v, --verbose
          Show each command's output as it runs

          Sequential only. Combined with `--parallel`, cargo-q warns and ignores `--verbose` so the run stays quiet.

  -p, --parallel
          Run all commands at once instead of one after another (experimental)

          Commands that share the target directory lock each other out, so `check`/`build`/`test` may not finish any sooner than in sequence. `--verbose` is ignored in this mode; use sequential `-v` instead.

  -k, --keep-going
          Keep running the remaining commands after one fails

          By default cargo-q stops at the first failure, like `&&` in a shell. In parallel mode only queued commands are skipped; one already running is left to finish.

          With `--repeat`, the later rounds run as well. If Cargo cannot start,
          queued commands are skipped even with `--keep-going`.

  -n, --dry-run
          Print the commands that would run, without running them

          Shows how a command line was split, since a bare token can be read as a new command rather than an argument.

      --timings
          Show elapsed time for each command in input order. With --repeat,
          show the minimum, average and maximum, excluding interrupted attempts.

      --strict
          Reject likely argument/command collisions before running anything.
          By default a command after a trailing `--` or a common value flag like
          `--features` triggers a warning. Use "run -- clean" or build --features=test.

      --no-fancy
          Print plain output, without the overprinting status display

          Keeps one line per command and no ANSI color even on a terminal, for output that is captured rather than read by a person: an agent driving the build through a pseudo-terminal, a log file, a CI console.

      --repeat <N>
          Run the whole list of commands this many times

          A round is the whole list, in the order the commands were given, so `--repeat 3 check test` runs `check test` three times over.

          Without it the list runs once.

          A failure ends the run, so the later rounds never start. With `--keep-going` every round runs anyway, and every command runs once per round even when an earlier one failed.

          The rounds run one after another, so this cannot be combined with `--parallel`.

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version
"#;
