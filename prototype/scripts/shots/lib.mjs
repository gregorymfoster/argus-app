// The browser, Vite server, pool and helpers every shots/*.mjs file shares (`shot`, `check`,
// `page`, `settled`, ...). scripts/shots.mjs imports the screen files and calls `finish()`.
// A new check goes in its screen's file; a helper two files use goes here.
//
// Every shot and check opens its own browser context, so they run side by side in a small pool
// (2026-11-02: the serial run was most of `just ui-gate`'s 12 minutes, and nearly all of it was
// waiting on settle timers, not CPU). A check must not lean on another's state.

import { createServer } from 'vite';
import { chromium } from 'playwright';
import { mkdirSync, writeFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { layoutProblems } from '../layout-lib.mjs';

export const filters = process.argv.slice(2);
export const out = new URL('../../out/shots/', import.meta.url).pathname;
mkdirSync(out, { recursive: true });

export const server = await createServer({ configFile: new URL('../../vite.config.ts', import.meta.url).pathname, server: { port: 5199, strictPort: false }, logLevel: 'error' });
await server.listen();
export const base = `http://localhost:${server.httpServer.address().port}/`;

export const browser = await chromium.launch(process.env.PW_CHROMIUM ? { executablePath: process.env.PW_CHROMIUM } : {});
export const errors = [];
export const results = [];

// The pool: `shot` and `check` queue their work and return at once; the end of the file waits for all.
export const JOBS = Math.max(1, Number(process.env.SHOTS_JOBS) || Math.min(4, availableParallelism()));
console.log(`shots: ${JOBS} at a time`);
export const queued = [];
export let running = 0;
let completed = 0;
export const free = [];
export function enqueue(fn) {
  queued.push((async () => {
    while (running >= JOBS) await new Promise((r) => free.push(r));
    running++;
    try {
      await fn();
    } finally {
      running--;
      completed++;
      if (completed % 5 === 0 || completed === queued.length) {
        console.log(`::progress ${completed}/${queued.length} shots and smoke checks`);
      }
      free.shift()?.();
    }
  })());
}

// `zoom` renders as the app's View › Zoom would (prototype/src/ui/zoom.ts): a webview zoomed
// to z lays out like a viewport 1/z the size at z times the pixel density.
export async function page(path, variants = '', zoom = 1) {
  const ctx = await browser.newContext({ viewport: { width: Math.round(1440 / zoom), height: Math.round(900 / zoom) }, deviceScaleFactor: zoom });
  const p = await ctx.newPage();
  p.on('pageerror', (e) => errors.push(`${path}: ${e.message} ${(e.stack||'').split('\n').slice(1,6).join(' | ')}`));
  // A failed load names its URL, so a flaky 404 says what it was.
  p.on('console', (m) => m.type() === 'error' && !/fonts\.g|favicon\.ico/.test(m.text() + m.location()?.url) && errors.push(`${path}: ${m.text()}${/Failed to load/.test(m.text()) ? ` (${m.location()?.url})` : ''}`));
  const q = variants ? `?v=${variants}` : '';
  await p.goto(`${base}${q}${path}`);
  await p.waitForTimeout(700);
  return { p, ctx };
}

export async function shot(name, path, opts = {}) {
  if (filters.length && !filters.some((f) => name.includes(f))) return;
  enqueue(async () => {
    try {
      await shoot(name, path, opts);
    } catch (e) {
      errors.push(`FAIL ${name}: ${e.message}`);
    }
  });
}

export async function shoot(name, path, { variants = '', act, zoom } = {}) {
  const { p, ctx } = await page(path, variants, zoom);
  if (act) await act(p);
  // Settled, so two runs of one commit shoot the same pixels (shot-diff.mjs): the grid paints
  // its stand-in previews on idle callbacks, so wait until no new image appears and all decoded.
  for (let last = -1, i = 0; i < 20; i++) {
    const n = await p.evaluate(() => (document.images.length * 2 + [...document.images].filter((x) => x.complete).length));
    if (n === last) break;
    last = n;
    await p.waitForTimeout(250);
  }
  await p.screenshot({ path: `${out}${name}.png`, animations: 'disabled', caret: 'hide' });
  // Every shot is also a layout check: no overlapping tiles, no cut-off text (layout-lib.mjs).
  for (const problem of await layoutProblems(p)) errors.push(`LAYOUT ${name}: ${problem}`);
  results.push(name);
  await ctx.close();
}


// Smoke checks
// After a key or click: wait the pause a person would, then keep re-checking for up to 10 s
// before failing. A fixed pause alone lost races on a busy box (2026-11-02: most shots flakes);
// the pause stays first so a check that something did NOT happen still waits for it.
export async function settled(p, ms, assert) {
  await p.waitForTimeout(ms);
  for (const t0 = Date.now(); ; await p.waitForTimeout(150)) {
    try {
      return await assert();
    } catch (e) {
      if (Date.now() - t0 > 10000) throw e;
    }
  }
}

export async function check(name, fn) {
  if (filters.length && !filters.some((f) => name.includes(f))) return;
  enqueue(async () => {
    try {
      await fn();
      results.push(`ok  ${name}`);
    } catch (e) {
      errors.push(`FAIL ${name}: ${e.message}`);
    }
  });
}

export const verdict = (p, i) => p.locator('.tile').nth(i).getAttribute('data-verdict');

// An engine call that never answers is shown, then logged as an error (data/backend.ts budgets),
// so a hang fails the checks instead of reaching Greg as a frozen popover (2026-11-02).

export const stars = (p, i) => p.locator('.tile').nth(i).locator('.stars').first();


// Applies a built-in Preset from the Presets tab (its group opened if closed), then back to Edit.
export async function applyPresetTab(p, id, group) {
  await p.getByRole('tab', { name: 'Presets' }).click();
  const sec = p.getByTestId(`section-presets-${group}`);
  if ((await sec.getAttribute('class')).split(' ').indexOf('open') < 0) await sec.locator('.dev-section-toggle').click();
  await sec.getByTestId(`preset-${id}`).click();
  await p.getByRole('tab', { name: 'Edit', exact: true }).click();
}

/** Wait for every queued shot and check, print the results and fail on any problem. */
export async function finish() {
  await Promise.all(queued);
  await browser.close();
  await server.close();
  results.sort((a, b) => a.startsWith('ok  ') - b.startsWith('ok  ') || a.localeCompare(b));
  console.log(results.join('\n'));
  // What this run shot, so scripts/shot-diff.mjs never compares a stale PNG from an earlier run.
  writeFileSync(`${out}last-run.json`, JSON.stringify({ filters, shots: results.filter((r) => !r.startsWith('ok  ')) }, null, 1) + '\n');
  console.log(`\nShots in ${out}`);
  if (errors.length) {
    console.error('\nProblems:\n' + errors.join('\n'));
    process.exit(1);
  }

}
