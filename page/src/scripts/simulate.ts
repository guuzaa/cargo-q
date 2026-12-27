/**
 * A rehearsal of a cargo-q run.
 *
 * Which commands run, and in which order, comes from cargo-q's own parser.
 * What is simulated is cargo itself: each command takes a while, prints what
 * cargo would print, and `cargo test` fails on purpose. The display follows
 * `src/progress/`: the overprinting status on a terminal, one line per
 * command with `--no-fancy` or `-v`, the failures, and the summary.
 */

import { quote } from './tokens';
import type { Command } from './wasm';

export interface RunOptions {
  parallel: boolean;
  keepGoing: boolean;
  /** The overprinting display and color: a terminal without `--no-fancy`. */
  fancy: boolean;
  verbose: boolean;
  repeat: number;
  timings: boolean;
}

export type TaskState = 'running' | 'ok' | 'fail' | 'interrupted' | 'skipped';

/** What the simulation needs from whoever shows it. */
export interface Host {
  write(text: string): void;
  sleep(ms: number): Promise<void>;
  stopped(): boolean;
  cols(): number;
  /** A command of the list changed state. */
  task(index: number, state: TaskState, round: number): void;
}

const R = '\x1b[0m';
const BOLD = '\x1b[1m';
const GREEN = '\x1b[32m';
const RED = '\x1b[31m';
const YELLOW = '\x1b[33m';
const OK = '\x1b[1;32m';
const ERR = '\x1b[1;31m';

const TICK = 80;
const ROOT = '/home/you/cargo-q';

interface Script {
  /** How long it takes, in milliseconds. */
  duration: number;
  /** The exit code it leaves; 0 is a success. */
  code: number;
  /** What cargo prints, with cargo's colors. */
  lines: string[];
}

const verb = (word: string, rest: string) => `${OK}${word.padStart(12)}${R} ${rest}`;
const compiling = verb('Compiling', `cargo-q v0.1.0 (${ROOT})`);
const finished = (profile: string, ms: number) =>
  verb('Finished', `\`${profile}\` profile [${profile === 'release' || profile === 'bench' ? 'optimized' : 'unoptimized + debuginfo'}] target(s) in ${(ms / 1000).toFixed(2)}s`);

// Cargo's argument parser rejects missing required values with 1.
// Options with an optional value reach Cargo's own validation (101).
const MISSING_VALUE = new Map<string, { usage: string; code: 1 | 101 }>([
  ['--features', { usage: '--features <FEATURES>', code: 1 }],
  ['-F', { usage: '--features <FEATURES>', code: 1 }],
  ['--profile', { usage: '--profile <PROFILE-NAME>', code: 1 }],
  ['--target-dir', { usage: '--target-dir <DIRECTORY>', code: 1 }],
  ['--manifest-path', { usage: '--manifest-path <PATH>', code: 1 }],
  ['-j', { usage: '--jobs <N>', code: 1 }],
  ['--jobs', { usage: '--jobs <N>', code: 1 }],
  ['-p', { usage: '--package [<SPEC>]', code: 101 }],
  ['--package', { usage: '--package [<SPEC>]', code: 101 }],
  ['--bin', { usage: '--bin [<NAME>]', code: 101 }],
  ['--test', { usage: '--test [<NAME>]', code: 101 }],
  ['--bench', { usage: '--bench [<NAME>]', code: 101 }],
  ['--example', { usage: '--example [<NAME>]', code: 101 }],
  ['--target', { usage: '--target [<TRIPLE>]', code: 101 }],
]);

const jitter = (ms: number) => Math.round(ms * (0.85 + Math.random() * 0.3));

/** What a cargo command does, here. */
export function script(command: Command): Script {
  const { name, args } = command;
  const last = args[args.length - 1];
  const missing = last === undefined ? undefined : MISSING_VALUE.get(last);
  if (missing && !args.includes('--')) {
    return {
      duration: 140,
      code: missing.code,
      lines: [
        `${ERR}error${R}: a value is required for '${YELLOW}${missing.usage}${R}' but none was supplied`,
        '',
        `For more information, try '${BOLD}--help${R}'.`,
      ],
    };
  }

  const release = args.includes('-r') || args.includes('--release');
  switch (name) {
    case 'fmt':
      return { duration: jitter(320), code: 0, lines: [] };
    case 'c':
    case 'check':
    case 'clippy': {
      const d = jitter(name === 'clippy' ? 1300 : 900);
      return { duration: d, code: 0, lines: [verb('Checking', `cargo-q v0.1.0 (${ROOT})`), finished('dev', d)] };
    }
    case 'b':
    case 'build': {
      const d = jitter(release ? 2100 : 1500);
      return { duration: d, code: 0, lines: [compiling, finished(release ? 'release' : 'dev', d)] };
    }
    case 'd':
    case 'doc': {
      const d = jitter(1200);
      return {
        duration: d,
        code: 0,
        lines: [verb('Documenting', 'cargo-q v0.1.0'), finished('dev', d), verb('Generated', `${ROOT}/target/doc/hello_q/index.html`)],
      };
    }
    case 'r':
    case 'run': {
      const d = jitter(1000);
      return {
        duration: d,
        code: 0,
        lines: [compiling, finished('dev', d), verb('Running', '`target/debug/cargo-q`'), 'Hello, world!'],
      };
    }
    case 'clean':
      return { duration: jitter(260), code: 0, lines: [verb('Removed', '312 files, 48.2MiB total')] };
    case 'tree':
      return { duration: jitter(300), code: 0, lines: [`cargo-q v0.1.0 (${ROOT})`, '└── lexopt v0.3.1'] };
    case 'update':
      return {
        duration: jitter(700),
        code: 0,
        lines: [verb('Updating', 'crates.io index'), verb('Locking', '0 packages to latest compatible versions')],
      };
    case 'bench': {
      const d = jitter(2400);
      return {
        duration: d,
        code: 0,
        lines: [compiling, finished('bench', d), verb('Running', 'benches/parse.rs'), 'test bench_split ... bench:       1,204 ns/iter (+/- 31)'],
      };
    }
    case 'watch':
      // It never ends on its own: Ctrl-C is the way out.
      return { duration: Number.POSITIVE_INFINITY, code: 0, lines: [`${BOLD}[Running 'cargo check']${R}`, verb('Checking', `cargo-q v0.1.0 (${ROOT})`), `${BOLD}[Finished running. Exit status: 0]${R}`] };
    case 't':
    case 'test':
      return args.includes('--no-run') ? testBuild() : testFailure();
    case 'nextest':
      return {
        duration: jitter(1500),
        code: 100,
        lines: [
          compiling,
          finished('test', 1100),
          `${OK}    Starting${R} 3 tests across 1 binary`,
          `${OK}        PASS${R} [   0.002s] cargo-q tests::adds`,
          `${OK}        PASS${R} [   0.002s] cargo-q tests::parses`,
          `${ERR}        FAIL${R} [   0.003s] cargo-q tests::multiplies`,
          `${ERR}error${R}: test run failed`,
        ],
      };
    default:
      return { duration: jitter(600), code: 0, lines: [] };
  }
}

function testBuild(): Script {
  const d = jitter(1400);
  return {
    duration: d,
    code: 0,
    lines: [compiling, finished('test', d), verb('Executable', 'unittests src/lib.rs (target/debug/deps/hello_q-3f2a1c9e)')],
  };
}

function testFailure(): Script {
  const d = jitter(1700);
  return {
    duration: d,
    code: 101,
    lines: [
      compiling,
      finished('test', d - 300),
      verb('Running', 'unittests src/lib.rs (target/debug/deps/hello_q-3f2a1c9e)'),
      '',
      'running 3 tests',
      `test tests::adds ... ${GREEN}ok${R}`,
      `test tests::parses ... ${GREEN}ok${R}`,
      `test tests::multiplies ... ${RED}FAILED${R}`,
      '',
      'failures:',
      '',
      '---- tests::multiplies stdout ----',
      "thread 'tests::multiplies' panicked at src/lib.rs:21:9:",
      'assertion `left == right` failed',
      '  left: 6',
      ' right: 7',
      '',
      `test result: ${RED}FAILED${R}. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out`,
      '',
      `${ERR}error${R}: test failed, to rerun pass \`--lib\``,
    ],
  };
}

const stripAnsi = (text: string) => text.replace(/\x1b\[[0-9;]*m/g, '');

export const display = (command: Command) =>
  ['cargo', command.name, ...command.args.map(quote)].join(' ');

/** The progress bar: done, running, and what is left (`progress_bar`). */
function progressBar(done: number, running: number, total: number, width: number): string {
  let bar = '';
  let sum = 0;
  for (const [count, ch] of [
    [done, '='],
    [running, '-'],
    [Math.max(0, total - done - running), ' '],
  ] as const) {
    sum += count;
    let size = Math.floor((sum * width) / total);
    if (count > 0 && size === bar.length && size < width) size += 1;
    while (bar.length < size) bar += ch;
  }
  return bar;
}

interface Job {
  command: Command;
  index: number;
  round: number;
}

interface Live extends Job {
  script: Script;
  start: number;
  shown: number;
}

/** Run a list of commands the way cargo-q would. Resolves to the exit code. */
export async function runCargoQ(commands: Command[], options: RunOptions, host: Host): Promise<number> {
  const { verbose } = options;
  const fancy = options.fancy && !verbose;
  const color = options.fancy;
  const paint = (text: string) => (color ? text : stripAnsi(text));

  const rounds = options.parallel ? 1 : Math.max(1, options.repeat);
  // Compute the next job from its position. Even a large repeat count
  // needs only one set of command statistics and the current live jobs.
  const total = commands.length * rounds;
  const stats = commands.map((command) => ({
    name: display(command), runs: 0, failures: 0, firstCode: null as number | null,
    min: Infinity, max: 0, sum: 0,
  }));
  const sample: number[] = [];
  let failedRounds = 0;
  let lastFailure = -1;
  const slots = options.parallel ? Math.min(commands.length, 8) : 1;
  const running: Live[] = [];

  let clock = 0;
  let succeeded = 0;
  let failed = 0;
  let started = 0;
  let firstCode: number | null = null;
  let pending = '';
  let onScreen = false;

  const record = (task: Live, code: number) => {
    const stat = stats[task.index];
    const elapsed = clock - task.start;
    stat.runs += 1;
    stat.sum += elapsed;
    stat.min = Math.min(stat.min, elapsed);
    stat.max = Math.max(stat.max, elapsed);
    if (code === 0) return;

    stat.failures += 1;
    stat.firstCode ??= code;
    failed += 1;
    if (lastFailure !== task.round) {
      lastFailure = task.round;
      failedRounds += 1;
      if (sample.length < 8) sample.push(task.round + 1);
    }
  };

  const frame = () => {
    const cols = host.cols();
    const width = Math.max(10, Math.min(40, cols - 30));
    const done = succeeded + failed;
    let text = onScreen ? '\r\x1b[J' : '';
    text += pending;
    pending = '';
    text += `[${progressBar(done, running.length, total, width)}] ${done}/${total} done, `;
    if (failed > 0) text += `${failed} failed, `;
    text += `${running.length} running\n`;
    let lines = 1;
    for (const task of running.slice(0, 8)) {
      const seconds = Math.floor((clock - task.start) / 1000);
      const note = seconds > 2 ? ` (${seconds}s)` : '';
      let message = display(task.command);
      if (message.length + note.length >= cols) message = `${message.slice(0, Math.max(0, cols - note.length - 4))}...`;
      text += `${message}${note}\n`;
      lines += 1;
    }
    if (running.length > 8) {
      text += `...and ${running.length - 8} more\n`;
      lines += 1;
    }
    host.write(`${text}\x1b[${lines}A`);
    onScreen = true;
  };

  const out = (text: string) => {
    if (fancy) pending += text;
    else host.write(text);
  };

  for (;;) {
    while (running.length < slots && started < total && !host.stopped() && (options.keepGoing || failed === 0)) {
      const index = started % commands.length;
      const job = { index, command: commands[index], round: Math.floor(started / commands.length) };
      started += 1;
      running.push({ ...job, script: script(job.command), start: clock, shown: 0 });
      host.task(job.index, 'running', job.round);
      if (!fancy) host.write(`${paint(`${BOLD}[${started}/${total}]${R}`)} ${display(job.command)}\n`);
    }
    if (running.length === 0 || host.stopped()) break;

    if (fancy) frame();
    await host.sleep(TICK);
    if (host.stopped()) break;
    clock += TICK;

    for (const task of [...running]) {
      const { duration, lines, code } = task.script;
      if (verbose) {
        // cargo owns the terminal: its output shows as it comes.
        const due = Number.isFinite(duration)
          ? Math.floor(((clock - task.start) / duration) * (lines.length + 1))
          : Math.floor((clock - task.start) / 400);
        while (task.shown < Math.min(due, lines.length)) host.write(`${lines[task.shown++]}\n`);
      }
      if (clock - task.start < duration) continue;

      running.splice(running.indexOf(task), 1);
      record(task, code);
      if (code === 0) {
        succeeded += 1;
        host.task(task.index, 'ok', task.round);
        continue;
      }
      firstCode ??= code;
      host.task(task.index, 'fail', task.round);
      const round = rounds > 1 ? ` [round ${task.round + 1}/${rounds}]` : '';
      out(`failed: ${display(task.command)} (exit ${code})${round}\n`);
      if (!verbose && lines.length > 0) out(`${lines.map(paint).join('\n')}\n`);
    }
  }

  const interrupted = host.stopped();
  for (const task of running) {
    host.task(task.index, 'interrupted', task.round);
    const round = rounds > 1 ? ` [round ${task.round + 1}/${rounds}]` : '';
    out(`interrupted: ${display(task.command)}${round}\n`);
  }
  const attempted = Math.ceil(started / commands.length);
  // Leave the split view on the last attempted round.
  for (let i = started; i < attempted * commands.length; i += 1) {
    host.task(i % commands.length, 'skipped', attempted - 1);
  }

  let tail = fancy && onScreen ? '\r\x1b[J' : '';
  tail += pending;
  if (options.timings && succeeded + failed > 0) {
    const seconds = (ms: number) => `${(ms / 1000).toFixed(3)}s`;
    tail += '\n';
    for (const stat of stats) {
      if (!stat.runs) continue;
      tail += rounds === 1
        ? `  ${seconds(stat.sum)}  ${stat.name}\n`
        : `  ${stat.name}  ${stat.runs} run(s), min ${seconds(stat.min)}, avg ${seconds(stat.sum / stat.runs)}, max ${seconds(stat.max)}\n`;
    }
    if (rounds === 1 && succeeded === total) tail += '\n';
  }
  if (failed > 1) {
    tail += '\nFailed commands:\n';
    for (const stat of stats) {
      if (!stat.failures) continue;
      tail += `  ${stat.name}`;
      if (rounds > 1) tail += `  ${stat.failures}/${stat.runs} failed`;
      if (stat.firstCode !== null) tail += `  ${stat.failures > 1 ? 'first exit' : 'exit'} ${stat.firstCode}`;
      tail += '\n';
    }
  }
  if (rounds > 1) {
    // Keep a real failure from earlier in the same -k round.
    const partial = running.length > 0 && lastFailure !== attempted - 1;
    const counted = attempted - Number(partial);
    const stopped = partial ? ', 1 interrupted' : '';
    tail += `\nRounds: ${counted - failedRounds} passed, ${failedRounds} failed${stopped}, ${rounds - attempted} skipped\n`;
    if (failedRounds) {
      tail += `Failure rate: ${(100 * failedRounds / counted).toFixed(1)}%\n`;
      const rest = failedRounds > sample.length ? ` (+${failedRounds - sample.length} more)` : '';
      tail += `Failed rounds: #${sample.join(' #')}${rest}\n`;
    }
  }
  if (succeeded !== total) {
    const stopped = running.length ? `, ${running.length} interrupted` : '';
    tail += `\n${succeeded} succeeded, ${failed} failed${stopped}, ${total - started} skipped\n`;
  }
  const status = interrupted
    ? paint(`${YELLOW}Interrupted${R}`)
    : succeeded === total
      ? paint(`${GREEN}Finished${R}`)
      : paint(`${RED}Failed${R}`);
  tail += `${status} ${total} command(s) in ${(clock / 1000).toFixed(2)}s\n`;
  host.write(tail);

  if (interrupted) return 130;
  return firstCode ?? 0;
}

/** Run one plain cargo command: its own output, as it comes. */
export async function runCargo(command: Command, host: Host): Promise<number> {
  const { duration, lines, code } = script(command);
  let clock = 0;
  let shown = 0;
  while (clock < duration) {
    await host.sleep(TICK);
    if (host.stopped()) return 130;
    clock += TICK;
    const due = Number.isFinite(duration)
      ? Math.floor((clock / duration) * (lines.length + 1))
      : Math.floor(clock / 400);
    while (shown < Math.min(due, lines.length)) host.write(`${lines[shown++]}\n`);
  }
  while (shown < lines.length) host.write(`${lines[shown++]}\n`);
  return code;
}
