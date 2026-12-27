# Changelog

## [0.9.0] - 2026-12-27
### Added
- `--timings` lists elapsed times in command order without a heading. Repeated runs show the minimum, average and maximum per command. Skipped commands contribute no timings.
- Repeated runs report passed, failed and skipped rounds. Failures include their round number, with the failure rate and first eight failed rounds in the summary.
- Multiple failures are summarized by command, including the first failure code for each. Verbose failure messages now include the exit code too.
- The CLI and playground warn when a command follows a trailing `--` or a common value flag such as `--features`. Use `--strict` to reject these splits before execution (exit 1). The library exposes `Cli::strict` and `Routine::ambiguities`.

### Changed
- The playground simulates timings and failure summaries, keeps the last attempted round visible after a failure and schedules commands without allocating a queue for every round.
- **Breaking (library)** Added `Options::timings`. Include `timings: false` or use `..Options::default()` in struct literals.
- Only the initial Cargo subcommand marker is removed. A standalone `q` following a command now passes through as an argument, including in `cargo q run -- q`.

### Fixed
- On Unix, SIGTERM sent only to a child counts as a command failure (exit 143). The run preserves earlier failures, parallel results and timings, and `--keep-going` continues. SIGTERM sent to cargo-q still stops the run with exit 130.
- The playground now fails on missing values for `--bench`, `--target-dir` and `--manifest-path`, matches Cargo's missing-value exit codes for build options, and leaves arguments after `--` to the program.
- Closing the progress pipe early no longer causes a panic or overrides the run's exit code. Help, version and dry-run output return 1 on write failure.
- If Cargo cannot start, parallel workers stop taking queued commands even with `--keep-going`. Running commands finish and the first error still determines the exit code.
- The CLI and playground report interrupted commands separately and exclude them from timings. An interrupted round no longer increases the failure rate. A round with an earlier failure still counts as failed. Library observers can override `Progress::task_interrupted` or keep the default `task_finished` callback.

## [0.8.1] - 2026-12-26
### Changed
- Release builds use full link-time optimization to reduce binary size.
- Updated dependencies while keeping Rust 1.75 support. Pinning `os_pipe` to 1.2.3 prevents fresh Windows installs from selecting a version of `windows-sys` that requires Rust 1.85.
- The new cargo-q logo combines a terminal prompt with the letter `Q` on the website and in the README.
- The shorter README includes a quick reference for flags and exit codes.
- The landing page shows runnable examples next to the playground, makes flag examples available on touch screens, and adds a Stop button for simulated commands.
- Cargo's default aliases (`b`, `c`, `d`, `r`, `rm`, `t`) no longer start an extra `cargo --list` process. The playground recognizes them too.
- Parallel runs use the calling thread as one of the workers.
- Command-line parsing reuses the original arguments and scans long attached values only up to the first `=`. The CLI and WebAssembly playground now use `Cli::into_routines_with`. Library callers can still use `Cli::routines_with` to keep the parsed command line for another lookup.
- The option parser no longer depends on lexopt.

### Fixed
- When a background process inherits the output pipe, cargo-q now reaps the direct child on exit and prints buffered diagnostics on failure. Later writes from the background process are no longer captured.
- Interrupting subcommand discovery stops the `cargo --list` process and returns exit code 130, including during a dry run.
- Short commands on a terminal no longer wait for the progress bar's 50 ms refresh delay before printing the final summary.
- Live progress no longer leaves old lines behind in narrow terminals. As the window shrinks, cargo-q shortens the bar, hides it, then shows only the completed and total counts in the status line. If even those counts do not fit, live updates pause until the window widens. Failures and the final summary still print.

## [0.8.0] - 2026-12-13
### Added
- Inside a grouped command, single and double quotes preserve whitespace and empty arguments. An unclosed inner quote rejects the list before execution.
- Import `Cli`, `Outcome`, `Help`, `Options`, `Routine`, `Subcommands` and `USAGE_EXIT_CODE` directly from `cargo_q`, along with `Termination` on native targets. Existing module paths remain available. `Cli::try_parse_from` also accepts string slices.
- The library builds for `wasm32-unknown-unknown` now. A browser has no processes to spawn and no signals to catch, so the wasm32 build parses a command line and says what it means, but cannot run it.
- `Cli::try_parse_from` parses a full argument list without printing or exiting. It returns an `Outcome` or the CLI diagnostic. Use `Cli::routines_with` to split commands, `Cli::given_options` for the flags in order, and `Cli::options` for their values.
- `Options::supported` returns the effective options and any warning. `cargo_q::plan` formats the dry-run output.
- `Subcommands::with_names` builds a lookup over an explicit set of names, and `Subcommands::well_known` returns the names cargo-q knows without asking cargo at all. The type lives in the `subcommand` module, which is public now: `cargo_q::subcommand::Subcommands`.
- `Routine::name` and `Routine::args` read a parsed command: its name and its arguments.
- `cargo_q::VERSION` is the version of cargo-q the crate was built from.

### Fixed
- Dry runs and the playground show argument boundaries for empty values and values with spaces. Unknown-command hints keep earlier commands grouped and avoid suggesting `--=value`.
- The landing page displays the same warning as the CLI when combining verbose and parallel mode, including during a dry run.
- The original `cargo_q::executor::Options` import works alongside `cargo_q::options::Options` on native targets.

### Changed
- An argv token starting with a flag and `=` now keeps all of its value, including spaces. Write `build --features=foo --release` or `"build --features=foo --release"` for two flags. The form `build "--features=foo --release"` now passes one argument.
- The unreleased `Cli::inspect_with` and `Cli::inspect_argv_with` APIs have been replaced by `Cli::try_parse_from`. The landing page now handles JSON conversion itself. The library no longer exports `Inspection`, `Settings` or `Command`.
- The wasm32 library exposes parsing and planning only. Process handling, execution and progress reporting are available on native targets.
- The published crate leaves the site out: the `exclude` list in `Cargo.toml` has the landing page in it now, so what crates.io serves is the library and the binary.

## [0.7.1] - 2026-11-01
### Fixed
- A verbose child no longer hangs on the terminal. It used to lead a process group of its own, which put it in a background process group as far as the terminal was concerned, so a read from the terminal made the kernel send `SIGTTIN` and stop it: `cargo q -v run` hung on any program that reads stdin, with no error message and no output — the child was stopped and cargo-q waited on it forever. A verbose child now stays in cargo-q's own foreground process group, so the terminal's Ctrl-C reaches it and everything it started, and job control keeps working. The price is that a signal sent to cargo-q alone no longer reaches the children a verbose child started, and such a child cannot be signalled as a group without hitting cargo-q as well, so cargo-q tracks whether a child leads its own group and signals it by pid when it does not: the first interrupt asks it to stop, a later one kills it.
- A child that ignores `SIGINT` no longer hangs cargo-q when its output pipe breaks. The pipe is closed first, so its writers get `EPIPE`, and then its group is killed: a child that would have kept the wait from returning is taken down instead.

### Changed
- The platform-specific parts of running a child — the process group it leads, the signals it gets, the exit code it leaves behind — move out of `src/process.rs` into `src/process_unix.rs` and `src/process_windows.rs`. The behaviour is the same, and the public API of the `process` module is unchanged.
- Two clippy pedantic warnings are cleaned up in the command line parser: the flag lookup takes its argument by reference, and the usage text is written with `write!` instead of `push_str(&format!(...))`.

## [0.7.0] - 2026-10-26
### Added
- `--repeat <N>` runs the whole list of commands N times over. A round is the whole list, in the order the commands were given, so `--repeat 3 check test` runs `check test` three times. A failure ends the run, so the later rounds never start; with `-k`/`--keep-going` every round runs anyway, and the exit code still reports the first failure. `--repeat 0` is rejected, since a run needs at least one round, and so is a count past 4294967295, which is more rounds than a run can count. The rounds run one after another, so `--repeat` cannot be combined with `--parallel`, and `--dry-run` shows the round count (`2 command(s) x 3 rounds`).

### Fixed
- A short option that is given a value (`-p=1`) is reported as the mistake it is — `unexpected value '1' for '-p' found; no more were expected` — like the long form already was, instead of quietly becoming a command. It is a usage error now, so it exits 2 rather than 1.

### Changed
- clap is replaced with lexopt. The command line is parsed the same way: the help text, the error messages, and the exit codes are unchanged — apart from the one mistake listed under Fixed — and an argument that is not valid UTF-8 still reaches cargo untouched. The binary is about 35% smaller than the same build with clap, and 44% smaller than the 0.6.0 binary; the dependency tree is down from 43 crates to 15.
- The minimum supported Rust version (MSRV) is lowered to 1.75.0, from 1.78 — clap is gone, and none of the remaining dependencies need a newer compiler.
- The release build now uses `codegen-units = 1`, trading build time for a faster binary.
- **Breaking (library):** `Cli` no longer implements `clap::Parser`, so `Cli::parse_from` is gone, and its fields are private now: `verbose()`, `parallel()`, `keep_going()`, `dry_run()`, `no_fancy()` and `repeat()` read them instead. `Cli::parse` and `Cli::run` are unchanged.
- **Breaking (library):** `Options` has a new `repeat` field, a `u32`, so a struct literal without it no longer compiles, and `Options::default()` leaves the fancy console on, where the derived one left it off. `progress::new` takes the number of capture slots as well, and a `Progress` task id is now the command's place in the list, which a repeated run reuses in every round.

## [0.6.0] - 2026-10-17
### Added
- `--no-fancy` prints plain output — one line per command and no ANSI color — even on a terminal, for output that is captured rather than read by a person: an agent driving the build through a pseudo-terminal, a log file, a CI console. It also stops cargo-q from forcing color on the captured child output it reprints, since `CARGO_TERM_COLOR` is now only set for a console that will draw on a terminal.

### Changed
- A failed command's line now carries its exit code, in both the plain and the overprinting console: `failed: cargo clippy (exit 101)`. With `--keep-going` several commands can fail while only the first one's code reaches the shell, so each failure line reports its own.
- **Breaking (library):** `Routine::run` takes a `color` argument, and `Progress::task_finished` takes the child's exit code (`None` when there is no status to report: the command could not be spawned, or cargo-q itself was interrupted).
- The slogan is now `Run Cargo only once.`, and the crate description reads `Run Cargo only once: many Cargo commands, just one invocation.`

## [0.5.1] - 2026-10-09
### Fixed
- SIGTERM and SIGHUP now kill the child cargo process group, and cargo-q exits 130 (`ctrlc` `termination` feature)

### Changed
- Require ctrlc 3.5
- Exclude `tests/` from the published crate
- Strip symbols from release binaries

## [0.5.0] - 2026-09-19
### Changed
- --verbose with --parallel now warns and stays quiet
- sequential --verbose still inherits the TTY but uses dump progress

## [0.4.0] - 2026-09-12
### Added
- `-n/--dry-run` prints the commands that would run, one per line, and runs nothing. Splitting a command line into commands involves guesswork cargo-q cannot always get right, so this is how to check what an invocation means before it spawns anything (e.g. `cargo q --dry-run build --features test` shows that `test` became a second command).
- `-k`/`--keep-going` runs the remaining commands after one fails, which was the previous behaviour.

### Changed
- **Breaking:** a failed command now stops the run, matching `&&` in a shell, instead of continuing through the rest of the list. The exit code is unchanged — still the first failure's code — and the summary counts what never started (`0 succeeded, 1 failed, 1 skipped`). Use `-k` to get the old behaviour.
- In parallel mode, a failure skips the commands still queued; commands already running are always left to finish, since killing one would leave a half-written target directory behind. With no more commands than threads, everything has already started and nothing is skipped.

## [0.3.1] - 2026-09-10
### Fixed
- Failed commands now exit with the child's status (`128 + signal` if killed by a signal) instead of always exiting 0, so `set -e`, `&&` chains, and CI can detect failures. `cargo q test` exits 101 when tests fail; Ctrl-C still exits 130.
- Sequential mode still runs the rest of the list after a failure and reports the first failure's code; parallel mode reports whichever failure is observed first.
- The interrupt handler is now installed before parsing, because resolving subcommand names spawns `cargo --list` too. A signal during that window now ends in a clean `Interrupted` (exit 130) instead of the default signal action, and can no longer be mistaken for a parse error.

### Changed
- After the first command, a bare token is only accepted as a new command when cargo knows that subcommand (built-ins, third-party `cargo-*` binaries, and aliases). Unknown tokens are rejected with a hint instead of silently running the wrong command (e.g. `cargo q build --features f1` used to run `cargo f1`, `cargo q r -p oven` use to run `cargo oven`). If cargo cannot be consulted, the token is passed through.
- A known subcommand name still starts a new command, so a positional argument that collides with a name or alias (`test`, `t`, …) needs quoting or `=`: `cargo q "build --features test"` / `cargo q build --features=test`.
- A quoted multi-word token whose first word starts with `-` is a list of arguments to the preceding command (e.g. `cargo q build "--features test"`), not a new command named after that flag.

## [0.3.0] - 2026-09-05
### Added
- Tokens starting with `-` are now treated as arguments to the preceding command, so flags can be passed without quoting (e.g. `cargo q build -r test --no-run`)

### Changed
- `Routine` is now cargo-agnostic: it takes the cargo path explicitly instead of hardcoding `cargo`
- Replaced hand-written `extern` declarations with the `windows-sys` and `libc` crates for FFI

## [0.2.3] - 2026-08-27

### Added
- Fancy progress bar supports verbose mode

### Fixed
- Redirect stdio and stderr when in non-verbose mode

## [0.2.2] - 2026-08-26

### Fixed
- Failed commands now print captured stdout as well as stderr, so `cargo test` panics and assertion details are no longer missing
- Dumb console prefixes failure output with `failed: <command>`
- Spawned commands now use the `CARGO` environment variable (falling back to `cargo` on PATH) so the same toolchain is used

### Changed
- Fancy progress is enabled when stdout is a terminal; stdin no longer needs to be a TTY
- Parallel execution caps the thread pool at the available CPU count instead of a hard limit of 8

## [0.2.1] - 2026-08-25

### Added
- Added n2-like progress display for better user feedback
- Added support for Rust 1.78 as minimum supported Rust version (MSRV)

### Fixed
- Fixed test configuration for MSRV 1.78 on macOS

## [0.2.0] - 2025-03-08

### Changed
- Simplified command parsing by removing `;` and `&` separators
- Commands are now only separated by spaces 
- For commands with arguments, you need to quote the entire command
- Updated documentation to reflect the new simplified syntax
- Removed dependent execution strategy (previously used with `&` separator)
- Improved parser to directly use parsed CLI arguments instead of re-parsing a command string

### Fixed
- Improved handling of commands with arguments

## [0.1.6] - 2025-03-07

### Added
- Initial release
- Support for running multiple commands sequentially or in parallel
- Support for different separators (space, `;`, `&`)
- Verbose mode for detailed output
