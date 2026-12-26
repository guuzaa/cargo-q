//! The two consoles share the same accounting. A command occupies one slot
//! throughout a run, even when the list is repeated billions of times.

use super::{failure_line, Colored, Completion};
use std::io::{self, Write};
use std::time::{Duration, Instant};

const ROUND_SAMPLE: usize = 8;

#[derive(Default)]
struct CommandStats {
    name: String,
    start: Option<Instant>,
    runs: u32,
    failures: u32,
    first_code: Option<i32>,
    elapsed: Duration,
    min: Duration,
    max: Duration,
}

impl CommandStats {
    fn record(&mut self, cmd: &str, success: bool, code: Option<i32>, elapsed: Duration) {
        if self.runs == 0 {
            self.name = cmd.replace(char::is_control, " ");
            self.min = elapsed;
        }
        self.runs += 1;
        self.elapsed += elapsed;
        self.min = self.min.min(elapsed);
        self.max = self.max.max(elapsed);
        if !success {
            if self.failures == 0 {
                self.first_code = code;
            }
            self.failures += 1;
        }
    }
}

pub(super) struct RunReport {
    pub total: usize,
    pub started: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub interrupted: usize,
    start: Instant,
    timings: bool,
    commands: Vec<CommandStats>,
    rounds: usize,
    passed_rounds: usize,
    failed_rounds: usize,
    last_failure: usize,
    sample: Vec<usize>,
}

impl RunReport {
    pub fn new(total: usize, slots: usize, timings: bool) -> Self {
        Self {
            total,
            started: 0,
            succeeded: 0,
            failed: 0,
            interrupted: 0,
            start: Instant::now(),
            timings,
            commands: (0..slots).map(|_| CommandStats::default()).collect(),
            rounds: total.div_ceil(slots.max(1)),
            passed_rounds: 0,
            failed_rounds: 0,
            last_failure: 0,
            sample: Vec::new(),
        }
    }

    pub fn start(&mut self, id: usize) {
        self.started += 1;
        if let Some(slot) = self.commands.get_mut(id) {
            slot.start = Some(Instant::now());
        }
    }

    // Repeat runs in order and never overlaps rounds. Parallel runs have
    // only one round, regardless of the order in which workers finish.
    fn round(&self) -> usize {
        self.started.div_ceil(self.commands.len().max(1))
    }

    /// Only completed attempts contribute timings or failure statistics.
    pub fn finish(&mut self, id: usize, cmd: &str, result: Completion) -> Option<String> {
        let code = match result {
            Completion::Interrupted => {
                self.interrupted += 1;
                return Some(self.heading(format!("interrupted: {cmd}")));
            }
            Completion::Success => None,
            Completion::Failure(code) => code,
        };
        let success = result == Completion::Success;
        if let Some(slot) = self.commands.get_mut(id) {
            let elapsed = slot.start.take().map_or(Duration::ZERO, |t| t.elapsed());
            slot.record(cmd, success, code, elapsed);
        }
        if success {
            self.succeeded += 1;
            // An interrupt between commands must not turn a partial round
            // into a pass. Only the last command can complete a round.
            if self.rounds > 1 && id + 1 == self.commands.len() && self.last_failure != self.round()
            {
                self.passed_rounds += 1;
            }
            return None;
        }
        self.failed += 1;
        if self.rounds > 1 {
            let round = self.round();
            if self.last_failure != round {
                self.last_failure = round;
                self.failed_rounds += 1;
                if self.sample.len() < ROUND_SAMPLE {
                    self.sample.push(round);
                }
            }
        }
        Some(self.heading(failure_line(cmd, code)))
    }

    fn heading(&self, mut line: String) -> String {
        if self.rounds > 1 {
            line.push_str(&format!(" [round {}/{}]", self.round(), self.rounds));
        }
        line
    }

    pub fn print(&self) {
        let mut out = io::stdout().lock();
        // This runs from Drop, including after a downstream reader exits.
        let _ = self.write(&mut out).and_then(|()| out.flush());
    }

    fn write(&self, out: &mut impl Write) -> io::Result<()> {
        let elapsed = self.start.elapsed().as_secs_f64();
        let status = if crate::process::was_interrupted() {
            "Interrupted".yellow()
        } else if self.succeeded == self.total {
            "Finished".green()
        } else {
            "Failed".red()
        };

        if self.timings && self.succeeded + self.failed > 0 {
            writeln!(out)?;
            for cmd in self.commands.iter().filter(|c| c.runs > 0) {
                if self.rounds > 1 {
                    writeln!(
                        out,
                        "  {}  {} run(s), min {:.3}s, avg {:.3}s, max {:.3}s",
                        cmd.name,
                        cmd.runs,
                        cmd.min.as_secs_f64(),
                        cmd.elapsed.as_secs_f64() / f64::from(cmd.runs),
                        cmd.max.as_secs_f64()
                    )?;
                } else {
                    writeln!(out, "  {:.3}s  {}", cmd.elapsed.as_secs_f64(), cmd.name)?;
                }
            }
            if self.rounds == 1 && self.succeeded == self.total {
                writeln!(out)?;
            }
        }
        if self.failed > 1 {
            writeln!(out, "\nFailed commands:")?;
            for cmd in self.commands.iter().filter(|c| c.failures > 0) {
                write!(out, "  {}", cmd.name)?;
                if self.rounds > 1 {
                    write!(out, "  {}/{} failed", cmd.failures, cmd.runs)?;
                }
                if let Some(code) = cmd.first_code {
                    let label = if cmd.failures > 1 {
                        "first exit"
                    } else {
                        "exit"
                    };
                    write!(out, "  {label} {code}")?;
                }
                writeln!(out)?;
            }
        }
        if self.rounds > 1 {
            let counted = self.passed_rounds + self.failed_rounds;
            // A round that already failed under -k stays failed even if a
            // later command was interrupted. Never count the same round twice.
            let interrupted = self.round().saturating_sub(counted);
            write!(
                out,
                "\nRounds: {} passed, {} failed",
                self.passed_rounds, self.failed_rounds
            )?;
            if interrupted > 0 {
                write!(out, ", {interrupted} interrupted")?;
            }
            writeln!(
                out,
                ", {} skipped",
                self.rounds.saturating_sub(self.round())
            )?;
            if !self.sample.is_empty() {
                writeln!(
                    out,
                    "Failure rate: {:.1}%",
                    100.0 * self.failed_rounds as f64 / counted as f64
                )?;
                write!(out, "Failed rounds:")?;
                for round in &self.sample {
                    write!(out, " #{round}")?;
                }
                if self.failed_rounds > self.sample.len() {
                    write!(out, " (+{} more)", self.failed_rounds - self.sample.len())?;
                }
                writeln!(out)?;
            }
        }
        if self.succeeded != self.total {
            write!(
                out,
                "\n{} succeeded, {} failed",
                self.succeeded, self.failed
            )?;
            if self.interrupted > 0 {
                write!(out, ", {} interrupted", self.interrupted)?;
            }
            writeln!(out, ", {} skipped", self.total.saturating_sub(self.started))?;
        }
        writeln!(out, "{status} {} command(s) in {elapsed:.2}s", self.total)
    }
}
