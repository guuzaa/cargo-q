import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { commands, makePage, parser, settle, states, type, type FakePage } from './utils';

beforeAll(async () => {
  // The parser is a wasm module: it is loaded before the clock is faked.
  await parser();
});

afterEach(() => {
  vi.useRealTimers();
});

/** Type a line and let the run finish. */
async function run(page: FakePage, line: string): Promise<number> {
  const exited = page.nextExit();
  await type(page, line);
  await settle();
  return exited;
}

describe('the shell', () => {
  it('warns once before printing a parallel verbose dry run', async () => {
    vi.useFakeTimers();
    const page = makePage();
    expect(await run(page, 'cargo q -vpn check')).toBe(0);
    const text = page.terminal.text;
    expect(text.match(/warning: -v\/--verbose/g)).toHaveLength(1);
    expect(text.indexOf('1 command(s), in parallel:')).toBeGreaterThan(text.indexOf('warning:'));
  });

  it('shows the boundaries of quoted arguments', async () => {
    vi.useFakeTimers();
    const page = makePage();
    await type(page, `cargo q 'run -- "hello world" ""' check`);
    expect(commands(page)).toEqual(['cargo run -- "hello world" ""', 'cargo check']);
  });

  it('shows what cargo-q makes of the line', async () => {
    vi.useFakeTimers();
    const page = makePage();
    await type(page, 'cargo q fmt check');
    expect(commands(page)).toEqual(['cargo fmt', 'cargo check']);
  });

  it('runs built-in aliases like their full commands', async () => {
    vi.useFakeTimers();
    const page = makePage();
    expect(await run(page, 'cargo q c t b')).toBe(101);
    expect(states(page)).toEqual(['ok', 'fail', 'skipped']);
  });

  it('leaves the code of the first failure behind', async () => {
    vi.useFakeTimers();
    const page = makePage();
    expect(await run(page, 'cargo q check test build')).toBe(101);
    expect(states(page)).toEqual(['ok', 'fail', 'skipped']);
  });

  it('reports a line cargo-q rejects', async () => {
    vi.useFakeTimers();
    const page = makePage();
    expect(await run(page, 'cargo q build --features feature1')).toBe(1);
    expect(page.root.querySelector('.pill-error')?.textContent).toContain('is not a cargo subcommand');
  });

  it.each([
    ['--features', 1], ['-F', 1], ['--jobs', 1], ['-j', 1], ['--profile', 1],
    ['--target-dir', 1], ['--manifest-path', 1],
    ['--package', 101], ['-p', 101], ['--bin', 101], ['--test', 101],
    ['--bench', 101], ['--example', 101], ['--target', 101],
  ])('stops when cargo build lacks a value for %s', async (flag, code) => {
    vi.useFakeTimers();
    const page = makePage();
    expect(await run(page, `cargo q build ${flag} check`)).toBe(code);
    expect(states(page)).toEqual(['fail', 'skipped']);
    expect(page.terminal.text).toContain(`failed: cargo build ${flag} (exit ${code})`);
  });

  it('keeps the first missing-value error with -k', async () => {
    vi.useFakeTimers();
    const page = makePage();
    expect(await run(page, 'cargo q -k build --bench build --manifest-path check')).toBe(101);
    expect(states(page)).toEqual(['fail', 'fail', 'ok']);
  });

  it('accepts supplied values and passes options after -- to the program', async () => {
    vi.useFakeTimers();
    const page = makePage();
    expect(await run(page, 'cargo q "build --bench parse" check --target-dir=out run -- --bench')).toBe(0);
    expect(states(page)).toEqual(['ok', 'ok', 'ok']);
  });

  it('stops a run that never ends', async () => {
    vi.useFakeTimers();
    const page = makePage();
    const exited = page.nextExit();
    await type(page, 'cargo q --timings --repeat 3 watch check');
    await settle(200);
    page.terminal.send('\x03');
    await settle();
    expect(await exited).toBe(130);
    expect(states(page)).toEqual(['interrupted', 'skipped']);
    expect(page.terminal.text).toContain('Rounds: 0 passed, 0 failed, 1 interrupted, 2 skipped');
    expect(page.terminal.text).toContain('0 succeeded, 0 failed, 1 interrupted, 5 skipped');
    expect(page.terminal.text).not.toContain('Failure rate:');
    expect(page.terminal.text).not.toContain('run(s), min ');
  });

  it('keeps an earlier failure when interrupted in the same round', async () => {
    vi.useFakeTimers();
    const page = makePage();
    const exited = page.nextExit();
    await type(page, 'cargo q -k --repeat 2 test watch');
    await settle(3000);
    page.terminal.send('\x03');
    await settle();
    expect(await exited).toBe(130);
    expect(states(page)).toEqual(['fail', 'interrupted']);
    expect(page.terminal.text).toContain('Rounds: 0 passed, 1 failed, 1 skipped');
    expect(page.terminal.text).toContain('Failed rounds: #1');
    expect(page.terminal.text).toContain('0 succeeded, 1 failed, 1 interrupted, 2 skipped');
  });

  it('completes a word with the tab', async () => {
    vi.useFakeTimers();
    const page = makePage();
    await type(page, 'car', { run: false });
    page.terminal.send('\t');
    page.terminal.send('q fmt');
    page.terminal.send('\r');
    await settle();
    expect(commands(page)).toEqual(['cargo fmt']);
  });

  it('brings a line back with the history', async () => {
    vi.useFakeTimers();
    const page = makePage();
    await run(page, 'echo alpha');
    const before = page.terminal.text.length;
    page.terminal.send('\x1b[A');
    expect(page.terminal.text.slice(before)).toContain('echo alpha');
  });

  it('prints the help of cargo-q', async () => {
    vi.useFakeTimers();
    const page = makePage();
    expect(await run(page, 'cargo q -h')).toBe(0);
    expect(page.terminal.text).toContain('Usage: cargo-q [OPTIONS] <COMMANDS>...');
  });

  it('knows what it is', async () => {
    vi.useFakeTimers();
    const page = makePage();
    await run(page, 'pwd');
    expect(page.terminal.text).toContain('/home/you/cargo-q');
  });

  it('says what the line came to, once the typing stops', async () => {
    vi.useFakeTimers();
    const page = makePage();
    await type(page, 'cargo q fmt check', { run: false });
    expect(page.live.textContent).toBe('');
    await settle(800);
    expect(page.live.textContent).toBe('cargo q runs 2 commands: fmt, check');
  });
});

it('reports timings and counts a failed round once', async () => {
  vi.useFakeTimers();
  const page = makePage();
  expect(await run(page, 'cargo q --timings --repeat 2 -k test t check')).toBe(101);
  const text = page.terminal.text;
  expect(text).not.toContain('Timings:');
  expect(text).toContain('cargo check  2 run(s), min ');
  expect(text).toContain('failed: cargo test (exit 101) [round 2/2]');
  expect(text).toContain('Failed commands:\n  cargo test  2/2 failed  first exit 101');
  expect(text).toContain('Rounds: 0 passed, 2 failed, 0 skipped');
  expect(text).toContain('Failed rounds: #1 #2');
});

it('stops a long repeat on the first failure without losing the failed command', async () => {
  vi.useFakeTimers();
  const page = makePage();
  expect(await run(page, 'cargo q --repeat 10000 test build')).toBe(101);
  expect(states(page)).toEqual(['fail', 'skipped']);
  expect(page.terminal.text).toContain('Rounds: 0 passed, 1 failed, 9999 skipped');
});
