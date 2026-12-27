<div align="center">

<img src="page/public/favicon.svg" width="88" height="88" alt="A terminal prompt forming the letter Q">

<h1>cargo-q</h1>

<p><strong>Run Cargo only once.</strong></p>

<p>
  <a href="https://crates.io/crates/cargo-q"><img src="https://img.shields.io/crates/v/cargo-q?logo=rust" alt="crates.io"></a>
  <a href="https://versionlog.com/rust/1.75/"><img src="https://img.shields.io/crates/msrv/cargo-q?label=MSRV&amp;logo=rust" alt="MSRV"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue?label=License&amp;logo=Apache" alt="License"></a>
  <a href="https://crates.io/crates/cargo-q"><img src="https://img.shields.io/crates/d/cargo-q?label=Downloads" alt="Downloads"></a>
</p>

</div>

Chain multiple Cargo commands with `cargo q`. Stop at the first failure and
get its exit code.

[Try the playground](https://cargo-q.paulden.site/#playground) · [Watch the demo](https://asciinema.org/a/xQIwh2AUWQaCPV1b) · [API docs](https://docs.rs/cargo-q)

## Installation

```bash
cargo install cargo-q --locked
```

## Usage

```bash
cargo q fmt check test            # cargo fmt && cargo check && cargo test
cargo q build -r test --no-run    # cargo build -r && cargo test --no-run
cargo q -k --repeat 3 check test  # run all three rounds even after a failure
```

Put **cargo-q options before the first command**. After that, arguments
starting with `-` belong to the preceding command. A bare word starts a new
command, even if you meant it as a value. One exception is a standalone
`q` after a command. For example, `cargo q run -- q` passes `q` to the program.

Use `-n` to preview the split. Here, `test` starts a second command.
cargo-q warns on stderr and keeps the plan on stdout.

```bash
cargo q -n build --features test
# 2 command(s), sequentially:
#   cargo build --features
#   cargo test
```

To select the `test` feature, use `=` or quote the whole command.
Inner quotes preserve spaces and empty arguments.

```bash
cargo q build --features=test
cargo q "build --features test"
cargo q 'run -- "hello world" ""' check  # POSIX shell
```

A command immediately after `--` or a common value flag such as
`--features`, `-p` or `--test` triggers a warning. This is a heuristic.
Use `--strict` to reject those splits before any command starts.

```bash
cargo q --strict run -- clean    # rejected, even with -n
cargo q --strict "run -- clean"  # passes clean to the program
```

## Options

| Flag | Effect |
| --- | --- |
| `--timings` | Show elapsed times in command order, including failures. |
| `--strict` | Reject likely argument/command collisions (exit 1). |
| `-n`, `--dry-run` | Print the commands without running them. |
| `-k`, `--keep-going` | Continue after a failure, including later rounds. |
| `--repeat <N>` | Run the whole list N times. Incompatible with `--parallel`. |
| `-p`, `--parallel` | Run commands concurrently (experimental). |
| `-v`, `--verbose` | Stream each command's output. Ignored in parallel mode. |
| `--no-fancy` | Print plain progress lines without ANSI color, useful for CI and agents. |

Parallel commands can block each other on Cargo's shared target directory
lock. After a failure, running commands finish and queued commands are
skipped unless you use `-k`. If Cargo cannot start, the queue stops
even with `-k`.

## Reading the summary

```bash
cargo q --timings fmt --check clippy check test
cargo q -k --timings --repeat 20 "test --test exit_status"
```

With `--repeat`, timings show the minimum, average and maximum per command
across completed attempts. Interrupted commands are listed separately
and excluded from timings. A round fails if any command in it fails,
even if a later command is interrupted. The failure rate excludes skipped
and interrupted rounds. The summary lists the first eight failed rounds.

After multiple failures, the summary lists the affected commands in input
order. For a command that failed several times, it gives the first failure
code and the number of failed attempts.

## Exit codes

Use the exit code in scripts and CI. With `-k`, the first failure still
determines the result. When piping output, enable `set -o pipefail` in
shells that support it. Closing the progress pipe early preserves the
run's exit code. With `-v`, children inherit the pipe and handle it themselves.

| Code | Meaning |
| --- | --- |
| `0` | All commands succeeded. |
| `1` | Invalid command list, failed launch or unwritable help, version or dry-run output. |
| `2` | Invalid cargo-q usage, such as conflicting flags. |
| Child's exit code | First command to fail, e.g. `101` for a failed test. |
| `128 + signal` | A signal terminated the command on Unix. |
| `130` | Interrupted with Ctrl+C, or cargo-q received SIGTERM or SIGHUP on Unix. |

On Unix, SIGTERM sent only to a child is a command failure (143).
With `-k`, the remaining commands still run.

## License

[Apache-2.0](LICENSE)
