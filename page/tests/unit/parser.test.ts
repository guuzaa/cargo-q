import { beforeAll, describe, expect, it } from 'vitest';
import { buildParser, dryRun } from '../../src/lib/parser';

beforeAll(async () => {
  // The parser is a wasm module: it is loaded before the clock is faked.
  await buildParser();
});

describe("cargo-q's parser", () => {
  it('keeps the requested flags and applies the effective options', async () => {
    const parser = await buildParser();
    const result = parser.inspect(['cargo', 'q', '-vpk', '--no-fancy', 'check']);
    expect(result.options).toEqual(['--verbose', '--parallel', '--keep-going', '--no-fancy']);
    expect(result.settings).toEqual({
      verbose: false, parallel: true, keepGoing: true, dryRun: false, noFancy: true, timings: false, repeat: 1,
    });
    expect(result.warning).toContain('running quietly');
    expect(parser.inspect(['cargo', 'q', '-vp', 'check', 'unknown-token']).warning).toBeNull();
  });

  it('preserves repeat values in the options and plan', async () => {
    const parser = await buildParser();
    const result = parser.inspect(['cargo', 'q', '-n', '--repeat', '3', 'check']);
    expect(result.options).toEqual(['--dry-run', '--repeat 3']);
    expect(result.settings.repeat).toBe(3);
    expect(result.plan).toContain('x 3 rounds');
    expect(result.warning).toBeNull();
  });

  it('keeps inner quotes and empty arguments in the WASM parser and static preview', async () => {
    const parser = await buildParser();
    const group = 'run -- "hello world" ""';
    const result = parser.inspect(['cargo', 'q', group, 'check', '--manifest-path=a b/Cargo.toml']);
    expect(result.commands).toEqual([
      { name: 'run', args: ['--', 'hello world', ''] },
      { name: 'check', args: ['--manifest-path=a b/Cargo.toml'] },
    ]);
    expect(await dryRun(`cargo q -n '${group}'`)).toContain('  cargo run -- "hello world" ""');
    expect(parser.inspect(['cargo', 'q', 'run -- "hello']).exitCode).toBe(1);
  });

  it('splits a line into the commands it would run', async () => {
    const parser = await buildParser();
    const inspection = parser.inspect(['cargo', 'q', 'fmt', 'check']);
    expect(inspection.commands).toEqual([
      { name: 'fmt', args: [] },
      { name: 'check', args: [] },
    ]);
    expect(inspection.error).toBeNull();
    expect(inspection.exitCode).toBeNull();
  });

  it('keeps the arguments of a command', async () => {
    const parser = await buildParser();
    const inspection = parser.inspect(['cargo', 'q', 'build', '--features=foo']);
    expect(inspection.commands[0]).toEqual({ name: 'build', args: ['--features=foo'] });
  });

  it('rejects a word that is not a cargo subcommand', async () => {
    const parser = await buildParser();
    const inspection = parser.inspect(['cargo', 'q', 'build', '--features', 'feature1']);
    expect(inspection.exitCode).toBe(1);
    expect(inspection.error).toContain('is not a cargo subcommand');
  });

  it('rejects options that cannot go together', async () => {
    const parser = await buildParser();
    const inspection = parser.inspect(['cargo', 'q', '-p', '--repeat', '2', 'check']);
    expect(inspection.exitCode).toBe(2);
  });

  it('prints the plan of a line', async () => {
    const plan = await dryRun('cargo q -n build --features=foo');
    expect(plan.join('\n')).toContain('cargo build --features=foo');
  });

  it('prints the help it would print', async () => {
    const parser = await buildParser();
    const inspection = parser.inspect(['cargo', 'q', '--help']);
    expect(inspection.help).toContain('Usage: cargo-q [OPTIONS] <COMMANDS>...');
    expect(inspection.exitCode).toBe(0);
  });

  it('says the version it was built from', async () => {
    const parser = await buildParser();
    expect(parser.version).toMatch(/^\d+\.\d+\.\d+/);
  });
});

it('uses the native split diagnostics and preserves a literal q', async () => {
  const parser = await buildParser();
  const args = ['run', '--', 'clean'];
  const preview = parser.inspect(['cargo', 'q', '-vpn', ...args]);
  expect(preview.warning).toContain('"run -- clean"');
  expect(preview.warning).toContain('running quietly');
  const rejected = parser.inspect(['cargo', 'q', '--strict', ...args]);
  expect(rejected.exitCode).toBe(1);
  expect(rejected.plan).toBeNull();
  const literal = parser.inspect(['cargo', 'q', 'run', '--', 'q']);
  expect(literal.commands).toEqual([{ name: 'run', args: ['--', 'q'] }]);
});
