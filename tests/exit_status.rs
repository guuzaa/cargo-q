//! End-to-end checks on what cargo-q runs and what the shell sees.
//!
//! A failed command must reach the shell as a non-zero exit status carrying
//! the child's own code — cargo-q runs commands to report on them, so scripts
//! and CI must be able to rely on the status — and a failure must stop the
//! rest of the list unless `--keep-going` says otherwise.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output};
use std::sync::atomic::{AtomicU64, Ordering};

fn cargo_q(args: &[&str]) -> ExitStatus {
    cargo_q_output(args).status
}

fn cargo_q_output(args: &[&str]) -> Output {
    cargo_q_output_in(Path::new("."), args)
}

fn cargo_q_in(dir: impl AsRef<Path>, args: &[&str]) -> ExitStatus {
    cargo_q_output_in(dir, args).status
}

fn cargo_q_output_in(dir: impl AsRef<Path>, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .args(args)
        // Pass a borrow: `current_dir` takes its argument by value, so an
        // owning `dir` would be dropped — and a temporary directory deleted —
        // before the command even spawns.
        .current_dir(dir.as_ref())
        .output()
        .expect("run cargo-q")
}

/// A directory with no `Cargo.toml` in it or above, so `cargo locate-project`
/// fails with cargo's own error code (101). Removed on drop.
struct OutsidePackage(PathBuf);

impl OutsidePackage {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "cargo-q-exit-status-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for OutsidePackage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl AsRef<Path> for OutsidePackage {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

fn outside_a_package() -> OutsidePackage {
    OutsidePackage::new()
}

#[test]
fn failing_command_exits_nonzero() {
    assert!(!cargo_q(&["definitely-not-a-cargo-command"]).success());
}

#[test]
fn failure_in_parallel_mode_exits_nonzero() {
    let status = cargo_q(&[
        "-p",
        "definitely-not-a-cargo-command",
        "locate-project",
        "--quiet",
    ]);
    assert!(!status.success());
}

#[test]
fn propagates_the_child_exit_code() {
    let status = cargo_q_in(outside_a_package(), &["locate-project", "--quiet"]);
    assert_eq!(status.code(), Some(101), "{status:?}");
}

#[test]
fn propagates_the_child_exit_code_in_parallel_mode() {
    let status = cargo_q_in(outside_a_package(), &["-p", "locate-project", "--quiet"]);
    assert_eq!(status.code(), Some(101), "{status:?}");
}

#[test]
fn successful_command_exits_zero() {
    assert!(cargo_q(&["locate-project", "--quiet"]).success());
}

/// A failure stops the run, and the summary accounts for what never started.
#[test]
fn stops_at_the_first_failure() {
    let output = cargo_q_output_in(outside_a_package(), &["locate-project --quiet", "version"]);
    assert_eq!(output.status.code(), Some(101), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("1 skipped"), "{stdout}");
}

#[test]
fn keep_going_runs_the_rest_of_the_list() {
    let output = cargo_q_output_in(
        outside_a_package(),
        &["-k", "locate-project --quiet", "version"],
    );
    // The failure is still what the shell sees, even though the run finished.
    assert_eq!(output.status.code(), Some(101), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("1 succeeded, 1 failed, 0 skipped"),
        "{stdout}"
    );
}

/// A failure reports its exit code on the line that introduces it.
#[test]
fn failure_reports_its_exit_code() {
    let output = cargo_q_output_in(outside_a_package(), &["locate-project"]);
    assert_eq!(output.status.code(), Some(101), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("failed: cargo locate-project (exit 101)"),
        "{stdout}"
    );
}

/// With `--keep-going` several commands can fail, but only the first one's
/// code reaches the shell, so each failure line carries its own.
#[test]
fn keep_going_labels_every_failure_with_its_exit_code() {
    let output = cargo_q_output_in(
        outside_a_package(),
        &[
            "-k",
            "locate-project --quiet",
            "metadata --quiet",
            "version",
        ],
    );
    assert_eq!(output.status.code(), Some(101), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.matches("(exit 101)").count(),
        2,
        "both failures carry their own code: {stdout}"
    );
    assert!(
        stdout.contains("1 succeeded, 2 failed, 0 skipped"),
        "{stdout}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn executor_still_exports_options() {
    let options: cargo_q::executor::Options = cargo_q::options::Options::default();
    assert_eq!(options.repeat, 1);
}

#[test]
fn parallel_verbose_dry_run_warns_and_prints_the_plan() {
    let output = cargo_q_output(&["-vpn", "check"]);
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr.matches("warning: -v/--verbose").count(),
        1,
        "{stderr}"
    );
    assert_eq!(
        output.stdout,
        b"1 command(s), in parallel:\n  cargo check\n"
    );
}

/// A dry run spawns nothing, so a command that would fail still exits zero.
#[test]
fn dry_run_prints_the_plan_without_running_anything() {
    let output = cargo_q_output_in(
        outside_a_package(),
        &["--dry-run", "locate-project --quiet", "version"],
    );
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("cargo locate-project --quiet"), "{stdout}");
    assert!(stdout.contains("cargo version"), "{stdout}");
}

#[test]
fn dry_run_shows_spaces_and_empty_arguments() {
    let output = cargo_q_output(&[
        "-n",
        r#"run -- "hello world" ''"#,
        "check",
        "--manifest-path=my project/Cargo.toml",
    ]);
    assert!(output.status.success(), "{output:?}");
    let plan = String::from_utf8(output.stdout).unwrap();
    assert!(plan.contains(r#"cargo run -- "hello world" """#), "{plan}");
    assert!(
        plan.contains(r#"cargo check "--manifest-path=my project/Cargo.toml""#),
        "{plan}"
    );
}

#[test]
fn malformed_group_is_reported_before_any_plan() {
    let output = cargo_q_output(&["-n", "check", "run -- 'hello world"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unclosed"));
}

/// The parser cannot always tell an argument from a subcommand name, so a dry
/// run is how to see that `--features test` grew a second command.
#[test]
fn dry_run_reveals_a_token_read_as_a_new_command() {
    let output = cargo_q_output(&["--dry-run", "build", "--features", "test"]);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("cargo build --features"), "{stdout}");
    assert!(stdout.contains("cargo test"), "{stdout}");
}

#[test]
fn unknown_bare_token_exits_nonzero() {
    let output = cargo_q_output(&["build", "--features", "f1"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("is not a cargo subcommand"), "{stderr}");
}

/// A round is the whole list, so every command runs once per round.
#[test]
fn repeat_runs_the_whole_list_once_per_round() {
    let output = cargo_q_output(&["--repeat", "3", "version"]);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.matches("cargo version").count(), 3, "{stdout}");
}

/// A failure ends the run, so the later rounds never start.
#[test]
fn a_failure_stops_the_later_rounds() {
    let output = cargo_q_output_in(
        outside_a_package(),
        &["--repeat", "3", "locate-project --quiet", "version"],
    );
    assert_eq!(output.status.code(), Some(101), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.matches("cargo version").count(), 0, "{stdout}");
    // The rounds that never ran are part of the plan, so they are skipped.
    assert!(stdout.contains("5 skipped"), "{stdout}");
}

/// `--keep-going` runs the rest of the list, and the later rounds too.
#[test]
fn keep_going_runs_every_round() {
    let output = cargo_q_output_in(
        outside_a_package(),
        &["-k", "--repeat", "3", "locate-project --quiet", "version"],
    );
    // The failure is still what the shell sees, even though the run finished.
    assert_eq!(output.status.code(), Some(101), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.matches("cargo version").count(), 3, "{stdout}");
}

/// The rounds run one after another, so there is nothing for `--parallel`
/// to do.
#[test]
fn repeat_and_parallel_are_mutually_exclusive() {
    let output = cargo_q_output(&["--repeat", "3", "-p", "version"]);
    assert!(!output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("cannot be used with"), "{stderr}");
}

/// A dry run shows how many rounds the list would go through.
#[test]
fn dry_run_shows_the_rounds() {
    let output = cargo_q_output(&["--repeat", "3", "--dry-run", "check", "test"]);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("2 command(s) x 3 rounds"), "{stdout}");
    assert!(stdout.contains("cargo check"), "{stdout}");
    assert!(stdout.contains("cargo test"), "{stdout}");
}

/// Install a `cargo` wrapper that records its pid and then stalls by replacing
/// itself with `sleep`, so cargo-q stays blocked inside name resolution for
/// `seconds`. `exec` keeps the pid and drops the shell, whose SIGINT handling
/// differs between platforms (`bash` on macOS, `dash` on Linux).
#[cfg(unix)]
fn stalling_cargo(dir: &Path, seconds: u32) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let script = dir.join("stalling-cargo");
    let pid_file = dir.join("stalling-cargo.pid");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho $$ > '{}'\nexec sleep {seconds}\n",
            pid_file.display()
        ),
    )
    .expect("write wrapper");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
        .expect("make wrapper executable");
    pid_file
}

/// Cargo's default aliases must not start a discovery process. Keep the
/// original spelling so Cargo can still apply local configuration.
#[cfg(unix)]
#[test]
fn built_in_aliases_skip_discovery() {
    let dir = OutsidePackage::new();
    let fake = write_script(&dir.0, "record-cargo", r#"echo "$*" >> calls"#);
    let status = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .args(["check", "b", "c", "d", "r", "rm", "t"])
        .current_dir(&dir.0)
        .env("CARGO", fake)
        .output()
        .expect("run cargo-q")
        .status;
    assert!(status.success());
    assert_eq!(
        std::fs::read_to_string(dir.0.join("calls")).unwrap(),
        "check\nb\nc\nd\nr\nrm\nt\n"
    );
}

/// A descendant keeps both output descriptors open long after the command
/// exits. The command's own failure and final bytes must arrive promptly.
#[cfg(unix)]
#[test]
fn inherited_pipe_does_not_delay_reaping() {
    let dir = OutsidePackage::new();
    let fake = write_script(
        &dir.0,
        "background-cargo",
        r#"
        sleep 30 &
        echo $! > background.pid
        printf 'last stdout'
        printf ' and stderr' >&2
        exit 37
    "#,
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .args(["check", "test"])
        .current_dir(&dir.0)
        .env("CARGO", fake)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("run cargo-q");

    let pid = wait_for_pid(&dir.0.join("background.pid"));
    let _cleanup = KillOnDrop(Some(pid));
    let status = wait_for_exit(&mut child, std::time::Duration::from_secs(5));
    assert_eq!(status.code(), Some(37));
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        stdout.matches("last stdout and stderr").count(),
        1,
        "{stdout}"
    );
    assert!(stdout.contains("1 skipped"), "{stdout}");
}

/// Interrupting a lookup must reap the listing process even for a dry run.
/// The signal goes to cargo-q alone, so its handler must forward it.
#[cfg(unix)]
#[test]
fn interrupt_during_name_resolution_exits_interrupted() {
    let dir = OutsidePackage::new();
    let pid_file = stalling_cargo(&dir.0, 30);

    let mut child = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .args(["-n", "check", "some-third-party"])
        .env("CARGO", dir.0.join("stalling-cargo"))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run cargo-q");

    let pid = wait_for_pid(&pid_file);
    let mut cleanup = KillOnDrop(Some(pid));
    let signalled = unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGINT) };
    assert_eq!(signalled, 0, "send SIGINT to cargo-q");

    let status = wait_for_exit(&mut child, std::time::Duration::from_secs(5));
    assert_eq!(status.code(), Some(130));
    assert!(!process_alive(pid), "listing still running after SIGINT");
    cleanup.0 = None;
    let output = child.wait_with_output().expect("wait for cargo-q");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[cfg(unix)]
fn child_sigterm(args: &[&str], expected: i32) -> String {
    let dir = outside_a_package();
    let fake = write_script(
        &dir.0,
        "cargo",
        r#"
        case "$1" in
            fmt) kill -TERM $$ ;;
            test) exit 17 ;;
            check) exit 0 ;;
        esac
        "#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .current_dir(&dir.0)
        .env("CARGO", fake)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(expected), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("failed: cargo fmt (exit 143)"), "{stdout}");
    assert!(!stdout.contains("interrupted"), "{stdout}");
    stdout
}

#[cfg(unix)]
#[test]
fn child_sigterm_counts_as_a_failure_in_each_round() {
    let stdout = child_sigterm(&["-k", "--timings", "--repeat=2", "fmt", "check"], 143);
    assert!(stdout.contains("cargo fmt  2 run(s), min "), "{stdout}");
    assert!(stdout.contains("cargo check  2 run(s), min "), "{stdout}");
    assert!(
        stdout.contains("Rounds: 0 passed, 2 failed, 0 skipped"),
        "{stdout}"
    );
    assert!(stdout.contains("Failure rate: 100.0%"), "{stdout}");
}

#[cfg(unix)]
#[test]
fn child_sigterm_preserves_parallel_results() {
    let stdout = child_sigterm(&["-pk", "--timings", "fmt", "check"], 143);
    assert!(
        stdout.contains("1 succeeded, 1 failed, 0 skipped"),
        "{stdout}"
    );
    assert!(stdout.contains("s  cargo fmt\n"), "{stdout}");
    assert!(stdout.contains("s  cargo check\n"), "{stdout}");
}

#[cfg(unix)]
#[test]
fn child_sigterm_keeps_the_first_failure_and_continues() {
    let stdout = child_sigterm(&["-kv", "test", "fmt", "check"], 17);
    assert!(
        stdout.contains("1 succeeded, 2 failed, 0 skipped"),
        "{stdout}"
    );
}

/// SIGTERM sent to cargo-q follows the Ctrl-C path. The handler stops
/// the cargo process group and cargo-q exits 130.
#[cfg(unix)]
#[test]
fn sigterm_kills_the_child_and_exits_interrupted() {
    use std::time::Duration;

    let dir = OutsidePackage::new();
    // Long enough that a missed signal cannot look like a clean exit.
    let pid_file = stalling_cargo(&dir.0, 30);

    let mut cargo_q = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .args(["--timings", "--repeat=3", "version", "check"])
        .env("CARGO", dir.0.join("stalling-cargo"))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run cargo-q");

    let worker_pid = wait_for_pid(&pid_file);
    // The child is in its own process group, so a failed test must kill it
    // itself. Disarmed only after we have seen it die.
    let mut reap_worker = KillOnDrop(Some(worker_pid));

    let signalled = unsafe { libc::kill(cargo_q.id() as libc::pid_t, libc::SIGTERM) };
    assert_eq!(signalled, 0, "send SIGTERM to cargo-q");

    let status = wait_for_exit(&mut cargo_q, Duration::from_secs(5));
    let stderr = {
        let mut buf = String::new();
        if let Some(mut err) = cargo_q.stderr.take() {
            use std::io::Read;
            err.read_to_string(&mut buf).expect("read stderr");
        }
        buf
    };
    assert_eq!(status.code(), Some(130), "{stderr}");
    assert!(
        !process_alive(worker_pid),
        "child cargo pid {worker_pid} still running after SIGTERM"
    );
    reap_worker.0 = None;
    let output = cargo_q.wait_with_output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("Rounds: 0 passed, 0 failed, 1 interrupted, 2 skipped"),
        "{stdout}"
    );
    assert!(!stdout.contains("Failure rate:"));
    assert!(!stdout.contains("failed: cargo"));
    assert!(!stdout.contains("run(s), min "));
}

/// The terminal's Ctrl-C reaches a verbose child because it shares our
/// process group: the child is interrupted even though we did not forward
/// anything to it, and cargo-q knows it was interrupted.
#[cfg(target_os = "linux")]
#[test]
fn the_terminal_reaches_a_verbose_child() {
    use std::io::Write;
    use std::time::{Duration, Instant};

    let dir = OutsidePackage::new();
    let ready_file = dir.0.join("ready");
    let interrupted_file = dir.0.join("interrupted");
    let fake = write_script(
        &dir.0,
        "interrupting-cargo",
        &format!(
            "trap 'echo interrupted > {}; exit 42' INT\n\
             echo ready > {}\n\
             sleep 5\n",
            interrupted_file.display(),
            ready_file.display()
        ),
    );

    // `script` runs the command with a pseudo terminal of its own.
    let mut script = Command::new("script")
        .args([
            "-qec",
            &format!("{} -v version", env!("CARGO_BIN_EXE_cargo-q")),
            "/dev/null",
        ])
        .env("CARGO", &fake)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("run script");

    // Wait until the child has its trap in place, then press Ctrl-C on the
    // terminal: the terminal signals the whole foreground group, which is
    // ours and the child's.
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready_file.exists() {
        assert!(Instant::now() < deadline, "the child cargo never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    if let Some(stdin) = script.stdin.as_mut() {
        stdin.write_all(b"\x03").expect("press Ctrl-C");
        stdin.flush().expect("flush Ctrl-C");
    }

    let deadline = Instant::now() + Duration::from_secs(5);
    while !interrupted_file.exists() {
        assert!(
            Instant::now() < deadline,
            "the terminal never reached the child"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let status = script.wait().expect("wait for cargo-q");
    // The child caught the interrupt and left a code of its own, but cargo-q
    // was interrupted as well, so that is what it reports.
    assert_eq!(status.code(), Some(130), "{status:?}");
}

/// A verbose child keeps our process group, so a signal sent to us alone has
/// to reach it on its own: the first interrupt asks it to stop, a later one
/// takes it down.
///
/// The children it started are out of reach that way — the price of sharing
/// the group — but the terminal's Ctrl-C reaches all of them.
#[cfg(unix)]
#[test]
fn a_direct_interrupt_stops_a_verbose_child() {
    use std::time::Duration;

    let dir = OutsidePackage::new();
    let child_pid_file = dir.0.join("child.pid");
    let grandchild_pid_file = dir.0.join("grandchild.pid");
    // The child ignores SIGINT, so only the kill can end it.
    let fake = write_script(
        &dir.0,
        "stubborn-cargo",
        &format!(
            "trap '' INT\n\
             echo $$ > '{}'\n\
             sh -c 'trap \"exit 42\" INT; sleep 5' &\n\
             echo $! > '{}'\n\
             wait\n",
            child_pid_file.display(),
            grandchild_pid_file.display()
        ),
    );

    let mut cargo_q = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .args(["-v", "version"])
        .env("CARGO", &fake)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run cargo-q");

    let child_pid = wait_for_pid(&child_pid_file);
    let mut reap_child = KillOnDrop(Some(child_pid));
    let grandchild_pid = wait_for_pid(&grandchild_pid_file);
    // Kept armed: the grandchild is still running and has to be cleaned up.
    let _reap_grandchild = KillOnDrop(Some(grandchild_pid));

    // The first interrupt asks the child to stop; it ignores SIGINT.
    let cargo_q_pid = libc::pid_t::try_from(cargo_q.id()).expect("cargo-q pid");
    let signalled = unsafe { libc::kill(cargo_q_pid, libc::SIGINT) };
    assert_eq!(signalled, 0, "send SIGINT to cargo-q");
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        process_alive(child_pid),
        "the child died even though it ignores SIGINT"
    );

    // A later one takes it down.
    let signalled = unsafe { libc::kill(cargo_q_pid, libc::SIGINT) };
    assert_eq!(signalled, 0, "send SIGINT to cargo-q again");
    let status = wait_for_exit(&mut cargo_q, Duration::from_secs(5));
    assert_eq!(status.code(), Some(130), "{status:?}");
    assert!(!process_alive(child_pid), "child cargo still running");
    // What a verbose child started shares our group, so a signal sent to us
    // alone does not reach it.
    assert!(
        process_alive(grandchild_pid),
        "the grandchild should have survived a signal sent to cargo-q"
    );
    reap_child.0 = None;
}

/// A captured child leads its own process group, so a signal sent to us
/// takes down the grandchildren cargo started as well.
#[cfg(unix)]
#[test]
fn a_direct_interrupt_kills_the_grandchildren_of_a_captured_child() {
    use std::time::Duration;

    let dir = OutsidePackage::new();
    let child_pid_file = dir.0.join("child.pid");
    let grandchild_pid_file = dir.0.join("grandchild.pid");
    // The grandchild runs in the foreground on purpose. A background job of a
    // non-interactive shell has SIGINT set to ignore, and a signal ignored on
    // entry to a shell cannot be trapped, so it would outlive the interrupt no
    // matter what cargo-q did with the group.
    //
    // `exec` keeps the pid, so the recorded one is the process that has to
    // die, and it dies whichever way the interrupt arrives: before the exec
    // it is a shell with the default disposition, after it a `sleep` with the
    // default disposition. A `sleep` forked by a shell would be a different
    // process, and one forked after the signal was delivered would never see
    // it.
    let fake = write_script(
        &dir.0,
        "cargo-with-a-child",
        &format!(
            "echo $$ > '{}'\n\
             sh -c 'echo $$ > \"{}\"; exec sleep 5'\n",
            child_pid_file.display(),
            grandchild_pid_file.display()
        ),
    );

    let mut cargo_q = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .args(["version"])
        .env("CARGO", &fake)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run cargo-q");

    let child_pid = wait_for_pid(&child_pid_file);
    let mut reap_child = KillOnDrop(Some(child_pid));
    let grandchild_pid = wait_for_pid(&grandchild_pid_file);
    let mut reap_grandchild = KillOnDrop(Some(grandchild_pid));

    let cargo_q_pid = libc::pid_t::try_from(cargo_q.id()).expect("cargo-q pid");
    let signalled = unsafe { libc::kill(cargo_q_pid, libc::SIGINT) };
    assert_eq!(signalled, 0, "send SIGINT to cargo-q");

    let status = wait_for_exit(&mut cargo_q, Duration::from_secs(5));
    assert_eq!(status.code(), Some(130), "{status:?}");
    assert!(!process_alive(child_pid), "child cargo still running");
    // The grandchild is orphaned when the child dies, so it leaves the process
    // table only once whoever adopted it has reaped it. A zombie answers
    // `kill(pid, 0)`, so wait for it to go instead of looking once.
    assert!(
        wait_for_gone(grandchild_pid, Duration::from_secs(5)),
        "the grandchild of a captured child should have died with its group"
    );
    reap_child.0 = None;
    reap_grandchild.0 = None;
}

/// Write an executable shell script and return its path.
#[cfg(unix)]
fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}")).expect("write script");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("make script executable");
    path
}

/// Shell redirection creates the file before echo writes the PID. Wait for
/// the terminating newline so even a partial number cannot reach kill().
#[cfg(unix)]
#[track_caller]
fn wait_for_pid(path: &Path) -> libc::pid_t {
    use std::io::ErrorKind;
    use std::time::{Duration, Instant};

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                if let Some(line) = text.strip_suffix('\n') {
                    let pid = line
                        .parse()
                        .unwrap_or_else(|e| panic!("invalid PID in {path:?}: {e}"));
                    assert!(pid > 0, "invalid PID {pid} in {path:?}");
                    return pid;
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => panic!("cannot read {path:?}: {e}"),
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for PID in {path:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Kills `pid` on drop so a stalled `sleep` cannot outlive a failed test.
#[cfg(unix)]
struct KillOnDrop(Option<libc::pid_t>);

#[cfg(unix)]
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if let Some(pid) = self.0.take() {
            unsafe {
                libc::kill(pid, libc::SIGKILL);
            }
        }
    }
}

#[cfg(unix)]
fn wait_for_exit(child: &mut std::process::Child, timeout: std::time::Duration) -> ExitStatus {
    use std::time::Instant;

    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("wait for cargo-q") {
            return status;
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            panic!("cargo-q did not exit within {timeout:?}");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[cfg(unix)]
fn process_alive(pid: libc::pid_t) -> bool {
    let rc = unsafe { libc::kill(pid, 0) };
    if rc == 0 {
        return true;
    }
    // EPERM means the process exists and is owned by someone else.
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Wait for a process to leave the process table.
///
/// A process that is gone but not yet reaped is a zombie, and a zombie still
/// answers `kill(pid, 0)`, so the wait has to outlast the reaping.
#[cfg(unix)]
fn wait_for_gone(pid: libc::pid_t, timeout: std::time::Duration) -> bool {
    use std::time::Instant;

    let started = Instant::now();
    loop {
        if !process_alive(pid) {
            return true;
        }
        if started.elapsed() > timeout {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn ambiguity_warnings_leave_the_plan_on_stdout() {
    let output = cargo_q_output(&[
        "q",
        "-n",
        "build",
        "--features",
        "test",
        "run",
        "--",
        "clean",
    ]);
    assert!(output.status.success());
    let warnings = String::from_utf8(output.stderr).unwrap();
    assert_eq!(warnings.matches("warning:").count(), 2);
    assert!(warnings.contains("--features=test"));
    assert!(warnings.contains("\"run -- clean\""));
    assert_eq!(output.stdout, b"4 command(s), sequentially:\n  cargo build --features\n  cargo test\n  cargo run --\n  cargo clean\n");
}

#[test]
fn strict_rejects_the_whole_list_before_starting() {
    let output = cargo_q_output(&["--strict", "version", "run", "--", "check"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("error: 'check'"));
    let output = cargo_q_output(&["q", "--strict", "-n", "run", "--", "q", "check"]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        output.stdout,
        b"2 command(s), sequentially:\n  cargo run -- q\n  cargo check\n"
    );
}

#[test]
fn timings_are_opt_in_and_keep_input_order_in_parallel() {
    let output = cargo_q_output(&["--timings", "-p", "version", "locate-project", "--quiet"]);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains("Timings:"), "{stdout}");
    let times = stdout.split_once("\n\n").unwrap().1;
    let mut lines = times.lines();
    for command in ["cargo version", "cargo locate-project --quiet"] {
        let (seconds, name) = lines.next().unwrap().trim().split_once("s  ").unwrap();
        assert!(seconds.parse::<f64>().unwrap() >= 0.0);
        assert_eq!(name, command);
    }
    assert_eq!(lines.next(), Some(""));
    assert!(lines.next().unwrap().starts_with("Finished 2 command(s)"));

    let dry = cargo_q_output(&["--timings", "-n", "check", "--timings"]);
    assert!(dry.status.success());
    assert_eq!(
        dry.stdout,
        b"1 command(s), sequentially:\n  cargo check --timings\n"
    );
}

#[test]
fn repeat_is_counted_by_round_even_with_two_failures_per_round() {
    let output = cargo_q_output_in(
        outside_a_package(),
        &[
            "--timings",
            "-k",
            "--repeat",
            "2",
            "locate-project",
            "metadata",
            "version",
        ],
    );
    assert_eq!(output.status.code(), Some(101));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("cargo version  2 run(s), min "), "{stdout}");
    assert_eq!(stdout.matches(", avg ").count(), 3);
    assert_eq!(stdout.matches(", max ").count(), 3);
    assert_eq!(stdout.matches("[round 1/2]").count(), 2);
    assert!(stdout.contains("Failed commands:\n  cargo locate-project  2/2 failed  first exit 101\n  cargo metadata  2/2 failed  first exit 101"), "{stdout}");
    assert!(
        stdout.contains("Rounds: 0 passed, 2 failed, 0 skipped"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Failure rate: 100.0%\nFailed rounds: #1 #2\n"),
        "{stdout}"
    );
}

#[test]
fn repeat_stops_without_timing_skipped_commands() {
    let output = cargo_q_output_in(
        outside_a_package(),
        &["--timings", "--repeat", "3", "locate-project", "version"],
    );
    assert_eq!(output.status.code(), Some(101));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains("cargo version"), "{stdout}");
    assert!(stdout.contains("Rounds: 0 passed, 1 failed, 2 skipped"));
    assert!(stdout.contains("Failure rate: 100.0%"));
}

#[cfg(unix)]
#[test]
fn repeat_keeps_the_first_status_and_limits_the_failed_round_list() {
    let dir = OutsidePackage::new();
    let fake = write_script(
        &dir.0,
        "cargo-mixed",
        r#"
        if [ ! -f first ]; then touch first; exit 0; fi
        if [ ! -f second ]; then touch second; exit 7; fi
        exit 9
    "#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .args(["--repeat", "10", "-kv", "check"])
        .current_dir(&dir.0)
        .env("CARGO", fake)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(7));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("failed: cargo check (exit 9) [round 10/10]"),
        "{text}"
    );
    assert!(text.contains("cargo check  9/10 failed  first exit 7"));
    assert!(text.contains("Rounds: 1 passed, 9 failed, 0 skipped"));
    assert!(text.contains("Failure rate: 90.0%"));
    assert!(text.contains("Failed rounds: #2 #3 #4 #5 #6 #7 #8 #9 (+1 more)"));
    assert!(!text.contains("run(s), min "));
}

#[test]
fn literal_q_requires_a_preceding_command() {
    // Cargo supplies the first q. Only that marker is removed.
    let missing = cargo_q_output(&["q"]);
    assert_eq!(missing.status.code(), Some(2));
    let extra = cargo_q_output(&["q", "q"]);
    assert_eq!(extra.status.code(), Some(1));
    assert!(extra.stdout.is_empty());
    assert!(String::from_utf8_lossy(&extra.stderr).contains("a command must come first"));

    let output = cargo_q_output(&["q", "-n", "--strict", "test", "q", "test"]);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        output.stdout,
        b"2 command(s), sequentially:\n  cargo test q\n  cargo test\n"
    );
}

#[test]
fn strict_and_timings_reject_duplicates_and_values_before_execution() {
    for flag in ["--strict", "--timings"] {
        let attached = format!("{flag}=true");
        for args in [
            vec![flag, flag, "version"],
            vec![&attached, "version"],
            vec!["--repeat", flag, "version"],
        ] {
            let output = cargo_q_output(&args);
            assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
            assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        }
    }
}

#[test]
fn spawn_failure_stops_repeated_runs_even_with_keep_going() {
    let dir = outside_a_package();
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .current_dir(&dir.0)
        .env("CARGO", dir.0.join("missing-cargo"))
        .args(["--timings", "-k", "--repeat=3", "check", "test"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("0 succeeded, 1 failed, 5 skipped"),
        "{stdout}"
    );
    assert!(!stdout.contains("cargo test"), "{stdout}");
    assert!(!stdout.contains("(exit "), "{stdout}");
}

#[test]
fn first_failure_skips_the_rest_of_a_maximum_repeat() {
    let output = cargo_q_output_in(
        outside_a_package(),
        &["--timings", "--repeat=4294967295", "locate-project"],
    );
    assert_eq!(output.status.code(), Some(101));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("[round 1/4294967295]"), "{stdout}");
    assert!(
        stdout.contains("Rounds: 0 passed, 1 failed, 4294967294 skipped"),
        "{stdout}"
    );
    assert!(stdout.contains("1 run(s), min "), "{stdout}");
}

#[cfg(unix)]
#[test]
fn large_failure_keeps_the_tail_and_releases_it_before_the_next_round() {
    let dir = outside_a_package();
    let fake = write_script(
        &dir.0,
        "large-output",
        r#"
        if [ -f second ]; then echo second-error >&2; exit 23; fi
        touch second
        echo discarded-start
        head -c 600000 /dev/zero
        echo first-error >&2
        exit 19
    "#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .current_dir(&dir.0)
        .env("CARGO", fake)
        .args(["-k", "--repeat=2", "--timings", "check"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(19));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.matches("[... output truncated ...]").count(), 1);
    assert!(!stdout.contains("discarded-start"));
    assert_eq!(stdout.matches("first-error").count(), 1);
    assert_eq!(stdout.matches("second-error").count(), 1);
    assert!(stdout.contains("(exit 23) [round 2/2]"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn closed_progress_pipe_preserves_the_child_status() {
    // Close the reader before spawning so this cannot race the first write.
    let dir = outside_a_package();
    for (args, expected) in [
        (vec!["version"], 0),
        (vec!["--timings", "locate-project"], 101),
        (vec!["-pk", "version", "locate-project"], 101),
        (vec!["-v", "locate-project", "--quiet"], 101),
        (vec!["--help"], 1),
        (vec!["--version"], 1),
        (vec!["-n", "version"], 1),
    ] {
        let (reader, writer) = os_pipe::pipe().unwrap();
        drop(reader);
        let output = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
            .current_dir(&dir.0)
            .args(&args)
            .stdout(writer)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(expected), "{args:?}: {stderr}");
        assert!(!stderr.contains("panicked"), "{args:?}: {stderr}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn parallel_spawn_failure_stops_the_queue_even_with_keep_going() {
    let dir = outside_a_package();
    let workers = cargo_q::strategy::num_cpus();
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .current_dir(&dir.0)
        .env("CARGO", dir.0.join("missing-cargo"))
        .arg("-pk")
        .args(vec!["check"; workers + 2])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let starts = stdout.lines().filter(|line| line.starts_with('[')).count();
    assert!((1..=workers).contains(&starts), "{stdout}");
    let skipped = workers + 2 - starts;
    assert!(
        stdout.contains(&format!("{starts} failed, {skipped} skipped")),
        "{stdout}"
    );
}

#[cfg(unix)]
#[test]
fn interrupted_round_does_not_inflate_failure_rate_or_timings() {
    let dir = outside_a_package();
    let fake = write_script(
        &dir.0,
        "interrupt",
        r#"
        if [ ! -f first ]; then touch first; exit 0; fi
        if [ ! -f second ]; then touch second; exit 7; fi
        kill -INT $$
    "#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-q"))
        .current_dir(&dir.0)
        .env("CARGO", fake)
        .args(["--timings", "-k", "--repeat=4", "check"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(130));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("Rounds: 1 passed, 1 failed, 1 interrupted, 1 skipped"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Failure rate: 50.0%\nFailed rounds: #2\n"),
        "{stdout}"
    );
    assert!(stdout.contains("cargo check  2 run(s), min "), "{stdout}");
    assert!(
        stdout.contains("1 succeeded, 1 failed, 1 interrupted, 1 skipped"),
        "{stdout}"
    );
    assert!(!stdout.contains("Failed commands:"), "{stdout}");
}
