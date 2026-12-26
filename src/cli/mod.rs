//! cargo-q's own command line.
//!
//! The options are the ones that come before the first command; everything
//! from the first command on belongs to cargo.

mod help;
#[cfg(test)]
mod tests;

pub use self::help::Help;
#[cfg(not(target_arch = "wasm32"))]
use self::help::{print_help, print_version};
#[cfg(not(target_arch = "wasm32"))]
use crate::executor::Executor;
use crate::options::Options;
#[cfg(not(target_arch = "wasm32"))]
use crate::process::{self, Termination};
use crate::routine::Routine;
use crate::subcommand::Subcommands;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fmt::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{self, Write as _};

/// cargo-q's own options, and the commands to run.
#[derive(Debug, Default)]
pub struct Cli {
    /// The options that were given, in the order they were given: the
    /// usage line lists them in that order.
    flags: Vec<Flag>,

    /// How many rounds `--repeat` asked for.
    repeat: Option<u32>,

    /// The cargo commands to run, with their arguments.
    commands: Vec<OsString>,
}

impl Cli {
    /// Show each command's output as it runs.
    #[must_use]
    pub fn verbose(&self) -> bool {
        self.flags.contains(&Flag::Verbose)
    }

    /// Run all commands at once instead of one after another (experimental).
    #[must_use]
    pub fn parallel(&self) -> bool {
        self.flags.contains(&Flag::Parallel)
    }

    /// Keep running the remaining commands after one fails.
    #[must_use]
    pub fn keep_going(&self) -> bool {
        self.flags.contains(&Flag::KeepGoing)
    }

    /// Print the commands that would run, without running them.
    #[must_use]
    pub fn dry_run(&self) -> bool {
        self.flags.contains(&Flag::DryRun)
    }

    /// Print plain output, without the overprinting status display.
    #[must_use]
    pub fn no_fancy(&self) -> bool {
        self.flags.contains(&Flag::NoFancy)
    }

    /// Include per-command elapsed times in the summary.
    #[must_use]
    pub fn timings(&self) -> bool {
        self.flags.contains(&Flag::Timings)
    }

    /// Reject likely argument/command collisions when splitting the list.
    #[must_use]
    pub fn strict(&self) -> bool {
        self.flags.contains(&Flag::Strict)
    }

    /// How many times the whole list runs.
    ///
    /// `None` means the list runs once, which is what every run does
    /// without `--repeat`.
    #[must_use]
    pub fn repeat(&self) -> Option<u32> {
        self.repeat
    }

    /// Parse the command line, ending the process when it does not ask to
    /// run.
    #[must_use]
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parse() -> Self {
        match Self::try_parse_from(std::env::args_os()) {
            Ok(Outcome::Run(cli)) => cli,
            Ok(Outcome::Help(help)) => print_help(help),
            Ok(Outcome::Version) => print_version(),
            Err(message) => {
                let _ = writeln!(io::stderr().lock(), "{message}");
                std::process::exit(USAGE_EXIT_CODE);
            }
        }
    }

    /// Parse a full argument list, including the program name and optional
    /// cargo subcommand name (`cargo q check` or `cargo-q check`).
    /// Returns the CLI diagnostic on error without printing or exiting.
    pub fn try_parse_from(
        argv: impl IntoIterator<Item = impl Into<OsString>>,
    ) -> Result<Outcome, String> {
        let args = Self::command_line(argv.into_iter().map(Into::into));
        Self::parse_from(args).map_err(|err| err.message())
    }

    /// The options as requested, before applying [`Options::supported`].
    #[must_use]
    pub fn options(&self) -> Options {
        Options {
            verbose: self.verbose(),
            parallel: self.parallel(),
            keep_going: self.keep_going(),
            dry_run: self.dry_run(),
            timings: self.timings(),
            fancy: !self.no_fancy(),
            repeat: self.repeat.unwrap_or(1),
        }
    }

    /// Canonical spellings of the options in command-line order.
    pub fn given_options(&self) -> impl Iterator<Item = String> + '_ {
        self.flags
            .iter()
            .map(|flag| flag.given(self.repeat.unwrap_or(1)))
    }

    /// Split the commands using the supplied cargo subcommand lookup.
    pub fn routines_with(&self, known: &Subcommands) -> Result<Vec<Routine>, String> {
        Self::validate(
            self.strict(),
            Routine::parse_many_with(&self.commands, known)?,
        )
    }

    /// Split commands like [`Self::routines_with`], reusing owned arguments
    /// when the command line is no longer needed.
    pub fn into_routines_with(self, known: &Subcommands) -> Result<Vec<Routine>, String> {
        Self::validate(self.strict(), Routine::parse_owned(self.commands, known)?)
    }

    fn validate(strict: bool, routines: Vec<Routine>) -> Result<Vec<Routine>, String> {
        if strict {
            if let Some(message) = Routine::ambiguities(&routines).next() {
                return Err(format!("error: {message}"));
            }
        }
        Ok(routines)
    }

    /// Cargo invokes a subcommand as `cargo-q q ...`. Only the first
    /// argument can be that marker. Later occurrences belong to the user.
    fn command_line(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
        let mut args = args.into_iter().skip(1).peekable();
        if args.peek().is_some_and(|arg| arg == "q") {
            args.next();
        }
        args.collect()
    }

    /// Parse the arguments that follow the program name.
    fn parse_from(mut args: Vec<OsString>) -> Result<Outcome, ParseError> {
        let mut cli = Self::default();
        let mut index = 0;
        'options: while let Some(arg) = args.get(index) {
            if !arg.as_encoded_bytes().starts_with(b"-") {
                break;
            }
            if arg == "--" {
                index += 1;
                break;
            }

            // Only option names are ASCII. Keep the original token intact for
            // Cargo if any part of a cluster (e.g. -vx) is unknown.
            let text = arg.to_string_lossy();
            let (name, value) = split_option(&text);
            let Some((first, rest)) = Flag::first(name) else {
                break;
            };
            // Only --repeat takes a value, and it has no short form.
            if first == Flag::Repeat {
                let count = match value {
                    Some(value) => OsStr::new(value),
                    None => {
                        index += 1;
                        args.get(index)
                            .map(OsString::as_os_str)
                            .filter(|arg| is_repeat_value(arg))
                            .ok_or(ParseError::MissingValue {
                                option: Flag::Repeat,
                            })?
                    }
                };
                cli.set_repeat(count)?;
                index += 1;
                continue;
            }

            for flag in std::iter::once(Some(first)).chain(rest.bytes().map(Flag::short)) {
                match flag {
                    Some(Flag::Help(help)) => return Ok(Outcome::Help(help)),
                    Some(Flag::Version) => return Ok(Outcome::Version),
                    Some(flag) => cli.push(flag)?,
                    None => break 'options,
                }
            }
            if let Some(value) = value {
                let option = if name.starts_with("--") {
                    name.to_owned()
                } else {
                    format!("-{}", &name[name.len() - 1..])
                };
                return Err(ParseError::UnexpectedValue {
                    option,
                    value: value.into(),
                    given: cli.flags,
                });
            }
            index += 1;
        }

        if index == args.len() {
            return Err(ParseError::NoCommand { given: cli.flags });
        }
        // Reuse the argv storage, including the strings of all Cargo arguments.
        args.drain(..index);
        cli.commands = args;
        Ok(Outcome::Run(cli))
    }

    /// Check that an option does not clash with one that was given before.
    ///
    /// `--repeat` and `--parallel` cannot be combined: the rounds run one
    /// after another, so there is nothing for `--parallel` to do.
    fn check(&self, flag: Flag) -> Result<(), ParseError> {
        if self.flags.contains(&flag) {
            return Err(ParseError::DuplicateOption { option: flag });
        }

        if let Some(other) = self.flags.iter().find(|other| other.conflicts(flag)) {
            return Err(ParseError::Conflict {
                first: *other,
                second: flag,
                given: self.flags.clone(),
            });
        }

        Ok(())
    }

    /// Record an option, and check that it does not clash with one that was
    /// given before.
    fn push(&mut self, flag: Flag) -> Result<(), ParseError> {
        self.check(flag)?;
        self.flags.push(flag);
        Ok(())
    }

    /// Record the round count `--repeat` asks for.
    fn set_repeat(&mut self, value: &OsStr) -> Result<(), ParseError> {
        // The option is looked up before its value is judged: an option
        // that is given twice is reported before its second value is
        // looked at.
        self.check(Flag::Repeat)?;

        let count = repeat_count(value).map_err(|reason| ParseError::InvalidValue {
            option: Flag::Repeat,
            value: value.to_owned(),
            reason,
        })?;
        self.flags.push(Flag::Repeat);
        self.repeat = Some(count);
        Ok(())
    }

    /// Parse-and-run entry point.
    ///
    /// The interrupt handler is installed before parsing, because resolving
    /// subcommand names spawns `cargo --list` too, and a signal during that
    /// window must end in a clean `Interrupted` instead of the default action.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn run(self) -> io::Result<Termination> {
        process::install_interrupt_handler();

        if process::was_interrupted() {
            return Ok(Termination::Interrupted);
        }

        let options = self.options();
        let routines = self.into_routines_with(&Subcommands::new());
        // Interrupted discovery may return an indeterminate lookup. Even a
        // successful parse must not start commands or print a dry-run plan.
        if process::was_interrupted() {
            return Ok(Termination::Interrupted);
        }
        let routines = routines.map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        for message in Routine::ambiguities(&routines) {
            let _ = writeln!(io::stderr().lock(), "warning: {message}");
        }
        Executor::new(routines, options).execute()
    }
}

/// The exit code of a command line the option parser rejects.
pub const USAGE_EXIT_CODE: i32 = 2;

/// One of cargo-q's own options.
///
/// `Flag` names every option the parser knows, `--help` and `--version`
/// included, so that the parser and the helpers that need to recognize an
/// option share one list instead of each spelling the options out. Every
/// option but `--help` and `--version` is recorded in `Cli`; those two end
/// the parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flag {
    Verbose,
    Parallel,
    KeepGoing,
    DryRun,
    NoFancy,
    Strict,
    Timings,
    /// `--repeat`, whose value is kept in `Cli::repeat`.
    Repeat,
    /// `-h` or `--help`.
    Help(Help),
    /// `-V` or `--version`.
    Version,
}

impl Flag {
    /// Read a long option or the first short option and its cluster suffix.
    fn first(name: &str) -> Option<(Self, &str)> {
        let flag = match name {
            "--verbose" => Self::Verbose,
            "--parallel" => Self::Parallel,
            "--keep-going" => Self::KeepGoing,
            "--dry-run" => Self::DryRun,
            "--no-fancy" => Self::NoFancy,
            "--strict" => Self::Strict,
            "--timings" => Self::Timings,
            "--repeat" => Self::Repeat,
            "--help" => Self::Help(Help::Long),
            "--version" => Self::Version,
            _ => {
                let shorts = name.strip_prefix('-')?;
                let flag = Self::short(*shorts.as_bytes().first()?)?;
                return Some((flag, &shorts[1..]));
            }
        };
        Some((flag, ""))
    }

    fn short(byte: u8) -> Option<Self> {
        match byte {
            b'v' => Some(Self::Verbose),
            b'p' => Some(Self::Parallel),
            b'k' => Some(Self::KeepGoing),
            b'n' => Some(Self::DryRun),
            b'h' => Some(Self::Help(Help::Short)),
            b'V' => Some(Self::Version),
            _ => None,
        }
    }

    /// The option, as the usage line and the errors show it.
    fn usage(self) -> &'static str {
        match self {
            Flag::Verbose => "--verbose",
            Flag::Parallel => "--parallel",
            Flag::KeepGoing => "--keep-going",
            Flag::DryRun => "--dry-run",
            Flag::NoFancy => "--no-fancy",
            Flag::Strict => "--strict",
            Flag::Timings => "--timings",
            Flag::Repeat => "--repeat <N>",
            Flag::Help(Help::Short) => "-h",
            Flag::Help(Help::Long) => "--help",
            Flag::Version => "--version",
        }
    }

    /// The option as it was given: the usage line, with the value of
    /// `--repeat` filled in.
    fn given(self, repeat: u32) -> String {
        match self {
            Flag::Repeat => format!("--repeat {repeat}"),
            other => other.usage().to_string(),
        }
    }

    /// Whether the two options cannot be used together.
    ///
    /// The rounds of a repeated run go one after another, so there is
    /// nothing for `--parallel` to do.
    fn conflicts(self, other: Flag) -> bool {
        matches!(
            (self, other),
            (Flag::Repeat, Flag::Parallel) | (Flag::Parallel, Flag::Repeat)
        )
    }
}

impl fmt::Display for Flag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.usage())
    }
}

/// What the command line asked cargo-q to do.
#[derive(Debug)]
pub enum Outcome {
    /// Run the commands.
    Run(Cli),
    /// Show the help.
    Help(Help),
    /// Show the version.
    Version,
}

/// Why the command line could not be parsed.
#[derive(Debug)]
enum ParseError {
    /// An option was given a value, but takes none.
    UnexpectedValue {
        option: String,
        value: OsString,
        given: Vec<Flag>,
    },
    /// The same option was given twice.
    DuplicateOption { option: Flag },
    /// Two options that cannot be used together were given, `first` before
    /// `second`.
    Conflict {
        first: Flag,
        second: Flag,
        given: Vec<Flag>,
    },
    /// An option that takes a value was given none.
    MissingValue { option: Flag },
    /// The value of an option is not one it accepts.
    InvalidValue {
        option: Flag,
        value: OsString,
        reason: String,
    },
    /// No cargo command was given.
    NoCommand { given: Vec<Flag> },
}

impl ParseError {
    /// The whole message: one line of explanation, then the usage line it
    /// belongs to, if there is one.
    ///
    /// A value that is missing or not accepted has no usage to show: there
    /// is no usage that would have worked.
    fn message(&self) -> String {
        let (message, usage) = match self {
            ParseError::UnexpectedValue {
                option,
                value,
                given,
            } => (
                format!(
                    "unexpected value '{}' for '{option}' found; no more were expected",
                    value.to_string_lossy()
                ),
                Some(usage_line(given)),
            ),
            ParseError::DuplicateOption { option } => (
                format!("the argument '{option}' cannot be used multiple times"),
                Some("[OPTIONS] <COMMANDS>...".to_string()),
            ),
            ParseError::Conflict {
                first,
                second,
                given,
            } => (
                format!("the argument '{first}' cannot be used with '{second}'"),
                Some(usage_line(given)),
            ),
            ParseError::MissingValue { option } => (
                format!("a value is required for '{option}' but none was supplied"),
                None,
            ),
            ParseError::InvalidValue {
                option,
                value,
                reason,
            } => (
                format!(
                    "invalid value '{}' for '{option}': {reason}",
                    value.to_string_lossy()
                ),
                None,
            ),
            ParseError::NoCommand { given } => (
                "the following required arguments were not provided:\n  <COMMANDS>...".to_string(),
                Some(usage_line(given)),
            ),
        };

        let mut text = format!("error: {message}\n\n");
        if let Some(usage) = usage {
            write!(text, "Usage: cargo-q {usage}\n\n").expect("failed to insert cargo-q usage");
        }
        text.push_str("For more information, try '--help'.");
        text
    }
}

/// The usage line for the options that were given.
fn usage_line(given: &[Flag]) -> String {
    let flags = given
        .iter()
        .map(|flag| flag.usage())
        .collect::<Vec<_>>()
        .join(" ");
    if flags.is_empty() {
        return "<COMMANDS>...".to_string();
    }
    format!("{flags} <COMMANDS>...")
}

/// The number of rounds to run.
///
/// Zero rounds would run nothing at all, so it is rejected rather than
/// quietly turning into a successful no-op. The count is a `u32`: a run
/// that repeats the list billions of times over is a run that no machine
/// sits through, and the type keeps the arithmetic that follows it small.
fn repeat_count(value: &OsStr) -> Result<u32, String> {
    let text = value.to_string_lossy();
    let count: u64 = text
        .parse()
        .map_err(|_| format!("`{text}` is not a number of rounds"))?;
    if count == 0 {
        return Err("a run needs at least one round".to_string());
    }
    u32::try_from(count).map_err(|_| format!("`{text}` is more rounds than a run can count"))
}

fn split_option(text: &str) -> (&str, Option<&str>) {
    match text.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (text, None),
    }
}

/// Whether the argument can be the value of `--repeat`.
///
/// The escape and the options cargo-q knows are not values: `--repeat
/// --dry-run` asks for a round count that is not there. An option cargo-q
/// does not know is a value, the way the arguments after the first command
/// are: `--repeat --bogus` counts the rounds of a command called
/// `--bogus`.
fn is_repeat_value(arg: &OsStr) -> bool {
    if !arg.as_encoded_bytes().starts_with(b"-") {
        return true;
    }
    let text = arg.to_string_lossy();
    let (name, _) = split_option(&text);
    arg != "--" && Flag::first(name).is_none()
}
