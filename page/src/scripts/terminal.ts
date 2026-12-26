/**
 * The terminal on the page, and everything that reacts to it:
 * the split view, the exit-code badge, and the presets.
 */

import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import '@xterm/xterm/css/xterm.css';
import { onRunRequest, wireRunButtons } from './bus';
import { connect } from './page';
import { parser, type Parser } from './wasm';
import { PALETTE, ansi } from './palette';

const host = document.querySelector<HTMLElement>('#terminal');
const windowEl = document.querySelector<HTMLElement>('#term-window');
const splitEl = document.querySelector<HTMLElement>('#split');
const liveEl = document.querySelector<HTMLElement>('#split-live');
const roundEl = document.querySelector<HTMLElement>('#split-round');
const exitEl = document.querySelector<HTMLElement>('#exit-code');
const wasmEl = document.querySelector<HTMLElement>('#wasm-badge');

const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

const PRESETS = [
  'cargo q fmt check',
  'cargo q -k test build',
  'cargo q -p check clippy doc',
  'cargo q --repeat 3 check',
  'cargo q -n build --features=foo',
  'cargo q build --features feature1',
  'cargo q -v run',
  'cargo q watch',
  'cargo q --help',
];

if (host && windowEl && splitEl && roundEl && exitEl && liveEl) {
  const term = new Terminal({
    fontFamily: "'JetBrains Mono Variable', ui-monospace, Menlo, monospace",
    fontSize: window.innerWidth < 640 ? 13 : 14,
    lineHeight: 1.3,
    cursorBlink: !reduced,
    cursorStyle: 'bar',
    cursorWidth: 2,
    allowProposedApi: false,
    scrollback: 2000,
    theme: {
      background: '#00000000',
      foreground: PALETTE.sand[100],
      cursor: PALETTE.rust[500],
      cursorAccent: PALETTE.ink[900],
      selectionBackground: '#9c3a12aa',
      black: PALETTE.ink[800],
      red: PALETTE.status.fail,
      green: PALETTE.status.ok,
      yellow: PALETTE.status.warn,
      blue: PALETTE.status.info,
      magenta: PALETTE.ansi.magenta,
      cyan: PALETTE.ansi.cyan,
      white: PALETTE.sand[100],
      brightBlack: PALETTE.sand[600],
      brightRed: PALETTE.ansi.brightRed,
      brightGreen: PALETTE.ansi.brightGreen,
      brightYellow: PALETTE.ansi.brightYellow,
      brightBlue: PALETTE.ansi.brightBlue,
      brightMagenta: PALETTE.ansi.brightMagenta,
      brightCyan: PALETTE.ansi.brightCyan,
      brightWhite: PALETTE.sand[50],
    },
    allowTransparency: true,
  });
  const fit = new FitAddon();
  term.loadAddon(fit);

  // Wait for the font before measuring cells. A fallback font works too.
  const font = document.fonts.load("14px 'JetBrains Mono Variable'").catch(() => []);
  void Promise.all([parser(), font]).then(
    ([p]) => start(p),
    () => {
      host.hidden = true;
      const error = document.querySelector<HTMLElement>('#load-error')!;
      error.hidden = false;
      error.querySelector('button')!.addEventListener('click', () => window.location.reload());
      if (wasmEl) {
        wasmEl.textContent = 'Unavailable';
        wasmEl.title = 'Could not load the parser';
      }
    },
  );

  const setExit = (code: number) => {
    exitEl.textContent = String(code);
    exitEl.dataset.kind = code === 0 ? 'ok' : code === 130 ? 'int' : 'fail';
    exitEl.classList.remove('pop');
    void exitEl.offsetWidth;
    exitEl.classList.add('pop');
  };

  function start(p: Parser) {
    if (!host || !windowEl || !splitEl || !roundEl || !liveEl) return;
    term.open(host);
    fit.fit();
    new ResizeObserver(() => fit.fit()).observe(host);
    if (wasmEl) {
      wasmEl.dataset.ready = '';
      wasmEl.title = `cargo-q ${p.version}'s parser, compiled to WebAssembly (${Math.round(p.size / 1024)} KB)`;
    }

    const stop = document.querySelector<HTMLButtonElement>('#stop')!;
    const { shell } = connect(
      term,
      Promise.resolve(p),
      { split: splitEl, status: roundEl, live: liveEl },
      { exit: setExit, busy: running => { stop.disabled = !running; } },
      PRESETS,
    );
    const D = ansi(PALETTE.sand[500]);
    const O = ansi(PALETTE.rust[500]);
    const R = '\x1b[0m';
    const help = term.cols >= 56 ? ` · Type ${R}help${D} for commands` : '';
    shell.start(`${O}cargo-q ${p.version}${R} ${D}· Simulated Cargo${help}${R}\r\n\r\n`);

    const examples = document.querySelectorAll<HTMLButtonElement>('[data-run]');
    examples.forEach((button) => { button.disabled = false; });
    let touched = false;
    stop.addEventListener('click', () => {
      touched = true;
      term.input('\x03');
    });
    term.attachCustomKeyEventHandler((event) => {
      if (event.key !== 'Escape') return true;
      examples[0].focus();
      return false;
    });

    // Scrolling on a touch screen can start on the terminal. Only actual
    // focus or an explicit command should preempt the first example.
    host.addEventListener('focusin', () => (touched = true));
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      observer.disconnect();
      setTimeout(() => {
        if (!touched) void shell.type(PRESETS[0], { instant: reduced });
      }, 1200);
    });
    observer.observe(host);

    wireRunButtons();
    onRunRequest((line) => {
      touched = true;
      const box = windowEl.getBoundingClientRect();
      if (box.top < 0 || box.bottom > window.innerHeight) {
        windowEl.scrollIntoView({ behavior: reduced ? 'auto' : 'smooth', block: 'center' });
      }
      // Let touch users try examples without opening the on-screen keyboard.
      if (window.matchMedia('(pointer: fine)').matches) shell.focus();
      void shell.type(line, { instant: reduced });
    });
    host.addEventListener('click', () => shell.focus());
  }
}
