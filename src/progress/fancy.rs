//! Progress reporting for a "fancy" console, with progress bar etc.

use super::{failure_line, print_summary, truncate, Progress, Tail};
use std::collections::VecDeque;
use std::io::{self, IsTerminal, Write};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Currently running command, as tracked for progress updates.
struct Task {
    id: usize,
    /// When the task started running.
    start: Instant,
    /// Status message for the task.
    message: String,
}

/// Progress implementation for "fancy" console, with progress bar etc.
/// Each time it prints, it clears from the cursor to the end of the console,
/// prints the status text, and then moves the cursor back up to the start
/// position. This means on errors etc. we can clear any status by clearing
/// the console too.
pub struct ConsoleProgress {
    state: Arc<Mutex<FancyState>>,
    /// Per-command capture, locked independently of the UI state so a chunk
    /// of cargo output does not contend with the progress-bar thread.
    outputs: Vec<Mutex<Tail>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Screen updates happen after this duration passes, to reduce the amount
/// of printing in the case of rapid updates. This helps with terminal flicker.
const UPDATE_DELAY: Duration = Duration::from_millis(50);

/// If there are no updates for this duration, the progress will print anyway.
/// This lets the progress show ticking timers for long-running tasks so things
/// do not appear hung.
const TIMEOUT_DELAY: Duration = Duration::from_millis(500);

// At the top left, clearing to the end of the screen sends the whole frame
// into tmux scrollback. Erase the first row separately, clear the rows below
// it, then return to column zero of the first row.
const CLEAR_FRAME: &[u8] = b"\r\x1b[K\n\x1b[J\x1b[A";

impl ConsoleProgress {
    pub fn new(total: usize, slots: usize) -> Self {
        let state = FancyState::new(total);
        let dirty_cond = Arc::clone(&state.dirty_cond);
        let state = Arc::new(Mutex::new(state));

        // Thread to debounce status updates -- waits a bit, then prints after
        // any dirty state. Stdout writes happen without the state lock so a
        // slow terminal does not stall cargo's pipe.
        let thread = std::thread::spawn({
            let state_lock = Arc::clone(&state);
            move || loop {
                let (frame, done) =
                    next_frame(state_lock.lock().unwrap(), &dirty_cond, UPDATE_DELAY);
                if !frame.is_empty() {
                    let mut out = io::stdout();
                    out.write_all(&frame).unwrap();
                    out.flush().unwrap();
                }
                if done {
                    break;
                }
            }
        });

        ConsoleProgress {
            state,
            outputs: (0..slots).map(|_| Mutex::new(Tail::new())).collect(),
            thread: Some(thread),
        }
    }
}

/// Refresh idle timers periodically. Coalesce rapid changes for one fixed
/// interval, but let cleanup wake either wait immediately.
fn next_frame(
    state: MutexGuard<'_, FancyState>,
    changed: &Condvar,
    delay: Duration,
) -> (Vec<u8>, bool) {
    let (mut state, _) = changed
        .wait_timeout_while(state, TIMEOUT_DELAY, |s| !s.done && !s.dirty)
        .unwrap();
    if state.dirty && !state.done {
        (state, _) = changed
            .wait_timeout_while(state, delay, |s| !s.done)
            .unwrap();
    }
    if state.done {
        // Flush failures and erase any live bar without drawing another one.
        (std::mem::take(&mut state.pending), true)
    } else {
        (state.take_frame(get_cols()), false)
    }
}

impl Progress for ConsoleProgress {
    fn task_started(&self, id: usize, cmd: &str) {
        self.state.lock().unwrap().task_started(id, cmd);
    }

    fn task_output(&self, id: usize, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        if let Some(buf) = self.outputs.get(id) {
            buf.lock().unwrap().push(data);
        }
    }

    fn task_finished(&self, id: usize, cmd: &str, success: bool, code: Option<i32>) {
        let captured = self.outputs.get(id).map(|buf| {
            let mut buf = buf.lock().unwrap();
            if success {
                buf.clear();
                None
            } else {
                Some(buf.take())
            }
        });
        self.state
            .lock()
            .unwrap()
            .task_finished(id, cmd, success, code, captured.flatten());
    }
}

impl Drop for ConsoleProgress {
    fn drop(&mut self) {
        let (success, started, total, start_time) = {
            let mut state = self.state.lock().unwrap();
            state.cleanup();
            (
                state.done_count,
                state.started_count,
                state.total,
                state.start_time,
            )
        };
        self.thread.take().unwrap().join().unwrap();
        print_summary(success, started, total, start_time);
    }
}

struct FancyState {
    done: bool,

    /// Text to print on the next update.
    /// Typically starts with the "clear any existing progress bar" sequence.
    pending: Vec<u8>,

    /// True when there is new progress to display.
    /// When set, will notify `dirty_cond`.
    dirty: bool,
    dirty_cond: Arc<Condvar>,

    total: usize,
    done_count: usize,
    failed_count: usize,
    started_count: usize,
    /// Commands that are currently executing.
    /// Pushed to as tasks are started, so it's always in order of age.
    tasks: VecDeque<Task>,
    start_time: Instant,
}

impl FancyState {
    fn new(total: usize) -> Self {
        Self {
            done: false,
            pending: Vec::new(),
            dirty: false,
            dirty_cond: Arc::new(Condvar::new()),
            total,
            done_count: 0,
            failed_count: 0,
            started_count: 0,
            tasks: VecDeque::new(),
            start_time: Instant::now(),
        }
    }

    fn dirty(&mut self) {
        if !self.dirty {
            self.dirty = true;
            self.dirty_cond.notify_one();
        }
    }

    fn task_started(&mut self, id: usize, cmd: &str) {
        self.started_count += 1;
        self.tasks.push_back(Task {
            id,
            start: Instant::now(),
            // A tab, newline or escape in a command must not move the cursor.
            message: cmd.replace(char::is_control, " "),
        });
        self.dirty();
    }

    fn task_finished(
        &mut self,
        id: usize,
        cmd: &str,
        success: bool,
        code: Option<i32>,
        captured: Option<Tail>,
    ) {
        if let Some(pos) = self.tasks.iter().position(|t| t.id == id) {
            self.tasks.remove(pos);
        }

        if success {
            self.done_count += 1;
            self.dirty();
            return;
        }

        self.failed_count += 1;
        let _ = writeln!(&mut self.pending, "{}", failure_line(cmd, code));
        if let Some(tail) = captured {
            tail.append_to(&mut self.pending);
        }
        self.dirty();
    }

    fn cleanup(&mut self) {
        self.done = true;
        self.dirty_cond.notify_one();
    }

    /// Build the next progress frame and hand it back so the caller can write
    /// it to stdout without holding the state lock.
    fn take_frame(&mut self, max_cols: usize) -> Vec<u8> {
        self.dirty = false;
        // Cursor-up counts one row per newline. Leave the last column unused
        // so a terminal that wraps immediately cannot add another row.
        let available = max_cols.saturating_sub(1);
        let failed = self.failed_count;
        let completed = self.done_count + failed;
        let running = self.tasks.len();
        let buf = &mut self.pending;
        let Some(status) = status_line(completed, running, failed, self.total, available) else {
            // Clear the last frame once and keep printing failures while paused.
            return std::mem::take(buf);
        };
        if !at_column_zero(buf) {
            buf.push(b'\n');
        }
        let _ = writeln!(buf, "{status}");
        let mut lines = 1;

        let max_tasks = 8;
        let now = Instant::now();
        for task in self.tasks.iter().take(max_tasks) {
            let delta = now.duration_since(task.start).as_secs();
            let _ = writeln!(buf, "{}", task_message(&task.message, delta, available));
            lines += 1;
        }

        if self.tasks.len() > max_tasks {
            let remaining = self.tasks.len() - max_tasks;
            let more = format!("...and {remaining} more");
            if more.len() <= available {
                let _ = writeln!(buf, "{more}");
                lines += 1;
            }
        }

        // Move cursor up to the first printed line, for overprinting.
        let _ = write!(buf, "\x1b[{lines}A");

        let frame = std::mem::take(buf);
        buf.extend_from_slice(CLEAR_FRAME);
        frame
    }
}

/// Fancy progress is used when stdout is a terminal.
#[inline]
pub fn enabled() -> bool {
    io::stdout().is_terminal()
}

/// True when the next write to `buf` starts at column 0.
///
/// After the clear sequence the cursor is already at column 0,
/// so the progress bar can be drawn immediately. Failure output that does
/// not end in a newline would otherwise share a line with the bar.
fn at_column_zero(buf: &[u8]) -> bool {
    buf.is_empty() || buf.ends_with(b"\n") || buf == CLEAR_FRAME
}

/// Fit the bar around the actual counts, falling back to just the fraction.
fn status_line(
    completed: usize,
    running: usize,
    failed: usize,
    total: usize,
    available: usize,
) -> Option<String> {
    const MIN_BAR: usize = 10;
    const MAX_BAR: usize = 40;

    let fraction = format!("{completed}/{total}");
    if fraction.len() > available {
        return None;
    }
    let stats = if failed == 0 {
        format!("{fraction} done, {running} running")
    } else {
        format!("{fraction} done, {failed} failed, {running} running")
    };
    if stats.len() > available {
        return Some(fraction);
    }
    let width = available.saturating_sub(stats.len() + "[] ".len());
    if width < MIN_BAR {
        return Some(stats);
    }
    let bar = progress_bar(completed, running, total, width.min(MAX_BAR));
    Some(format!("[{bar}] {stats}"))
}

/// Reserve space for a useful command prefix before adding elapsed time.
fn task_message(message: &str, seconds: u64, max_cols: usize) -> String {
    let mut time_note = String::new();
    if seconds > 2 {
        let note = format!(" ({seconds}s)");
        if note.len() + 4 <= max_cols {
            time_note = note;
        }
    }
    let room = max_cols - time_note.len();
    let mut out = if message.len() <= room {
        message.to_owned()
    } else if room <= 3 {
        truncate(message, room).to_owned()
    } else {
        format!("{}...", truncate(message, room - 3))
    };
    out.push_str(&time_note);
    out
}

/// Render completed/running/pending counts as an ASCII progress bar.
fn progress_bar(completed: usize, running: usize, total: usize, bar_size: usize) -> String {
    let mut bar = String::with_capacity(bar_size);
    let mut sum: usize = 0;
    if total == 0 {
        return " ".repeat(bar_size);
    }
    let pending = total.saturating_sub(completed + running);
    for (count, ch) in [(completed, '='), (running, '-'), (pending, ' ')] {
        sum += count;
        // The multiply is done in a wider type: a run that repeats the list
        // many times over has a large total, and the product would overflow
        // on a 32-bit target as well as on a 64-bit one.
        let mut target_size = (sum as u128 * bar_size as u128 / total as u128) as usize;
        if count > 0 && target_size == bar.len() && target_size < bar_size {
            // Special case: for non-zero count, ensure we always get at least one tick.
            target_size += 1;
        }
        while bar.len() < target_size {
            bar.push(ch);
        }
    }
    bar
}

#[cfg(unix)]
fn get_cols() -> usize {
    use std::os::fd::AsRawFd;

    let fd = std::io::stdout().as_raw_fd();
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    let ret = unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut ws) };
    if ret < 0 {
        0
    } else {
        ws.ws_col as usize
    }
}

#[cfg(windows)]
fn get_cols() -> usize {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Console::{
        GetConsoleScreenBufferInfo, CONSOLE_SCREEN_BUFFER_INFO,
    };

    let handle = io::stdout().as_raw_handle();
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    if unsafe { GetConsoleScreenBufferInfo(handle, &mut info) } == 0 {
        return 0;
    }
    let window = info.srWindow;
    (i32::from(window.Right) - i32::from(window.Left) + 1) as usize
}

#[cfg(not(any(unix, windows)))]
fn get_cols() -> usize {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_wakes_a_pending_refresh_and_flushes_failures_once() {
        for live_bar in [false, true] {
            let state = Mutex::new(FancyState::new(1));
            let mut guard = state.lock().unwrap();
            let changed = Arc::clone(&guard.dirty_cond);
            guard.task_started(0, "cargo test");
            if live_bar {
                guard.take_frame(80);
            }
            let mut tail = Tail::new();
            tail.push(b"test output");
            guard.task_finished(0, "cargo test", false, Some(101), Some(tail));

            // Holding the lock until the wait starts makes cleanup race-free.
            // Use a long delay so the test doesn't depend on a 50 ms deadline.
            std::thread::scope(|scope| {
                scope.spawn(|| state.lock().unwrap().cleanup());
                let start = Instant::now();
                let (frame, done) = next_frame(guard, &changed, Duration::from_secs(10));
                assert!(start.elapsed() < Duration::from_secs(5));
                assert!(done);
                let mut expected = Vec::new();
                if live_bar {
                    expected.extend_from_slice(CLEAR_FRAME);
                }
                expected.extend_from_slice(b"failed: cargo test (exit 101)\ntest output\n");
                assert_eq!(frame, expected);
                assert!(state.lock().unwrap().pending.is_empty());
            });
        }
    }

    #[test]
    fn status_fits_the_space_left_after_counting() {
        let status = |available| status_line(1, 1, 0, 3, available);
        assert_eq!(
            status(80).unwrap(),
            "[=============-------------              ] 1/3 done, 1 running"
        );
        assert_eq!(status(32).unwrap(), "[===---    ] 1/3 done, 1 running");
        assert_eq!(status(31).unwrap(), "1/3 done, 1 running");
        assert_eq!(status(19).unwrap(), "1/3 done, 1 running");
        assert_eq!(status(18).unwrap(), "1/3");
        assert_eq!(status(3).unwrap(), "1/3");
        assert_eq!(status(2), None);

        let stats = "123/10000 done, 12 failed, 2 running";
        let failed = |available| status_line(123, 2, 12, 10000, available);
        assert_eq!(failed(stats.len()).unwrap(), stats);
        assert_eq!(failed(stats.len() - 1).unwrap(), "123/10000");
        assert_eq!(failed(8), None);
    }

    #[test]
    fn every_live_line_fits_and_the_cursor_returns_to_the_top() {
        let mut state = FancyState::new(100);
        for id in 0..10 {
            state.task_started(id, "cargo test\t--features=long-feature\nname");
        }
        for cols in 0..=100 {
            let frame = state.take_frame(cols);
            if cols <= "0/100".len() {
                assert!(frame.is_empty());
                continue;
            }
            let frame =
                std::str::from_utf8(frame.strip_prefix(CLEAR_FRAME).unwrap_or(&frame)).unwrap();
            let (display, up) = frame.split_once("\x1b[").unwrap();
            let rows = if cols > "...and 2 more".len() { 10 } else { 9 };
            assert_eq!(display.lines().count(), rows);
            assert_eq!(up, format!("{rows}A"));
            for line in display.lines() {
                assert!(line.len() < cols, "{cols} columns: {line:?}");
                assert!(!line.contains(char::is_control));
            }
        }
    }

    #[test]
    fn resizing_pauses_only_the_overlay_and_clears_it_once() {
        let mut state = FancyState::new(2);
        state.task_started(0, "cargo test");
        assert!(state.take_frame(80).starts_with(b"["));
        assert_eq!(state.take_frame(3), CLEAR_FRAME);
        assert!(state.take_frame(3).is_empty());

        let mut tail = Tail::new();
        tail.push(b"test output");
        state.task_finished(0, "cargo test", false, Some(101), Some(tail));
        assert_eq!(
            state.take_frame(3),
            b"failed: cargo test (exit 101)\ntest output\n"
        );
        assert!(!state.dirty);
        assert!(state.take_frame(4).starts_with(b"1/2\n"));
        let frame = state.take_frame(80);
        assert!(frame.strip_prefix(CLEAR_FRAME).unwrap().starts_with(b"["));
    }

    #[test]
    fn progress_bar_rendering() {
        // Don't crash if we show progress before having any tasks.
        assert_eq!(progress_bar(0, 0, 0, 10), "          ");

        // All pending.
        assert_eq!(progress_bar(0, 0, 100, 10), "          ");

        // Half running, half pending.
        assert_eq!(progress_bar(0, 50, 100, 10), "-----     ");

        // One completed, rest mixed.
        assert_eq!(progress_bar(1, 49, 100, 10), "=----     ");

        // All but one completed-or-running, one pending.
        assert_eq!(progress_bar(1, 98, 100, 10), "=-------- ");

        // Nothing pending.
        assert_eq!(progress_bar(1, 99, 100, 10), "=---------");
    }

    /// A run that repeats the list many times over has a large total, and
    /// the bar's arithmetic must not overflow, on a 32-bit target or a
    /// 64-bit one.
    #[test]
    fn progress_bar_with_a_huge_total() {
        let total = 1_000_000_000;
        let bar = progress_bar(1, 1, total, 40);
        assert_eq!(bar.chars().count(), 40);
        assert!(bar.starts_with('='), "{bar}");

        let total = usize::MAX;
        let bar = progress_bar(1, 1, total, 40);
        assert_eq!(bar.chars().count(), 40);
    }

    #[test]
    fn task_rendering() {
        assert_eq!(task_message("building foo.o", 0, 80), "building foo.o");
        assert_eq!(task_message("building foo.o", 0, 10), "buildin...");
        assert_eq!(task_message("building foo.o", 0, 5), "bu...");
    }

    #[test]
    fn task_rendering_with_time() {
        assert_eq!(task_message("building foo.o", 5, 80), "building foo.o (5s)");
        assert_eq!(task_message("building foo.o", 5, 10), "bu... (5s)");
        assert_eq!(task_message("building foo.o", 5, 8), "build...");
        assert_eq!(task_message("building foo.o", 5, 3), "bui");
        assert_eq!(task_message("cargo test", 5, 15), "cargo test (5s)");
        for cols in 0..=80 {
            assert!(task_message("cargo test --all-targets", u64::MAX, cols).len() <= cols);
        }
    }

    #[test]
    fn truncate_utf8() {
        let text = "utf8 progress bar: ━━━━━━━━━━━━";
        for len in 10..text.len() {
            // test passes if this doesn't panic
            truncate(text, len);
        }
    }

    #[test]
    fn column_zero_after_clear_or_newline() {
        assert!(at_column_zero(b""));
        assert!(at_column_zero(CLEAR_FRAME));
        assert!(at_column_zero(b"hello\n"));
        assert!(!at_column_zero(&[CLEAR_FRAME, b"hello"].concat()));
    }
}
