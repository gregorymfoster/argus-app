// Screenshots every screen and runs smoke checks through the real UI,
// checks, so an agent can verify UI changes without a human.
//
//   node scripts/shots.mjs              all shots
//   node scripts/shots.mjs cull look    only names containing these words
//   SHOTS_JOBS=1 node scripts/shots.mjs  one at a time (default: up to 4 side by side)
//
// Every shot and check opens its own browser context, so they run side by side in a small pool
// (2026-11-02: the serial run was most of `just ui-gate`'s 12 minutes, and nearly all of it was
// waiting on settle timers, not CPU). A check must not lean on another's state.

import { createServer } from 'vite';
import { chromium } from 'playwright';
import { mkdirSync, writeFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { layoutProblems } from './layout-lib.mjs';

const filters = process.argv.slice(2);
const out = new URL('../out/shots/', import.meta.url).pathname;
mkdirSync(out, { recursive: true });

const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 5199, strictPort: true }, logLevel: 'error' });
await server.listen();
const base = 'http://localhost:5199/';

const browser = await chromium.launch(process.env.PW_CHROMIUM ? { executablePath: process.env.PW_CHROMIUM } : {});
const errors = [];
const results = [];

// The pool: `shot` and `check` queue their work and return at once; the end of the file waits for all.
const JOBS = Math.max(1, Number(process.env.SHOTS_JOBS) || Math.min(4, availableParallelism()));
console.log(`shots: ${JOBS} at a time`);
const queued = [];
let running = 0;
const free = [];
function enqueue(fn) {
  queued.push((async () => {
    while (running >= JOBS) await new Promise((r) => free.push(r));
    running++;
    try {
      await fn();
    } finally {
      running--;
      free.shift()?.();
    }
  })());
}

// `zoom` renders as the app's View › Zoom would (prototype/src/ui/zoom.ts): a webview zoomed
// to z lays out like a viewport 1/z the size at z times the pixel density.
async function page(path, variants = '', zoom = 1) {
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

async function shot(name, path, opts = {}) {
  if (filters.length && !filters.some((f) => name.includes(f))) return;
  enqueue(async () => {
    try {
      await shoot(name, path, opts);
    } catch (e) {
      errors.push(`FAIL ${name}: ${e.message}`);
    }
  });
}

async function shoot(name, path, { variants = '', act, zoom } = {}) {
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

// Screens
// The desktop app's Mac chrome (overlay title bar, translucent sidebar), previewed in the browser.
await shot('00-mac-chrome-cull', '?chrome=mac#/cull', { act: (p) => p.waitForTimeout(600) });
await shot('00b-mac-chrome-edit', '?chrome=mac#/edit/p15', { act: (p) => p.waitForTimeout(600) });
await shot('01-import-dialog', '#/import');
await shot('02-import-started', '#/import', {
  act: async (p) => {
    await p.getByRole('button', { name: 'Import 112 photos' }).click();
    await p.waitForTimeout(1200);
  },
});
await shot('03-cull', '#/cull', { act: (p) => p.waitForTimeout(600) });
await shot('03b-cull-hover-flags', '#/cull', {
  act: async (p) => {
    await p.locator('.tile').nth(2).hover();
    await p.waitForTimeout(300);
  },
});
await shot('03c-cull-dense', '#/cull', {
  act: async (p) => {
    for (let i = 0; i < 3; i++) await p.keyboard.press('Minus');
    await p.waitForTimeout(600);
  },
});
await shot('03d-cull-context-menu', '#/cull', {
  act: async (p) => {
    await p.locator('.tile').nth(1).click({ button: 'right' });
    await p.waitForTimeout(300);
  },
});
await shot('03d2-shoot-context-menu', '#/cull', {
  act: async (p) => {
    await p.getByTestId('shoot-tahoe').click({ button: 'right' });
    await p.waitForTimeout(300);
  },
});
await shot('03d3-shoot-rename', '#/cull', {
  act: async (p) => {
    await p.getByTestId('shoot-tahoe').dblclick();
    await p.keyboard.type('Boat tour');
    await p.waitForTimeout(200);
  },
});
await shot('03d4-cull-pinched-large', '#/cull', {
  act: async (p) => {
    await p.mouse.move(700, 400);
    await p.keyboard.down('Control');
    for (let i = 0; i < 6; i++) await p.mouse.wheel(0, -40);
    await p.keyboard.up('Control');
    await p.waitForTimeout(600);
  },
});
await shot('03f-zoom-80', '#/cull', { zoom: 0.8 });
await shot('03g-zoom-125', '#/cull', { zoom: 1.25 });
await shot('03h-zoom-125-edit', '#/edit/p15', { zoom: 1.25 });
// ⌘E on a selection opens Export mode on those Photos (the Export dialog went, Greg 2026-11-29).
await shot('03e-export-selection', '#/cull', {
  act: async (p) => {
    await p.locator('.tile').nth(0).click();
    await p.locator('.tile').nth(2).click({ modifiers: ['Shift'] });
    await p.keyboard.press('Control+e');
    await p.getByTestId('export-screen').waitFor();
    await p.waitForTimeout(600);
  },
});
await shot('03f-export-running', '#/export', {
  act: async (p) => {
    await p.getByRole('button', { name: /^Web/ }).click();
    await p.getByTestId('export-start').click();
    await p.waitForTimeout(1200);
  },
});
await shot('04-loupe', '#/loupe/p5');
// C in the grid opens Cull's Survey: on the Stack under the cursor, or on a selection (Compare went, Greg 2026-11-29).
await shot('05-survey-stack', '#/cull', {
  act: async (p) => {
    await p.locator('.tile:has(.badge)').first().click();
    await p.keyboard.press('c');
    await p.getByTestId('bursts').waitFor();
    await p.waitForTimeout(900);
  },
});
await shot('05b-survey-selection', '#/moments/sel/p1,p2,p3');
await shot('05c-bursts', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('n');
    await p.waitForTimeout(900);
  },
});
await shot('05d-bursts-kept-two', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('n');
    await p.waitForTimeout(500);
    await p.keyboard.press('Enter');
    await p.waitForTimeout(400);
    await p.keyboard.press('p');
    await p.keyboard.press('ArrowRight');
    await p.keyboard.press('p');
    await p.waitForTimeout(600);
  },
});
// Modes (⌘1 Library, ⌘2 Cull, ⌘3 Edit, ⌘4 Export; mocked as MO-*).
await shot('05e-cull-together', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('n');
    await p.waitForTimeout(400);
    await p.keyboard.press('Shift+ArrowDown');
    await p.keyboard.press('Shift+ArrowDown');
    await p.waitForTimeout(700);
  },
});
await shot('05f-edit-mode', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('ControlOrMeta+2');
    await p.waitForTimeout(300);
    for (let i = 0; i < 4; i++) {
      await p.keyboard.press('Enter');
      await p.waitForTimeout(120);
    }
    await p.keyboard.press('ControlOrMeta+3');
    await p.waitForTimeout(1200);
  },
});
await shot('05g-export-mode', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('ControlOrMeta+2');
    await p.waitForTimeout(300);
    for (let i = 0; i < 4; i++) {
      await p.keyboard.press('Enter');
      await p.waitForTimeout(120);
    }
    await p.keyboard.press('ControlOrMeta+4');
    await p.waitForTimeout(900);
  },
});
await shot('08-edit', '#/edit/p15', {
  act: async (p) => {
    await p.keyboard.press('o');
    await p.waitForTimeout(300);
  },
});
await shot('08b-edit-suggestions', '#/edit/p15', {
  act: async (p) => {
    await p.keyboard.press('Tab');
    await p.keyboard.press('Tab');
    await p.waitForTimeout(300);
  },
});
await shot('09-palette', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+k');
    await p.keyboard.type('look');
    await p.waitForTimeout(300);
  },
});
await shot('10-settings-library', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-library').click();
    await p.getByTestId('library-settings').waitFor();
    await p.waitForTimeout(300);
  },
});
await shot('10-settings-storage', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-storage').click();
    await p.getByTestId('storage-settings').waitFor();
    await p.waitForTimeout(300);
  },
});
await shot('10-settings-backup-place', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-storage').click();
    await p.getByTestId('backup-place').first().click();
    await p.getByTestId('backup-detail').waitFor();
    await p.waitForTimeout(300);
  },
});
await shot('10-settings-add-backup', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-storage').click();
    await p.getByTestId('add-backup').click();
    await p.getByTestId('backup-estimate').waitFor();
    await p.waitForTimeout(300);
  },
});
for (const id of ['general', 'import', 'export']) {
  await shot(`10-settings-${id}`, '#/cull', {
    act: async (p) => {
      await p.keyboard.press('Control+Comma');
      await p.getByTestId(`settings-${id}`).click();
      await p.getByTestId(`settings-${id}-page`).waitFor();
      await p.waitForTimeout(300);
    },
  });
}
await shot('12-best-photos', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('b');
    await p.getByTestId('best-photos').waitFor();
    await p.waitForTimeout(300);
  },
});
await shot('13-stars-filter', '#/cull', {
  act: async (p) => {
    await p.getByTestId('stars-filter').click();
    await p.waitForTimeout(300);
  },
});
await shot('13b-sort-menu', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Shift+S');
    await p.getByTestId('sort').click();
    await p.waitForTimeout(300);
  },
});
// Learn as you cull: after a few Picks and Rejects the AI's stars refresh (data/learn.ts).
{
  await shot('13c-learn-as-you-cull', '#/cull', {
    act: async (p) => {
      // Flag among the Unflagged, where every press is the person's own call.
      await p.getByTitle('Unflagged').click();
      for (let i = 0; i < 14; i++) {
        await p.keyboard.press(i % 2 ? 'x' : 'p');
        await p.waitForTimeout(60);
      }
      await p.getByTitle('All').click();
      await p.keyboard.press('Shift+S');
      await p.waitForTimeout(1500);
    },
  });
}
// Edit as you cull: Keepers first re-orders the frames ahead as you flag (data/keepers.ts), and a
// hand edit gets the Picks and likely keepers their Shoot match (data/preEdit.ts).
const flagSome = async (p, n = 12) => {
  for (let i = 0; i < n; i++) {
    await p.keyboard.press(i % 3 ? 'p' : 'x');
    await p.waitForTimeout(240);
  }
  await p.waitForTimeout(1600);
};
await shot('13d-keepers-first-loupe', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Shift+K');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(400);
    await flagSome(p);
  },
});
await shot('13e-keepers-first-menu', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Shift+K');
    await p.getByTestId('sort').click();
    await p.waitForTimeout(300);
  },
});
const handEdit = async (p) => {
  await p.goto(`${base}#/edit/p15`);
  await p.waitForTimeout(500);
  await p.getByRole('slider', { name: 'Temp' }).first().focus();
  for (let i = 0; i < 5; i++) await p.keyboard.press('ArrowRight');
  await p.waitForTimeout(300);
};
await shot('13f-apply-look', '#/cull', {
  act: async (p) => {
    await handEdit(p);
    await p.getByTestId('apply-look-offer-open').click();
    await p.waitForTimeout(600);
  },
});
await shot('14-cull-hover-stars', '#/cull', {
  act: async (p) => {
    await p.locator('.tile').nth(1).locator('.stars button').nth(3).hover();
    await p.waitForTimeout(300);
  },
});

// First launch in the app: no Library yet, so it asks where to make one (the engine is faked).
if (!filters.length || filters.some((f) => 'first-run'.includes(f))) enqueue(async () => {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  p.on('pageerror', (e) => errors.push(`first-run: ${e.message}`));
  await p.route('**/api/library', (r) => r.fulfill({ json: { current: null, exists: false, recent: [], suggested: '/Users/greg/Pictures/Argus/library' } }));
  await p.goto(`${base}?library=live`);
  await p.getByTestId('first-run').waitFor();
  await p.screenshot({ path: `${out}11-first-run.png` });
  results.push('11-first-run');
  await ctx.close();
});

// Smoke checks
// After a key or click: wait the pause a person would, then keep re-checking for up to 10 s
// before failing. A fixed pause alone lost races on a busy box (2026-11-02: most shots flakes);
// the pause stays first so a check that something did NOT happen still waits for it.
async function settled(p, ms, assert) {
  await p.waitForTimeout(ms);
  for (const t0 = Date.now(); ; await p.waitForTimeout(150)) {
    try {
      return await assert();
    } catch (e) {
      if (Date.now() - t0 > 10000) throw e;
    }
  }
}

async function check(name, fn) {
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

const verdict = (p, i) => p.locator('.tile').nth(i).getAttribute('data-verdict');

// An engine call that never answers is shown, then logged as an error (data/backend.ts budgets),
// so a hang fails the checks instead of reaching Greg as a frozen popover (2026-11-02).
await check('smoke-stalled-call-is-loud', async () => {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const p = await ctx.newPage();
  const logged = [];
  p.on('console', (m) => m.type() === 'error' && logged.push(m.text()));
  await p.clock.install();
  await p.route('**/api/hang_forever', () => {}); // never answers
  await p.goto(`${base}?demo=culled#/cull`);
  await p.clock.runFor(1500);
  await p.evaluate(() => import('/src/data/backend.ts').then((b) => void b.call('hang_forever')));
  await p.clock.runFor(12_000);
  await p.getByText(/Still working: hang forever · 0:1\d/).waitFor({ timeout: 3000 });
  await p.clock.runFor(80_000);
  await p.getByText(/No answer from hang forever for 1:3\d/).waitFor({ timeout: 3000 });
  if (!logged.some((t) => t.includes('[stall] engine call hang_forever'))) throw new Error(`no [stall] console error, got: ${logged.join(' | ')}`);
  await p.screenshot({ path: `${out}smoke-stalled-call.png` });
  await ctx.close();
});

await check('smoke-rename-shoot', async () => {
  const { p, ctx } = await page('#/cull');
  await p.getByTestId('shoot-tahoe').dblclick();
  await p.keyboard.type('Boat tour');
  await p.keyboard.press('Enter');
  await p.waitForTimeout(200);
  const name = await p.getByTestId('shoot-tahoe').textContent();
  if (!name.includes('2026-10-12_Boat-tour')) throw new Error(`sidebar shows ${name}`);
  const head = await p.locator('h1').first().textContent();
  if (head !== '2026-10-12_Boat-tour') throw new Error(`header shows ${head}`);
  // Esc cancels.
  await p.getByTestId('shoot-tahoe').focus();
  await p.keyboard.press('Enter');
  await p.keyboard.type('Nope');
  await p.keyboard.press('Escape');
  if (!(await p.getByTestId('shoot-tahoe').textContent()).includes('Boat-tour')) throw new Error('Esc renamed');
  await ctx.close();
});

await check('smoke-combine-shoots', async () => {
  // ⇧-click selects a run of Shoots, right-click offers Combine, the dialog lists them.
  const { p, ctx } = await page('#/cull');
  await p.getByTestId('shoot-lisbon').click({ modifiers: ['Shift'] });
  const picked = await p.locator('.nav-item.shoot.selected').count();
  if (picked !== 2) throw new Error(`⇧-click selected ${picked} Shoots`);
  await p.getByTestId('shoot-lisbon').click({ button: 'right' });
  await p.getByTestId('shoot-combine').click();
  await p.getByTestId('merge-dialog').waitFor();
  const rows = await p.getByTestId('merge-list').locator('li').count();
  if (rows !== 2) throw new Error(`the dialog lists ${rows} Shoots`);
  if ((await p.getByTestId('merge-name').inputValue()) !== 'Lisbon') throw new Error('the earliest Shoot should keep its name');
  await p.screenshot({ path: `${out}smoke-combine-shoots.png` });
  await p.keyboard.press('Escape');
  await p.getByTestId('merge-dialog').waitFor({ state: 'hidden' });
  await ctx.close();
});

await check('smoke-grid-size-keeps-columns-sane', async () => {
  const { p, ctx } = await page('#/cull');
  const cols = () => p.locator('.grid-row').first().locator('.tile').count();
  const before = await cols();
  await p.locator('.tile').first().click();
  await p.keyboard.press('Equal');
  await p.keyboard.press('Equal');
  const bigger = await cols();
  await p.mouse.move(700, 400);
  await p.keyboard.down('Control');
  for (let i = 0; i < 8; i++) await p.mouse.wheel(0, 60);
  await p.keyboard.up('Control');
  await p.waitForTimeout(200);
  const smaller = await cols();
  if (!(bigger < before && smaller > bigger)) throw new Error(`columns ${before} -> ${bigger} -> ${smaller}`);
  await ctx.close();
});

await check('smoke-flag-keys-advance', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').first().click();
  await p.keyboard.press('x');
  if ((await verdict(p, 0)) !== 'reject') throw new Error(`X: expected reject, got ${await verdict(p, 0)}`);
  // Flagging jumped to the next Photo, so Z lands on tile 1, and P still Picks on tile 2.
  await p.keyboard.press('z');
  if ((await verdict(p, 1)) !== 'pick') throw new Error(`Z after X: expected tile 1 pick, got ${await verdict(p, 1)}`);
  await p.keyboard.press('p');
  if ((await verdict(p, 2)) !== 'pick') throw new Error(`P: expected tile 2 pick, got ${await verdict(p, 2)}`);
  await p.keyboard.press('ArrowLeft');
  await p.keyboard.press('ArrowLeft');
  await p.keyboard.press('ArrowLeft');
  await p.keyboard.press('u');
  if ((await verdict(p, 0)) !== 'unflagged') throw new Error(`U: expected unflagged, got ${await verdict(p, 0)}`);
  await ctx.close();
});

// Under the Unflagged filter a flagged Photo leaves the grid, and sorted by stars a rated one
// moves: either way the cursor goes to the Photo that was next, never one past it.
await check('smoke-flag-under-filter-and-sort-goes-to-next', async () => {
  const { p, ctx } = await page('#/cull');
  const ids = () => p.locator('.grid-v .tile').evaluateAll((els) => els.map((e) => e.dataset.testid));
  const cur = () => p.locator('.grid-v .tile.cur').getAttribute('data-testid');
  await p.locator('.filter-seg [title="Unflagged"]').click();
  await p.locator('.grid-v .tile').first().click();
  const before = await ids();
  await p.keyboard.press('p');
  if ((await cur()) !== before[1]) throw new Error(`P under Unflagged: cursor on ${await cur()}, expected ${before[1]}`);
  await p.keyboard.press('x');
  if ((await cur()) !== before[2]) throw new Error(`X after P under Unflagged: cursor on ${await cur()}, expected ${before[2]}`);
  await p.locator('.filter-seg [title="All"]').click();
  await p.keyboard.press('Shift+S');
  await p.locator('.grid-v .tile').nth(3).click();
  const sorted = await ids();
  await p.keyboard.press('5');
  if ((await cur()) !== sorted[4]) throw new Error(`5 sorted by stars: cursor on ${await cur()}, expected ${sorted[4]}`);
  await ctx.close();
});

// Esc right after a flag in the Loupe stays on the grid: the Loupe's move to the next Photo
// must not fire once it's gone. Fast keys flag one Photo each.
await check('smoke-loupe-flag-then-esc-and-fast-keys', async () => {
  const { p, ctx } = await page('#/cull');
  const first = await p.locator('.grid-v .tile').first().getAttribute('data-testid');
  const ids = await p.locator('.grid-v .tile').evaluateAll((els) => els.slice(0, 2).map((e) => e.dataset.testid.replace('tile-', '')));
  await p.locator('.grid-v .tile').first().dblclick();
  await p.waitForURL(/#\/loupe\//);
  // The URL changes before the Loupe has drawn and bound its keys; on a loaded box the P then
  // landed on the grid behind it (2026-11-02, ui-gate). Wait for the Loupe like a person would.
  await p.getByTestId('loupe').waitFor();
  await p.waitForTimeout(150);
  await p.keyboard.press('p');
  await p.keyboard.press('Escape');
  // Wait for the route rather than a fixed 400 ms: under ui-gate's parallel load the hop back took longer (2026-11-02).
  await p.waitForURL(/#\/cull/, { timeout: 3000 }).catch(() => {});
  if (!p.url().includes('#/cull')) throw new Error(`Esc after P ended on ${p.url().split('#')[1]}`);
  if ((await p.locator(`[data-testid="${first}"]`).getAttribute('data-verdict')) !== 'pick') throw new Error('P in the Loupe did not pick');
  await p.goto(`${base}#/loupe/${ids[1]}`);
  await p.getByTestId('loupe').waitFor();
  // Under ui-gate's parallel load the filmstrip can draw after the Loupe: wait for its current frame.
  await p.getByTestId('filmstrip').locator('button.on').first().waitFor();
  await p.waitForTimeout(500);
  const strip = p.getByTestId('filmstrip').locator('button');
  const names = await strip.evaluateAll((els) => {
    const i = els.findIndex((e) => e.classList.contains('on'));
    return els.slice(i, i + 3).map((e) => e.getAttribute('aria-label'));
  });
  await p.keyboard.press('x');
  await p.keyboard.press('x');
  await p.keyboard.press('x');
  await p.waitForTimeout(500);
  const v = await Promise.all(names.map(async (n) => ((await strip.filter({ has: p.locator(`xpath=self::*[@aria-label="${n}"]`) }).first().getAttribute('class')) ?? '').includes('rejected') ? 'reject' : 'not'));
  if (v.join() !== 'reject,reject,reject') throw new Error(`three fast X in the Loupe flagged ${v}`);
  await ctx.close();
});

await check('smoke-keys-stay-in-dialogs', async () => {
  // X pressed while Settings (⌘,) is open over Cull mode must not Reject the frame behind it.
  const { p, ctx } = await page('#/cull');
  await p.keyboard.press('ControlOrMeta+2');
  await p.getByTestId('bursts').waitFor();
  const verdicts = () => p.locator('[data-testid^="burst-"][data-verdict]').evaluateAll((els) => els.map((e) => e.dataset.verdict).join());
  const before = await verdicts();
  await p.keyboard.press('ControlOrMeta+Comma');
  await p.getByRole('dialog').waitFor();
  await p.keyboard.press('x');
  await p.waitForTimeout(300);
  await p.keyboard.press('Escape');
  await settled(p, 300, async () => {
    if ((await verdicts()) !== before) throw new Error('X behind Settings flagged a frame');
  });
  await ctx.close();
});

const stars = (p, i) => p.locator('.tile').nth(i).locator('.stars').first();

await check('smoke-star-keys-confirm-and-advance', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').first().click();
  const ai = await stars(p, 0).getAttribute('data-stars');
  if (!ai || ai === '0' || (await stars(p, 0).getAttribute('data-you'))) throw new Error(`tile 0 should show suggested stars, got ${ai}`);
  // Pressing the AI's own number confirms it: same stars, now the person's.
  await p.keyboard.press(ai);
  if ((await stars(p, 0).getAttribute('data-you')) == null || (await stars(p, 0).getAttribute('data-stars')) !== ai) throw new Error('confirming kept or lost the wrong stars');
  // Rating moved on, so 5 lands on tile 1; 0 there clears it.
  await p.keyboard.press('5');
  if ((await stars(p, 1).getAttribute('data-stars')) !== '5') throw new Error('5 did not rate tile 1');
  await p.keyboard.press('ArrowLeft');
  await p.keyboard.press('0');
  if ((await stars(p, 1).getAttribute('data-stars')) !== '0') throw new Error('0 did not clear tile 1');
  await ctx.close();
});

await check('smoke-best-photos-and-star-filter', async () => {
  const { p, ctx } = await page('#/cull');
  await p.keyboard.press('b');
  const best = p.getByTestId('best-photos').locator('.tile');
  const n = await best.count();
  if (n < 5 || n > 20) throw new Error(`expected about one in ten Best Photos, got ${n}`);
  if ((await best.first().locator('.rank').textContent()) !== '#1') throw new Error('Best Photos should open on #1');
  await p.keyboard.press('b');
  await p.getByTestId('stars-filter').click();
  await p.getByRole('menuitem', { name: /and up/ }).first().click(); // 4 and up
  const shown = await p.locator('.grid-v .tile .stars').evaluateAll((els) => els.map((e) => Number(e.getAttribute('data-stars'))));
  if (!shown.length || shown.some((x) => x < 4)) throw new Error(`4+ filter showed ${shown}`);
  await ctx.close();
});

await check('smoke-sort-by-stars', async () => {
  const { p, ctx } = await page('#/cull');
  const stars = () => p.locator('.grid-v .tile .stars').evaluateAll((els) => els.map((e) => Number(e.getAttribute('data-stars'))));
  const before = await stars();
  await p.keyboard.press('Shift+S');
  const sorted = await stars();
  if (sorted.some((x, i) => i > 0 && x > sorted[i - 1])) throw new Error(`⇧S did not sort by stars, most first: ${sorted}`);
  if (sorted.join() === before.join()) throw new Error('⇧S changed nothing');
  await p.reload();
  await p.getByTestId('sort').waitFor();
  if ((await p.getByTestId('sort').getAttribute('data-sort')) !== 'stars:desc') throw new Error('the sort was not remembered');
  await p.getByTestId('sort').click();
  await p.getByTestId('sort-asc').click();
  const asc = await stars();
  if (asc.some((x, i) => i > 0 && x < asc[i - 1])) throw new Error(`Fewest first is not ascending: ${asc}`);
  await p.getByTestId('sort').click();
  await p.getByTestId('sort-capture').click();
  if ((await stars()).join() !== before.join()) throw new Error('Capture time did not restore the grid');
  await ctx.close();
});

// The grid's flag filter stays on (Greg, 2026-11-02: "I keep filtering on flagged, and the filter
// keeps unsetting"): it survives the Loupe, Edit, other modes and a reload, as in Lightroom.
await check('smoke-filter-sticks', async () => {
  const { p, ctx } = await page('#/cull');
  const picks = p.locator('.filter-seg [title="Picks"]');
  // Wait until the grid has really gone, or React folds the round trip into one render and keeps it mounted.
  const away = async (url) => {
    await p.waitForURL(url);
    await p.locator('.grid-v').waitFor({ state: 'detached' });
  };
  const on = async (why) => {
    await p.waitForURL(/#\/cull/);
    await p.locator('.grid-v .tile').first().waitFor();
    if ((await picks.getAttribute('data-state')) !== 'on') throw new Error(`the Picks filter turned off after ${why}`);
    const verdicts = await p.locator('.grid-v .tile').evaluateAll((els) => els.map((e) => e.getAttribute('data-verdict')));
    if (verdicts.some((v) => v !== 'pick')) throw new Error(`a non-Pick shows under the Picks filter after ${why}: ${verdicts}`);
  };
  await picks.click();
  await on('choosing it');
  // Off the toggle, so Space opens the Loupe instead of pressing the button.
  await p.locator('.grid-v .tile').first().click();
  await p.keyboard.press('Space');
  await away(/#\/loupe/);
  await p.keyboard.press('g');
  await on('the Loupe and back');
  await p.keyboard.press('d');
  await away(/#\/edit/);
  await p.keyboard.press('ControlOrMeta+1');
  await on('Edit and back to Library');
  await p.keyboard.press('ControlOrMeta+2');
  await away(/#\/moments/);
  await p.keyboard.press('ControlOrMeta+1');
  await on('Cull mode and back');
  await p.reload();
  await on('a reload');
  await p.locator('.filter-seg [title="All"]').click();
  await ctx.close();
});

// The Loupe follows the grid's filter, as Lightroom's filmstrip does: under Picks, the filmstrip
// shows only Picks and ← → step from Pick to Pick (Greg's Lightroom rule, 2026-11-02).
await check('smoke-loupe-follows-filter', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.filter-seg [title="Picks"]').click();
  await p.locator('.grid-v .tile').first().waitFor();
  await p.locator('.grid-v .tile').first().click();
  await p.keyboard.press('Space');
  const strip = p.getByTestId('filmstrip');
  await strip.locator('button').first().waitFor();
  // Every frame on the strip wears the Pick dot.
  const notPicks = async () => strip.locator('button').evaluateAll((els) => els.filter((e) => !e.querySelector('.dot.pick')).map((e) => e.getAttribute('aria-label')));
  const odd = await notPicks();
  if (odd.length) throw new Error(`the filmstrip shows non-Picks under the Picks filter: ${odd.slice(0, 3).join('; ')}`);
  for (let i = 0; i < 3; i++) {
    const from = p.url();
    await p.keyboard.press('ArrowRight');
    await p.waitForFunction((f) => location.href !== f, from);
    if (!(await strip.locator('button.on .dot.pick').count())) throw new Error(`→ under the Picks filter went to a Photo that is not a Pick (${p.url()})`);
  }
  await ctx.close();
});

// Flags stick (Greg, 2026-11-01): Pick on a Pick keeps it; only U clears.
await check('smoke-flag-click-sticks', async () => {
  const { p, ctx } = await page('#/cull');
  const tile = p.locator('.tile').nth(3);
  await tile.hover();
  await tile.getByRole('button', { name: 'Pick' }).click();
  if ((await tile.getAttribute('data-verdict')) !== 'pick') throw new Error('click Pick did not pick');
  await tile.getByRole('button', { name: 'Pick' }).click();
  if ((await tile.getAttribute('data-verdict')) !== 'pick') throw new Error('a second click on Pick cleared it');
  await tile.click();
  await p.keyboard.press('u');
  if ((await tile.getAttribute('data-verdict')) !== 'unflagged') throw new Error('U did not clear');
  await ctx.close();
});

await check('smoke-multiselect-flag', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').nth(0).click();
  await p.locator('.tile').nth(3).click({ modifiers: ['Shift'] });
  await p.keyboard.press('x');
  for (let i = 0; i <= 3; i++) if ((await verdict(p, i)) !== 'reject') throw new Error(`tile ${i} not rejected`);
  await p.keyboard.press('Control+z');
  await settled(p, 100, async () => {
    if ((await verdict(p, 0)) === 'reject' && (await verdict(p, 3)) === 'reject') throw new Error('undo did not revert the batch');
  });
  await ctx.close();
});

await check('smoke-survey-selection', async () => {
  // C on a selection: Cull's Survey on just those frames; ↵ with nothing kept refuses, Z then ↵ keeps one, rejects the rest and returns to the grid.
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').nth(0).click();
  await p.locator('.tile').nth(2).click({ modifiers: ['Shift'] });
  await p.keyboard.press('c');
  await p.getByTestId('bursts').waitFor();
  if (!/#\/moments\/sel\//.test(p.url())) throw new Error(`C on a selection went to ${p.url()}`);
  const cells = p.locator('[data-testid^="burst-"][data-verdict]');
  const n = await cells.count();
  if (n < 2) throw new Error(`expected the selection, got ${n} frames`);
  const before = await cells.evaluateAll((els) => els.map((e) => e.dataset.verdict).join());
  await p.keyboard.press('Enter');
  await p.waitForTimeout(300);
  const refused = await cells.evaluateAll((els) => els.map((e) => e.dataset.verdict).join());
  if (!before.includes('pick') && refused !== before) throw new Error(`↵ with nothing kept changed flags: ${before} -> ${refused}`);
  await p.keyboard.press('z');
  await p.keyboard.press('Enter');
  await settled(p, 2000, async () => {
    if (!/#\/cull/.test(p.url())) throw new Error(`a settled selection stayed at ${p.url()}`);
  });
  await ctx.close();
});

await check('smoke-stack-toggle', async () => {
  const { p, ctx } = await page('#/cull');
  const cover = p.locator('.tile.stk-shut').first();
  const id = await cover.getAttribute('data-testid');
  const size = Number((await cover.locator('[data-testid=stack-badge]').textContent()).trim());
  // S expands the current Stack: its frames number themselves and sit on a band.
  await cover.click();
  await p.keyboard.press('s');
  await p.waitForTimeout(200);
  const labels = await p.locator('.tile.stk-open [data-testid=stack-badge]').allTextContents();
  if (labels.length !== size || labels[0] !== `1/${size}`) throw new Error(`frame badges ${labels}`);
  if (!(await p.locator('[data-testid=stack-band]').count())) throw new Error('no band behind the expanded Stack');
  // S from another frame collapses and lands back on the cover.
  await p.keyboard.press('ArrowRight');
  await p.keyboard.press('s');
  await settled(p, 200, async () => {
    if (await p.locator('.tile.stk-open').count()) throw new Error('S did not collapse');
  });
  if ((await p.locator('.tile.cur').getAttribute('data-testid')) !== id) throw new Error('collapse did not land on the cover');
  // The band collapses on click too.
  await p.locator('.tile.stk-shut [data-testid=stack-badge]').first().click();
  await p.waitForTimeout(200);
  await p.locator('[data-testid=stack-band]').first().click({ position: { x: 2, y: 40 } });
  await settled(p, 200, async () => {
    if (await p.locator('.tile.stk-open').count()) throw new Error('clicking the band did not collapse');
  });
  await ctx.close();
});

await check('smoke-modes', async () => {
  const { p, ctx } = await page('#/cull');
  const mode = async () => p.locator('[data-testid=mode-switch] button.on').textContent();
  if (!(await mode())?.startsWith('Library')) throw new Error(`grid is not the Library: ${await mode()}`);
  await p.keyboard.press('ControlOrMeta+2');
  await settled(p, 300, async () => {
    if (!(await mode())?.startsWith('Cull')) throw new Error('⌘2 did not open Cull');
  });
  const rows = await p.locator('.moment-row').count();
  if (rows < 10) throw new Error(`expected every moment in the rail, got ${rows}`);
  // Every Photo is in exactly one moment: the rail's frame counts add up to the Shoot.
  const counts = await p.locator('.moment-row .moment-text .faint').allTextContents();
  const total = counts.reduce((a, c) => a + Number(c.match(/\d+/)?.[0] ?? 0), 0);
  if (total !== 112) throw new Error(`moments cover ${total} of 112 Photos`);
  // Z keeps, ↵ moves on and counts the moment done.
  const before = await p.getByTestId('bursts-progress-count').textContent();
  await p.keyboard.press('z');
  await p.keyboard.press('Enter');
  await settled(p, 200, async () => {
    if ((await p.getByTestId('bursts-progress-count').textContent()) === before) throw new Error('↵ did not finish the moment');
  });
  // Space opens the Loupe; Esc comes back to the same moment.
  const where = await p.locator('.view-file').textContent();
  await p.keyboard.press('Space');
  await p.waitForTimeout(300);
  await p.keyboard.press('Escape');
  await settled(p, 300, async () => {
    if ((await p.locator('.view-file').textContent()) !== where) throw new Error(`Esc from the Loupe went to ${await p.locator('.view-file').textContent()}, not back to ${where}`);
  });
  // ⇧↓ shows the next moment too, as rows; ⇧↑ takes it away.
  await p.keyboard.press('Shift+ArrowDown');
  await settled(p, 200, async () => {
    if ((await p.locator('.moment-band').count()) !== 2) throw new Error('⇧↓ did not add a row');
  });
  await p.keyboard.press('Shift+ArrowUp');
  await settled(p, 200, async () => {
    if (await p.locator('.moment-band').count()) throw new Error('⇧↑ did not drop the row');
  });
  // Edit mode lists the Picks; Export mode shows what goes out.
  await p.keyboard.press('ControlOrMeta+3');
  await settled(p, 500, async () => {
    if (!(await p.getByTestId('picks-rail').count())) throw new Error('⌘3 did not open Edit on a Pick');
  });
  await p.keyboard.press('ControlOrMeta+4');
  await p.waitForTimeout(400);
  const tiles = await p.locator('.export-tile').count();
  if (tiles < 1) throw new Error('Export mode shows no Picks');
  await p.keyboard.press('Backspace');
  await p.locator('.export-tile').first().click();
  await p.keyboard.press('Backspace');
  await settled(p, 150, async () => {
    if (!(await p.getByTestId('export-start').textContent())?.includes(`Export ${tiles - 1}`)) throw new Error('⌫ did not leave a Photo out');
  });
  // Remove location really toggles, and the Estimate follows the Size (Greg 2026-11-02).
  const loc = p.getByTestId('export-remove-location');
  const was = await loc.getAttribute('data-state');
  await loc.click();
  if ((await loc.getAttribute('data-state')) === was) throw new Error('Remove location did not toggle');
  await loc.click();
  const est = () => p.getByTestId('export-estimate').textContent();
  const full = await est();
  await p.getByRole('combobox', { name: 'Size' }).click();
  await p.getByRole('option', { name: /7680/ }).click();
  await settled(p, 100, async () => {
    if (!(await est())?.includes('7680 px') || (await est()) === full) throw new Error(`8K size did not change the Estimate: ${await est()}`);
  });
  await p.getByRole('combobox', { name: 'Size' }).click();
  await p.getByRole('option', { name: /Custom/ }).click();
  await p.getByTestId('export-custom-edge').fill('3000');
  await p.waitForTimeout(100);
  if (!(await est())?.includes('3000 px')) throw new Error(`Custom long edge did not reach the Estimate: ${await est()}`);
  await p.locator('.ex-form').screenshot({ path: `${out}05h-export-custom-size.png` });
  // Watermark, Display P3 and Apple Photos are there to set (Greg 2026-11-02).
  await p.getByTestId('export-watermark-on').click();
  await p.getByTestId('export-watermark-text').fill('© Greg Foster');
  await p.getByRole('combobox', { name: 'Color space' }).click();
  await p.getByRole('option', { name: 'Display P3' }).click();
  await p.getByTestId('export-to-photos').click();
  await settled(p, 100, async () => {
    if (!(await p.getByTestId('export-watermark-text').inputValue()).includes('Greg')) throw new Error('watermark text did not stick');
  });
  await p.locator('.ex-form').evaluate((el) => (el.scrollTop = el.scrollHeight));
  await p.locator('.ex-form').screenshot({ path: `${out}05i-export-advanced.png` });
  await p.getByRole('combobox', { name: 'Size' }).click();
  await p.getByRole('option', { name: 'Full size' }).click();
  await ctx.close();
});

await check('smoke-cull-merge', async () => {
  const { p, ctx } = await page('#/cull');
  await p.keyboard.press('n');
  await p.waitForTimeout(300);
  // From a Stack, show moments together until a second Stack is in view, then merge them.
  for (let i = 0; i < 40 && !(await p.locator('.view-file').textContent())?.includes('Stack of'); i++) await p.keyboard.press('Tab');
  for (let i = 0; i < 6 && !(await p.getByTestId('merge-stacks').count()); i++) {
    await p.keyboard.press('Shift+ArrowDown');
    await p.waitForTimeout(80);
  }
  const stackFrames = await p.locator('.moment-band').evaluateAll((els) => els.filter((e) => e.textContent.includes('Stack of')).reduce((a, e) => a + e.querySelectorAll('.burst-cell').length, 0));
  if (!(await p.getByTestId('merge-stacks').count())) throw new Error('no two Stacks to merge');
  const n = stackFrames;
  await p.keyboard.press('Shift+M');
  await settled(p, 300, async () => {
    if (await p.locator('.moment-band').count()) throw new Error('merge should leave one Stack');
  });
  // A big merged Stack may come in pages: count its frames from the footer.
  const merged = Number(((await p.locator('.view-foot').textContent()) ?? '').match(/(\d+) frames/)?.[1]);
  if (merged !== n) throw new Error(`merged Stack has ${merged} frames, want ${n}`);
  await ctx.close();
});

await check('smoke-bursts-keep-and-next', async () => {
  const { p, ctx } = await page('#/cull');
  await p.keyboard.press('n');
  await p.waitForTimeout(400);
  // Cull mode opens on the first moment; go to the first Stack.
  for (let i = 0; i < 40 && !(await p.locator('.view-file').textContent())?.includes('Stack of'); i++) await p.keyboard.press('Tab');
  const first = await p.locator('.view-file').textContent();
  const cells = p.locator('.burst-cell');
  const n = await cells.count();
  if (n < 2) throw new Error(`expected a Stack, got ${n} frames`);
  const ids = await cells.evaluateAll((els) => els.map((e) => e.getAttribute('data-testid')));
  // Enter keeps the focused (AI best) frame, rejects the rest (Cull flags every Photo) and moves on.
  await p.keyboard.press('Enter');
  await settled(p, 200, async () => {
    if ((await p.locator('.view-file').textContent()) === first) throw new Error('Enter did not move to the next Stack');
  });
  await p.keyboard.press('ArrowUp');
  await p.waitForTimeout(200);
  const vs = await Promise.all(ids.map((id) => p.getByTestId(id).getAttribute('data-verdict')));
  if (vs[0] !== 'pick' || vs.slice(1).some((v) => v !== 'reject')) throw new Error(`expected the best frame kept and the rest rejected, got ${vs}`);
  if ((await p.getByTestId('bursts-progress').getAttribute('title'))?.startsWith('0 ')) throw new Error('progress did not move');
  // Two Picks of your own: Enter rejects the others.
  await p.keyboard.press('Tab');
  for (let i = 0; i < 40 && !(await p.locator('.view-file').textContent())?.includes('Stack of'); i++) await p.keyboard.press('Tab');
  await p.waitForTimeout(200);
  const ids2 = await p.locator('.burst-cell').evaluateAll((els) => els.map((e) => e.getAttribute('data-testid')));
  await p.keyboard.press('p');
  await p.keyboard.press('ArrowRight');
  await p.keyboard.press('p');
  await p.keyboard.press('Enter');
  await p.waitForTimeout(150);
  await p.keyboard.press('ArrowUp');
  await p.waitForTimeout(200);
  const vs2 = await Promise.all(ids2.map((id) => p.getByTestId(id).getAttribute('data-verdict')));
  if (vs2.filter((v) => v === 'pick').length !== 2 || vs2.filter((v) => v === 'reject').length !== ids2.length - 2) throw new Error(`got ${vs2}`);
  await ctx.close();
});

await check('smoke-cull-flags-every-photo', async () => {
  const { p, ctx } = await page('#/moments');
  const count = async () => Number((await p.getByTestId('unflagged').textContent()).match(/\d+/)?.[0] ?? 0);
  const before = await count();
  if (!before) throw new Error('no unflagged count in the rail');
  // A run of singles with nothing picked: Enter rejects them all, so none stays Unflagged.
  for (let i = 0; i < 40 && !(await p.locator('.view-file').textContent())?.includes('single frames'); i++) await p.keyboard.press('Tab');
  const n = await p.locator('.burst-cell').count();
  await p.keyboard.press('Enter');
  await settled(p, 200, async () => {
    if ((await count()) !== before - n) throw new Error(`unflagged went ${before} -> ${await count()} after Enter on ${n} singles`);
  });
  // Skipped moments come back: Go to next lands on the first moment still unflagged.
  await p.getByTestId('next-unflagged').click();
  await settled(p, 200, async () => {
    if (!/ · 1 of /.test(await p.locator('.view-file').textContent())) throw new Error(`Go to next opened ${await p.locator('.view-file').textContent()}`);
  });
  // Leaving with Photos unflagged says how many.
  await p.keyboard.press('Escape');
  // Enter's own "Kept 0, rejected 3" toast may still be up, so look for the warning among them all.
  // Attached, not visible: under load Sonner can still be stacking it behind that toast (a flake
  // in the landing gate, 2026-11-02, with the warning already in the DOM).
  const warned = await p.locator('[data-sonner-toast]', { hasText: 'still unflagged' }).first().waitFor({ state: 'attached', timeout: 5000 }).then(() => true, () => false);
  if (!warned) throw new Error(`no unflagged warning on leaving: ${await p.locator('[data-sonner-toast]').allTextContents()}`);
  await ctx.close();
});

// Big Stacks come in pages sized to the screen, then a final look at the Picks (Greg, 2026-11-01).
await check('smoke-cull-big-stack-pages', async () => {
  const { p, ctx } = await page('#/moments', '', 1.7);
  const grid = p.getByTestId('survey-grid');
  for (let i = 0; i < 40 && !((await p.locator('.view-file').textContent()) ?? '').includes('page 1 of'); i++) await p.keyboard.press('Tab');
  const title = (await p.locator('.view-file').textContent()) ?? '';
  const pagesN = Number(await grid.getAttribute('data-pages'));
  if (!(pagesN > 1)) throw new Error(`no Stack was paged on a small window (${title})`);
  // Keep the first frame of every page; each ↵ settles a page and turns to the next.
  for (let k = 0; k < pagesN; k++) {
    await p.keyboard.press('z');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(150);
  }
  if ((await grid.getAttribute('data-page')) !== 'finals') throw new Error(`no final look after the last page (${await p.locator('.view-file').textContent()})`);
  if ((await p.locator('.burst-cell').count()) !== pagesN) throw new Error(`final look shows ${await p.locator('.burst-cell').count()} frames, wanted ${pagesN}`);
  // Drop one in the final look; ↵ ends the moment.
  await p.keyboard.press('x');
  await p.keyboard.press('Enter');
  await settled(p, 200, async () => {
    if ((await p.locator('.view-file').textContent()) === title) throw new Error('the moment did not end');
  });
  // Two moments can share a minute, so the row is found by its place ("2:14 PM · 2 of 26"), not its name.
  const nth = title.match(/ · (\d+) of /)?.[1];
  const row = p.getByTestId('moment-rail').locator(`.moment-row[data-moment="${nth}"]`);
  const state = (await row.locator('.moment-state').textContent())?.trim();
  if (state !== `kept ${pagesN - 1}`) throw new Error(`moment ${nth} reads "${state}" in the rail, wanted kept ${pagesN - 1} and every other frame rejected`);
  await ctx.close();
});

// Repeat Cull passes (Greg, 2026-11-01: "I like recursive culling passes"): once every Photo is
// flagged, Round 2 restacks the Picks; Z keeps, X cuts, and the Library shows how far each got.
await check('smoke-cull-round-two', async () => {
  const { p, ctx } = await page('#/moments');
  const done = p.getByTestId('bursts-done');
  // Pass 1: ↵ on every moment keeps its best frame (a Stack) or cuts a run of singles.
  for (let i = 0; i < 300 && !(await done.count()); i++) {
    await p.keyboard.press('Enter');
    await p.waitForTimeout(40);
  }
  if (!(await done.count())) throw new Error('pass 1 never finished');
  await p.getByTestId('next-round').click();
  await p.waitForTimeout(300);
  const title = async () => (await p.locator('.view-file').textContent()) ?? '';
  if (!(await title()).startsWith('Round 2 · ')) throw new Error(`Round 2 did not open: "${await title()}"`);
  if (!(await p.evaluate(() => location.hash)).startsWith('#/round/2')) throw new Error(`Round 2 is not in the URL: ${await p.evaluate(() => location.hash)}`);
  const pool = (await p.locator('.moment-row .moment-text .faint').allTextContents()).reduce((a, c) => a + Number(c.match(/\d+/)?.[0] ?? 0), 0);
  if (!(pool >= 2)) throw new Error(`Round 2 holds ${pool} Photos`);
  // Keep the first frame; cut everything else.
  await p.keyboard.press('z');
  await p.keyboard.press('Enter');
  await p.waitForTimeout(80);
  let enters = 2; // Undo steps: the Z, then its ↵
  for (let i = 0; i < 200 && !(await done.count()); i++) {
    await p.keyboard.press('x');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(40);
    enters += 2; // the X and its ↵
  }
  const said = (await done.textContent()) ?? '';
  if (!said.includes('Round 2 done: 1 of')) throw new Error(`done screen reads "${said}"`);
  // A cut stays a Pick: the Library still counts every Pick, and one Photo wears R2.
  await p.keyboard.press('Escape');
  await p.waitForTimeout(400);
  const badges = async () => p.getByTestId('round-badge').count();
  if ((await badges()) !== 1) throw new Error(`${await badges()} R2 badges in the Library, wanted 1`);
  await p.getByTestId('stars-filter').click();
  await p.getByTestId('round-filter-2').click();
  await settled(p, 200, async () => {
    if ((await p.locator('.grid-v figure.tile').count()) !== 1) throw new Error(`Round 2 filter shows ${await p.locator('.grid-v figure.tile').count()} Photos`);
  });
  await p.getByTestId('stars-filter').click();
  await p.getByTestId('round-filter-0').click();
  // Undo every Round 2 ↵: no Photo is past Round 1 again.
  await p.waitForTimeout(200);
  const trail = [];
  for (let i = 0; i < enters; i++) {
    await p.keyboard.press('Control+z');
    await p.waitForTimeout(30);
    trail.push(`${await badges()}:${(await p.locator('[data-sonner-toast]').last().textContent().catch(() => ''))?.slice(0, 40)}`);
  }
  await p.waitForTimeout(300);
  if (await badges()) throw new Error(`Undo left ${await badges()} R2 badges after ${enters}: ${trail.slice(-4).join(' | ')}`);
  await ctx.close();
});

// ← → move through the Photos in Edit, also right after dragging a slider or clicking the rail
// (Greg, 2026-11-01: "its not letting me arrow key through the photos").
await check('smoke-edit-arrow-keys', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await p.getByTestId('edit-stage').waitFor();
  const at = () => p.evaluate(() => location.hash);
  const start = await at();
  await p.keyboard.press('ArrowRight');
  await p.waitForTimeout(300);
  const second = await at();
  if (second === start) throw new Error('→ did not move to the next Photo');
  const slider = p.getByRole('slider', { name: 'Exposure' }).first();
  const box = await slider.locator('xpath=ancestor::*[contains(@class, "slider-root")][1]').boundingBox();
  await p.mouse.click(box.x + box.width * 0.8, box.y + box.height / 2);
  const before = await slider.getAttribute('aria-valuenow');
  await p.keyboard.press('ArrowRight');
  await settled(p, 300, async () => {
    if ((await at()) === second) throw new Error('→ after dragging a slider did not move on');
  });
  await p.keyboard.press('ArrowLeft');
  await settled(p, 300, async () => {
    if ((await at()) !== second) throw new Error(`← went to ${await at()}, wanted ${second}`);
  });
  if ((await p.getByRole('slider', { name: 'Exposure' }).first().getAttribute('aria-valuenow')) !== before) throw new Error('the arrow also moved the slider');
  // A slider reached with the keyboard keeps its arrows.
  await p.getByRole('slider', { name: 'Exposure' }).first().focus();
  await p.keyboard.press('ArrowRight');
  await settled(p, 300, async () => {
    if ((await at()) !== second) throw new Error('→ on a keyboard-focused slider changed Photo');
  });
  await ctx.close();
});

// To do hides finished moments and Tab skips them (Greg, 2026-11-02).
await check('smoke-cull-todo-filter', async () => {
  const { p, ctx } = await page('#/moments');
  const rows = () => p.getByTestId('moment-list').locator('.moment-row').count();
  const all = await rows();
  await p.keyboard.press('Enter'); // finish moment 1
  await p.waitForTimeout(200);
  await p.keyboard.press('t');
  await settled(p, 200, async () => {
    if ((await p.getByTestId('cull-todo').locator('xpath=ancestor::button[1]').getAttribute('aria-checked')) !== 'true' && (await p.getByTestId('cull-todo').locator('xpath=ancestor::button[1]').getAttribute('data-state')) !== 'on') throw new Error('T did not turn on To do');
  });
  const todo = await rows();
  if (todo !== all - 1) throw new Error(`To do lists ${todo} moments, wanted ${all - 1}`);
  // Shift+Tab from moment 2 skips the finished moment 1, so it stays on 2.
  const title = await p.locator('.view-file').textContent();
  await p.keyboard.press('Shift+Tab');
  await settled(p, 200, async () => {
    if ((await p.locator('.view-file').textContent()) !== title) throw new Error(`Shift+Tab went back to a finished moment: ${await p.locator('.view-file').textContent()}`);
  });
  await p.keyboard.press('t');
  await settled(p, 200, async () => {
    if ((await rows()) !== all) throw new Error('T again did not show All');
  });
  await ctx.close();
});

// Show next too with a big moment: its band wraps and no frame overlaps another (Greg, 2026-11-02).
await check('smoke-cull-rows-no-overlap', async () => {
  const { p, ctx } = await page('#/moments');
  // Merge the first two Stacks into one big one, then show the next moment beside it.
  for (let i = 0; i < 40 && !(await p.locator('.view-file').textContent())?.includes('Stack'); i++) await p.keyboard.press('Tab');
  for (let i = 0; i < 6 && !(await p.getByTestId('merge-stacks').count()); i++) await p.keyboard.press('Shift+ArrowDown');
  await p.getByTestId('merge-stacks').click();
  await p.waitForTimeout(300);
  await p.keyboard.press('Shift+ArrowDown');
  await settled(p, 400, async () => {
    if (!(await p.getByTestId('moment-rows').count())) throw new Error('Show next too did not show rows');
  });
  const boxes = await p.locator('.moment-rows .burst-cell > .photo').evaluateAll((els) => els.map((e) => { const r = e.getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom]; }));
  if (boxes.length < 8) throw new Error(`only ${boxes.length} frames in rows`);
  for (let i = 0; i < boxes.length; i++)
    for (let j = i + 1; j < boxes.length; j++) {
      const [a, b] = [boxes[i], boxes[j]];
      if (a[0] < b[2] - 1 && b[0] < a[2] - 1 && a[1] < b[3] - 1 && b[1] < a[3] - 1) throw new Error(`frames ${i} and ${j} overlap`);
    }
  await p.screenshot({ path: `${out}05h-cull-rows-big.png` });
  await ctx.close();
});

// A paged Stack shows its pages: Page 1 of N, next/previous, and a finished page turns itself.
await check('smoke-cull-page-bar', async () => {
  const { p, ctx } = await page('#/moments', '', 1.7);
  for (let i = 0; i < 40 && !(await p.getByTestId('page-bar').count()); i++) await p.keyboard.press('Tab');
  if (!(await p.getByTestId('page-bar').count())) throw new Error('no page bar on a paged Stack');
  const label = () => p.getByTestId('page-label').textContent();
  if (!/^Page 1 of \d/.test(await label())) throw new Error(`page bar says ${await label()}`);
  await p.getByTestId('page-next').click();
  if (!/^Page 2 of/.test(await label())) throw new Error(`Next page went to ${await label()}`);
  await p.keyboard.press('BracketLeft');
  if (!/^Page 1 of/.test(await label())) throw new Error(`[ went to ${await label()}`);
  // Flag every frame of page 1 by hand: the page turns by itself.
  const n = await p.locator('.burst-cell').count();
  for (let i = 0; i < n; i++) {
    await p.keyboard.press(i === 0 ? 'z' : 'x');
    if (i < n - 1) await p.keyboard.press('ArrowRight');
  }
  await p.waitForTimeout(300);
  if (!/^Page 2 of/.test(await label())) throw new Error(`a finished page did not turn: ${await label()}`);
  // Going back to it stays there.
  await p.keyboard.press('BracketLeft');
  await settled(p, 300, async () => {
    if (!/^Page 1 of/.test(await label())) throw new Error(`[ back to a finished page bounced to ${await label()}`);
  });
  await ctx.close();
});

await check('smoke-keepers-first-holds-what-you-passed', async () => {
  const { p, ctx } = await page('#/cull');
  await p.keyboard.press('Shift+K');
  if ((await p.getByTestId('sort').getAttribute('data-sort')) !== 'keepers:asc') throw new Error('⇧K did not choose Keepers first');
  await p.keyboard.press('Enter');
  await p.waitForTimeout(400);
  const seen = [await p.evaluate(() => location.hash)];
  for (let i = 0; i < 12; i++) {
    await p.keyboard.press(i % 3 ? 'p' : 'x');
    await p.waitForTimeout(240);
    seen.push(await p.evaluate(() => location.hash));
  }
  await p.waitForTimeout(1600);
  if (!(await p.getByTestId('up-next').count())) throw new Error('no Up next mark in the filmstrip');
  // Walking back retraces the frames flagged, in order: nothing behind moved.
  for (let i = seen.length - 2; i >= 0; i--) {
    const was = await p.evaluate(() => location.hash);
    await p.keyboard.press('ArrowLeft');
    await p.waitForFunction((w) => location.hash !== w, was, { timeout: 3000 }).catch(() => {});
    const at = await p.evaluate(() => location.hash);
    if (at !== seen[i]) throw new Error(`frame ${i} moved: ${at} vs ${seen[i]} (flagged ${seen.map((h) => h.split('/').pop()).join(' ')})`);
  }
  await ctx.close();
});

await check('smoke-apply-look', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await p.getByRole('slider', { name: 'Temp' }).first().focus();
  for (let i = 0; i < 5; i++) await p.keyboard.press('ArrowRight');
  await p.getByTestId('apply-look-offer').waitFor({ timeout: 3000 });
  await p.getByTestId('apply-look-offer-open').click();
  const tiles = p.getByTestId('apply-look-tile');
  await tiles.first().waitFor({ timeout: 3000 });
  const go = await p.getByTestId('apply-look-go').textContent();
  const n = Number(/Apply to (\d+)/.exec(go ?? '')?.[1]);
  if (!n) throw new Error(`nothing to apply to: ${go}`);
  await tiles.nth(1).click();
  const after = Number(/Apply to (\d+)/.exec((await p.getByTestId('apply-look-go').textContent()) ?? '')?.[1]);
  if (after !== n - 1) throw new Error(`unticking left ${after}, expected ${n - 1}`);
  await p.keyboard.press('Enter');
  await p.getByText(/Look applied to/).first().waitFor({ timeout: 3000 });
  if (await p.getByTestId('apply-look-offer').count()) throw new Error('the offer stayed after Apply');
  await ctx.close();
});

// Applies a built-in Preset from the Presets tab (its group opened if closed), then back to Edit.
async function applyPresetTab(p, id, group) {
  await p.getByRole('tab', { name: 'Presets' }).click();
  const sec = p.getByTestId(`section-presets-${group}`);
  if ((await sec.getAttribute('class')).split(' ').indexOf('open') < 0) await sec.locator('.dev-section-toggle').click();
  await sec.getByTestId(`preset-${id}`).click();
  await p.getByRole('tab', { name: 'Edit', exact: true }).click();
}

await check('smoke-edit-v2-recommended-fixes-people-crop', async () => {
  const { p, ctx } = await page('#/edit/p15');
  // A Look from Presets (Edit's Recommended row moved there, Greg 2026-10-22), then a fix that toggles.
  const temp = async () => Number((await p.locator('.slider', { hasText: 'Temp' }).first().locator('.val').textContent()).replace('−', '-'));
  const t0 = await temp();
  await applyPresetTab(p, 'warm-film', 'Film');
  if ((await temp()) !== t0 + 12) throw new Error(`Warm film should add 12 to temp ${t0}, got ${await temp()}`);
  await applyPresetTab(p, 'natural', 'Essentials');
  if ((await temp()) !== t0) throw new Error(`switching Looks left temp ${await temp()}, was ${t0}`);
  await p.getByTestId('fix-shadows').click();
  if ((await p.getByTestId('fix-shadows').getAttribute('aria-pressed')) !== 'true') throw new Error('Lift shadows did not turn on');
  await p.getByTestId('fix-shadows').click();
  if ((await p.getByTestId('fix-shadows').getAttribute('aria-pressed')) !== 'false') throw new Error('Lift shadows did not turn off');
  // A person Mask with the people picker and parts.
  await p.getByRole('tab', { name: 'Masking' }).click();
  await p.getByTestId('mask-create').getByRole('button', { name: 'People' }).click();
  await p.getByRole('button', { name: 'Person 2' }).click();
  await p.getByLabel('Hair', { exact: true }).click();
  if (!(await p.locator('.mask-row.sel', { hasText: 'Faces · Person 2' }).count())) throw new Error('the person Mask did not follow the picker');
  // Crop at 4:5 and back.
  await p.getByRole('tab', { name: 'Crop' }).click();
  await p.getByRole('radio', { name: '4:5' }).click();
  if ((await p.getByRole('radio', { name: '4:5' }).getAttribute('aria-checked')) !== 'true') throw new Error('4:5 did not take');
  if (!(await p.getByTestId('crop-overlay').count())) throw new Error('no crop box on the photo');
  await ctx.close();
});

await check('smoke-lens-corrections', async () => {
  const { p, ctx } = await page('#/edit/p15');
  const optics = p.getByTestId('section-optics');
  await optics.locator('.dev-section-toggle').click();
  const seg = optics.getByRole('group', { name: 'Lens corrections' });
  if ((await seg.getByRole('radio', { name: 'What the camera corrected in its own JPEG' }).getAttribute('data-state')) !== 'on') throw new Error('Lens corrections should start As camera');
  await seg.getByText('Off', { exact: true }).click();
  await p.waitForTimeout(150);
  await optics.scrollIntoViewIfNeeded();
  await p.screenshot({ path: `${out}smoke-lens-corrections.png` });
  // ⌘Z puts it back.
  await p.keyboard.press('Control+z');
  await settled(p, 150, async () => {
    if ((await seg.getByRole('radio', { name: 'What the camera corrected in its own JPEG' }).getAttribute('data-state')) !== 'on') throw new Error('Undo should put Lens corrections back to As camera');
  });
  await ctx.close();
});

await check('smoke-copy-paste-settings', async () => {
  const { p, ctx } = await page('#/edit/p15');
  const temp = async () => Number((await p.locator('.slider', { hasText: 'Temp' }).first().locator('.val').textContent()).replace('−', '-'));
  // Waits for the slider to show what it should (a loaded machine is slower than a fixed pause).
  const tempBecomes = async (ok) => {
    for (let i = 0; i < 100 && !ok(await temp()); i++) await p.waitForTimeout(100);
    return temp();
  };
  // Wait for what each key does instead of fixed pauses: the dialog closes, the Photo changes.
  const closed = () => p.getByTestId('settings-dialog').waitFor({ state: 'detached', timeout: 10000 });
  const step = async (key) => {
    const was = await p.evaluate(() => location.hash);
    await p.keyboard.press(key);
    await p.waitForFunction((h) => location.hash !== h, was, { timeout: 10000 });
  };
  await applyPresetTab(p, 'warm-film', 'Film');
  // ⇧⌘C asks which groups, Lightroom-style; untick White balance and nothing of it travels.
  await p.keyboard.press('Control+Shift+c');
  await p.getByTestId('settings-dialog').waitFor();
  await p.screenshot({ path: `${out}smoke-copy-settings-dialog.png` });
  await p.getByTestId('paste-wb').click();
  await p.keyboard.press('Enter');
  await closed();
  await step('Control+ArrowRight');
  await p.keyboard.press('Control+Shift+v');
  await settled(p, 200, async () => {
    if ((await temp()) !== 0) throw new Error(`White balance was unticked but temp is ${await temp()}`);
  });
  // ⌥⌘V pastes the previous Photo's settings with the groups last chosen; tick wb again first.
  await p.keyboard.press('Control+Shift+c');
  await p.getByTestId('settings-dialog').waitFor();
  await p.getByTestId('paste-wb').click();
  await p.keyboard.press('Escape');
  await closed();
  await p.keyboard.press('Control+Alt+v');
  await settled(p, 200, async () => {
    if ((await temp()) !== 0) throw new Error('Esc should not have changed the remembered groups');
  });
  // The dialog remembers the last groups, Lightroom-style: tick White balance and copy.
  await step('Control+ArrowLeft');
  await p.keyboard.press('Control+Shift+c');
  await p.getByTestId('settings-dialog').waitFor();
  if ((await p.getByTestId('paste-wb').getAttribute('data-state')) !== 'unchecked') throw new Error('the dialog forgot the last groups');
  await p.getByTestId('paste-wb').click();
  await p.keyboard.press('Enter');
  await closed();
  await step('Control+ArrowRight');
  await p.keyboard.press('Control+Shift+v');
  await settled(p, 200, async () => {
    if ((await tempBecomes((t) => t !== 0)) === 0) throw new Error('pasting with White balance ticked left temp at 0');
  });
  await p.keyboard.press('Control+z');
  await settled(p, 200, async () => {
    if ((await tempBecomes((t) => t === 0)) !== 0) throw new Error(`Undo left temp at ${await temp()}`);
  });
  // ⇧⌘V straight after ⌘→, with no pause: it lands on the Photo now in front, never on the
  // one just left (the keys read the current Photo when pressed, not from the last render).
  await p.keyboard.press('Control+ArrowRight');
  await p.keyboard.press('Control+Shift+v');
  if ((await tempBecomes((t) => t !== 0)) === 0) throw new Error('⇧⌘V right after ⌘→ pasted nothing on the new Photo');
  await ctx.close();
});

await check('smoke-esc-on-a-menu-keeps-the-selection', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').nth(0).click();
  await p.locator('.tile').nth(2).click({ modifiers: ['Shift'] });
  const selected = () => p.locator('.tile.sel').count();
  const before = await selected();
  await p.locator('.tile').nth(0).click({ button: 'right' });
  await p.getByRole('menu').waitFor();
  await p.keyboard.press('Escape');
  await p.getByRole('menu').waitFor({ state: 'detached' });
  if ((await selected()) !== before) throw new Error(`Esc on the menu changed the selection (${before} -> ${await selected()})`);
  await p.keyboard.press('Escape');
  await settled(p, 100, async () => {
    if ((await selected()) >= before) throw new Error('a second Esc should clear the selection');
  });
  await ctx.close();
});

await check('smoke-sync-settings-from-grid', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').nth(0).click();
  await p.locator('.tile').nth(3).click({ modifiers: ['Shift'] });
  await p.locator('.tile').nth(0).click({ button: 'right' });
  await p.getByRole('menuitem', { name: /Sync settings to 3 selected/ }).waitFor();
  await p.screenshot({ path: `${out}smoke-sync-settings-menu.png` });
  // Sync goes through the Apply popover: the three others drawn, untick to leave one out.
  await p.getByRole('menuitem', { name: /Sync settings to 3 selected/ }).click();
  await p.getByTestId('apply-edit').waitFor();
  await p.keyboard.press('Escape');
  await settled(p, 200, async () => {
    if (!(await p.getByText('4 selected').count())) throw new Error('Esc on the popover also cleared the selection');
  });
  await p.keyboard.press('Control+Shift+s');
  await p.getByTestId('apply-edit').waitFor();
  const title = await p.getByTestId('apply-edit').locator('.apply-look-title').textContent();
  if (!/^Sync /.test(title ?? '')) throw new Error(`sync popover says ${title}`);
  const n = await p.getByTestId('apply-edit-tile').count();
  if (n !== 4) throw new Error(`the sync popover should show the source and 3 others, shows ${n}`);
  await p.screenshot({ path: `${out}smoke-sync-settings-popover.png` });
  await p.keyboard.press('Escape');
  if (!p.url().includes('#/cull')) throw new Error('Esc left the grid');
  await ctx.close();
});

await check('smoke-presets-apply-and-undo', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await p.getByRole('tab', { name: 'Presets' }).click();
  if ((await p.getByTestId('presets-suggested').locator('.preset').count()) < 4) throw new Error('no Suggested row');
  await p.getByTestId('section-presets-Black and white').locator('.dev-section-toggle').click();
  await p.getByTestId('preset-bw-contrast').click();
  await settled(p, 200, async () => {
    if ((await p.locator('.preset.on').count()) !== 1) throw new Error('the preset did not apply');
  });
  const amount = p.getByTestId('preset-amount');
  if (!/B&W contrast/.test(await amount.textContent())) throw new Error('the Amount slider does not name the preset');
  await amount.getByRole('slider').focus();
  await p.keyboard.press('PageDown');
  if (Number(await amount.locator('.val').textContent()) >= 100) throw new Error('the Amount did not go down');
  if ((await p.locator('.preset.on').count()) !== 1) throw new Error('changing the Amount took the preset off');
  await p.keyboard.press('Meta+z');
  await p.keyboard.press('Control+z');
  await settled(p, 200, async () => {
    if ((await p.locator('.preset.on').count()) !== 0) throw new Error('Undo left the preset on');
  });
  await ctx.close();
});

await check('smoke-suggestions-preview-accept-undo', async () => {
  const { p, ctx } = await page('#/edit/p15');
  const takes = await p.locator('[data-testid="take"]').count();
  if (takes < 3) throw new Error(`expected your edit plus takes, got ${takes}`);
  await p.keyboard.press('Tab');
  await p.keyboard.press('Tab');
  const flag = await p.locator('[data-testid="previewing"]').textContent();
  if (!/Punchy/.test(flag ?? '')) throw new Error(`Tab twice should preview the second take, got ${flag}`);
  if (!(await p.locator('[data-testid="take-diff"]').isVisible())) throw new Error('no diff for the take');
  await p.keyboard.press('Enter');
  await settled(p, 200, async () => {
    if (await p.locator('[data-testid="previewing"]').count()) throw new Error('still previewing after accept');
  });
  const exposure = await p.getByRole('slider', { name: 'Exposure' }).first().getAttribute('aria-valuenow');
  // Punchy's own exposure (dummy takes in data/suggestions.ts): accepting at 100% sets it.
  if (Number(exposure) !== 0.35) throw new Error(`accepting should set exposure 0.35, got ${exposure}`);
  await p.keyboard.press('Control+z');
  await p.waitForTimeout(200);
  const back = await p.getByRole('slider', { name: 'Exposure' }).first().getAttribute('aria-valuenow');
  if (Number(back) === 0.35) throw new Error('undo did not put the edit back');
  // ⇧⌘A opens Apply look (ui/ApplyLook.tsx); Return applies it to the rest.
  await p.keyboard.press('Control+Shift+a');
  await p.getByTestId('apply-look').waitFor();
  await p.keyboard.press('Enter');
  await p.getByTestId('apply-look').waitFor({ state: 'detached' });
  // The Undo's toast may still be up above it: look for Apply look's own.
  const applied = p.locator('[data-sonner-toast]', { hasText: /Look applied to \d+ Photos/ });
  await applied.first().waitFor({ timeout: 5000 }).catch(async () => {
    throw new Error(`no toast for Apply look: ${(await p.locator('[data-sonner-toast]').allTextContents()).join(' | ')}`);
  });
  await ctx.close();
});

await check('smoke-grid-accept-first-takes', async () => {
  const { p, ctx } = await page('#/cull');
  const badges = await p.locator('[data-testid="takes-badge"]').count();
  if (!badges) throw new Error('no Suggestions badges in the grid');
  // Two Picks side by side (Picks get takes first).
  await p.locator('.tile').nth(5).click();
  await p.locator('.tile').nth(6).click({ modifiers: ['Shift'] });
  // A on more than one opens the Apply popover with each take drawn; Return accepts them.
  await p.keyboard.press('a');
  await p.getByTestId('apply-edit').waitFor();
  const n = await p.getByTestId('apply-edit-tile').count();
  if (n !== 2) throw new Error(`the popover should show the 2 takes, shows ${n}`);
  await p.screenshot({ path: `${out}smoke-grid-accept-first-takes-popover.png` });
  await p.keyboard.press('Enter');
  await p.getByTestId('apply-edit').waitFor({ state: 'detached' });
  await p.waitForTimeout(200);
  const toast = await p.locator('[data-sonner-toast]').first().textContent();
  if (!/Suggestions on 2 Photos/.test(toast ?? '')) throw new Error(`expected one batch for 2 Photos, got ${toast}`);
  await ctx.close();
});

await check('smoke-import-path-no-spaces', async () => {
  const { p, ctx } = await page('#/import');
  const path = await p.locator('#copy').inputValue();
  if (/\s/.test(path)) throw new Error(`path has spaces: ${path}`);
  await p.locator('#copy').fill('~/Pictures/My Shoot');
  const typed = await p.locator('#copy').inputValue();
  if (/\s/.test(typed)) throw new Error(`typed path kept spaces: ${typed}`);
  await ctx.close();
});

// A missing local model is said once, with the fix, in the Background work panel and Work mode:
// its jobs wait instead of failing (2026-11-27: 24 jobs failed on an Ollama 404).
await check('smoke-queue-says-which-model-it-needs', async () => {
  const { p, ctx } = await page('#/cull');
  await p.goto(`${base}?queue=needs-model#/cull`);
  await p.reload();
  await p.locator('[data-testid="status-bar"] [data-testid="status-prepare"]').first().click();
  const note = p.getByTestId('queue-model-needed');
  await note.waitFor();
  const text = await note.innerText();
  if (!/Keywords need the model qwen3-vl:2b-instruct/.test(text) || !/ollama pull qwen3-vl:2b-instruct/.test(text) || !/21 jobs/.test(text)) throw new Error(`The model notice reads "${text}"`);
  if (/—/.test(text)) throw new Error('The model notice has an em-dash');
  await p.getByTestId('queue-popover').screenshot({ path: `${out}15b-queue-needs-model.png` });
  await p.keyboard.press('Escape');
  await p.keyboard.press('ControlOrMeta+5');
  const pill = p.getByTestId('work-model-needed');
  await pill.waitFor();
  if ((await pill.innerText()).trim() !== 'Needs a model') throw new Error(`Work mode's pill reads "${await pill.innerText()}"`);
  await p.locator('.wm-pills').screenshot({ path: `${out}15c-work-needs-model.png` });
  await ctx.close();
});

// Both lanes busy: the panel lists the main lane's job and the Denoise beside it, which says
// what it waits on (2026-11-28: it named only whichever started first).
await check('smoke-queue-lists-both-lanes', async () => {
  const { p, ctx } = await page('#/cull');
  await p.goto(`${base}?queue=two-lanes#/cull`);
  await p.reload();
  await p.locator('[data-testid="status-bar"] [data-testid="status-prepare"]').first().click();
  const panel = p.getByTestId('queue-popover');
  await panel.waitFor();
  const text = await panel.innerText();
  if (!/Denoise DSC08290\.ARW/.test(text) || !/Waiting: the language model is answering/.test(text) || !/Suggestions · Tahoe/.test(text)) throw new Error(`The panel reads "${text}"`);
  await panel.screenshot({ path: `${out}15d-queue-two-lanes.png` });
  await ctx.close();
});

await check('smoke-queue-says-denoise-waits-for-a-calmer-mac', async () => {
  const { p, ctx } = await page('#/cull');
  await p.goto(`${base}?queue=denoise-waits#/cull`);
  await p.reload();
  await p.locator('[data-testid="status-bar"] [data-testid="status-prepare"]').first().click();
  const panel = p.getByTestId('queue-popover');
  await panel.waitFor();
  const note = await p.getByTestId('queue-denoise-waiting').innerText();
  if (!/Mac is busy with other work/.test(note) || !/still runs/.test(note)) throw new Error(`The note reads "${note}"`);
  await panel.screenshot({ path: `${out}15e-queue-denoise-waits.png` });
  await ctx.close();
});

await check('smoke-queue-drag-reorders', async () => {
  const { p, ctx } = await page('#/cull');
  // The demo Shoot is preparing: its Status bar line opens the same Background work panel.
  await p.locator('[data-testid="status-bar"] [data-testid="status-prepare"]').first().click();
  await p.getByTestId('queue-popover').waitFor();
  const labels = () => p.getByTestId('queue-jobs').locator('.job-label').allTextContents();
  const before = await labels();
  const rows = p.getByTestId('queue-jobs').getByTestId('queue-job');
  await rows.nth(2).dragTo(rows.nth(0));
  await p.waitForTimeout(200);
  const after = await labels();
  if (after[0] !== before[2]) throw new Error(`drag didn't move ${before[2]} to the top: ${after.join(' / ')}`);
  await rows.nth(2).hover();
  await p.screenshot({ path: `${out}15-queue-reorder.png` });
  await p.waitForTimeout(3300); // a poll must not undo it
  if ((await labels())[0] !== before[2]) throw new Error('the next poll put the old order back');
  await ctx.close();
});

await check('smoke-meter-shows-ai-usage', async () => {
  const { p, ctx } = await page('#/cull');
  const line = p.locator('[data-testid="status-bar"] [data-testid="meter"]');
  const text = await line.innerText();
  if (!/^AI is using \d+% of the Mac$/.test(text.trim())) throw new Error(`meter line reads "${text}"`);
  await p.screenshot({ path: `${out}16-meter-line.png`, clip: { x: 0, y: 900 - 60, width: 720, height: 60 } });
  await line.click();
  await p.getByTestId('meter-panel').waitFor();
  const model = await p.getByTestId('meter-local_model').innerText();
  if (!/GB/.test(model)) throw new Error(`local model row reads "${model}"`);
  await p.screenshot({ path: `${out}16-meter-panel.png` });
  await ctx.close();
});

// One Status bar in every mode (Greg, 2026-11-01): the AI meter and the Queue always sit at
// its left, and each screen's own footer sits in its middle instead of a second bar.
await check('smoke-status-bar-every-mode', async () => {
  const { p, ctx } = await page('#/cull');
  for (const [mode, hash, foot] of [['Library', '#/cull', /Pick/], ['Cull', '#/moments', /Keep/], ['Edit', '#/edit/p3', null], ['Export', '#/export', /Leave out/], ['Work', '#/work', /Walk away/], ['Loupe', '#/loupe/p3', null]]) {
    await p.evaluate((h) => (location.hash = h), hash);
    const bar = p.getByTestId('status-bar');
    // Wait for the mode's bar, not a fixed 600 ms (a busy box drew Library late, 2026-11-02).
    await bar.first().waitFor({ timeout: 10000 }).catch(() => {});
    await bar.getByTestId('status-prepare').first().waitFor({ timeout: 10000 }).catch(() => {});
    if ((await bar.count()) !== 1) throw new Error(`${mode}: ${await bar.count()} Status bars`);
    if (!(await bar.getByTestId('meter').isVisible())) throw new Error(`${mode}: no AI meter in the Status bar`);
    // The demo Shoot is preparing, so Prepare's line stands for the Queue's.
    if (!(await bar.getByTestId('status-prepare').isVisible())) throw new Error(`${mode}: no Prepare (Background work) in the Status bar`);
    const box = await bar.boundingBox();
    if (Math.round(box.y + box.height) !== 900 || box.x !== 0 || box.width !== 1440) throw new Error(`${mode}: the Status bar isn't across the window bottom (${JSON.stringify(box)})`);
    if (foot && !foot.test(await bar.locator('.status-mid').innerText())) throw new Error(`${mode}: the screen's footer isn't in the Status bar`);
    if (await p.locator('footer.view-foot, footer.panel-foot').count()) throw new Error(`${mode}: a second footer bar`);
    await p.screenshot({ path: `${out}16-status-${mode.toLowerCase()}.png`, clip: { x: 0, y: 900 - 60, width: 1440, height: 60 } });
  }
  await ctx.close();
});

await check('smoke-work-mode', async () => {
  const { p, ctx } = await page('#/cull');
  await p.keyboard.press('ControlOrMeta+5');
  await p.getByTestId('work-screen').waitFor();
  if ((await p.getByTestId('work-stage').count()) < 5) throw new Error('Work mode: no Prepare stages');
  if (!/Ready at/.test(await p.getByTestId('work-ready').innerText())) throw new Error('Work mode: no "Ready at" time');
  if (!(await p.getByTestId('work-run-all-button').isVisible())) throw new Error('Work mode: no Run it all');
  if (!/Paused while asleep/.test(await p.getByTestId('work-interrupted').first().innerText())) throw new Error('Work mode: a job the lid interrupted does not say "Paused while asleep"');
  await p.screenshot({ path: `${out}17-work-mode.png` });
  await p.keyboard.press('Escape');
  await settled(p, 400, async () => {
    if (!(await p.evaluate(() => location.hash)).startsWith('#/cull')) throw new Error('Work mode: Esc did not go back to the Library');
  });
  await p.evaluate(() => (location.hash = '#/export'));
  await p.getByTestId('finish-open').click();
  await p.getByTestId('finish-popover').waitFor();
  await p.screenshot({ path: `${out}17-finish.png` });
  await ctx.close();
});

// One place for all background work (Greg, 2026-11-02): an Export runs as a line in the Status
// bar, in the Background work panel and in Work mode's Running list, with Stop, never as a
// toast of its own; its result arrives as a short toast when it ends.
await check('smoke-export-in-background-work', async () => {
  const { p, ctx } = await page('#/cull');
  await p.evaluate(() => (window.__argusExportDelay = 1500));
  await p.keyboard.press('Control+e');
  await p.getByTestId('export-start').click();
  const bar = p.getByTestId('status-bar');
  await bar.getByTestId('status-export').waitFor();
  if (await p.locator('[data-sonner-toast]').filter({ hasText: /Exporting/ }).count()) throw new Error('Export still shows its own progress toast');
  await p.keyboard.press('Escape');
  await bar.getByTestId('status-export').click();
  const panel = p.getByTestId('queue-popover');
  await panel.waitFor();
  if (!/Exporting \d+/.test(await panel.innerText())) throw new Error('Background work panel: no Export under Running');
  await p.screenshot({ path: `${out}17c-panel-export.png`, clip: { x: 0, y: 380, width: 720, height: 520 } });
  await p.keyboard.press('Escape');
  await panel.waitFor({ state: 'detached' });
  await p.keyboard.press('ControlOrMeta+5');
  await p.getByTestId('work-screen').waitFor();
  const row = p.locator('[data-testid="work-running"][data-kind="export"]');
  await row.waitFor();
  if (!/Exporting \d+/.test(await row.innerText())) throw new Error(`Work mode's Running row reads "${await row.innerText()}"`);
  await p.getByTestId('work-jobs').screenshot({ path: `${out}17b-work-running-export.png` });
  await row.getByTestId('work-running-stop').click();
  await row.waitFor({ state: 'detached', timeout: 5000 });
  const done = p.getByTestId('export-status');
  await done.waitFor();
  if (!/^Stopped\./.test(await done.innerText())) throw new Error(`Stop: the result reads "${await done.innerText()}"`);
  await ctx.close();
});

await check('smoke-ai-marks-show-queued-and-working', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').first().waitFor();
  const marks = await p.getByTestId('ai-mark').evaluateAll((els) => els.map((e) => e.className));
  if (!marks.some((c) => c.includes('queued'))) throw new Error(`no queued marks: ${marks.length}`);
  await p.getByTestId('stars-filter').click();
  await p.getByTestId('ai-filter-waiting').click();
  const left = await p.locator('.grid-v .tile').count();
  const withMark = await p.locator('.grid-v .tile [data-testid="ai-mark"]').count();
  if (!left || left !== withMark) throw new Error(`Waiting filter shows ${left} tiles, ${withMark} with a mark`);
  await ctx.close();
});

await check('smoke-next-step-after-cull', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').first().click();
  if (await p.getByTestId('next-step').count()) throw new Error('the next-step line should hide while there are Picks');
  // The demo cull Picks; clear every flag to get the live rules cull's state (nothing Picked).
  await p.locator('.tile').first().click({ button: 'right' });
  await p.getByRole('menuitem', { name: 'Expand all Stacks' }).click();
  await p.keyboard.press('ControlOrMeta+a');
  await p.keyboard.press('u');
  await p.keyboard.press('Escape');
  await p.getByTestId('next-step').waitFor();
  await p.locator('.tile').first().click({ button: 'right' });
  await p.getByRole('menuitem', { name: 'Collapse all Stacks' }).click();
  await p.waitForTimeout(1200);
  await p.screenshot({ path: `${out}19-next-step.png` });
  const label = await p.getByTestId('next-pick-best').textContent();
  const n = Number(label?.match(/(\d+)\s*$/)?.[1]);
  await p.getByTestId('next-pick-best').click();
  await p.waitForTimeout(200);
  const picks = await p.locator('.grid-v .tile[data-verdict="pick"]').count();
  if (!n || picks < 1) throw new Error(`Pick Best Photos (${n}) made ${picks} visible Picks`);
  if (await p.getByTestId('next-step').count()) throw new Error('the line should go once something is Picked');
  await p.keyboard.press('ControlOrMeta+z');
  await p.getByTestId('next-step').waitFor();
  await ctx.close();
});

// How the AI helps (2026-11-30): ⌘K opens the sheet, one row per AI feature, and the cull's row
// knows the demo Shoot is already culled.
await check('smoke-ai-guide', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').first().waitFor();
  await p.keyboard.press('ControlOrMeta+k');
  await p.keyboard.type('How the AI helps');
  await p.keyboard.press('Enter');
  await p.getByTestId('ai-guide').waitFor();
  const rows = await p.locator('.guide-row').count();
  if (rows !== 6) throw new Error(`the sheet lists ${rows} AI features, not 6`);
  const cull = await p.getByTestId('guide-ai-cull').innerText();
  if (!/Done for this Shoot/.test(cull)) throw new Error(`the cull row reads "${cull}"`);
  await p.screenshot({ path: `${out}19-ai-guide.png` });
  await ctx.close();
});

await check('smoke-tiles-compact-by-default-j-cycles', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').first().waitFor();
  const shown = () => p.locator('.grid-v [data-testid="takes-badge"]').evaluateAll((els) => els.filter((e) => e.offsetParent).length);
  if (await shown()) throw new Error('compact tiles (the default) should hide the Suggestions badges');
  await p.keyboard.press('j'); // photo only
  if (await p.locator('.grid-v .tile figcaption').first().isVisible()) throw new Error('photo only should drop the caption row');
  await p.keyboard.press('j'); // everything
  if (!(await shown())) throw new Error('everything should show the Suggestions badges');
  await ctx.close();
});

await check('smoke-eye-badges-on-tiles-and-loupe', async () => {
  const { p, ctx } = await page('#/cull');
  await p.locator('.tile').first().waitFor();
  await p.keyboard.press('j');
  await p.keyboard.press('j'); // compact -> photo only -> everything, so the tile shot shows its badges
  const closed = await p.locator('.grid-v [data-testid="eyes-closed"]').count();
  const soft = await p.locator('.grid-v [data-testid="soft-focus"]').count();
  if (!closed || !soft) throw new Error(`badges: ${closed} closed, ${soft} soft`);
  // Informational only: a closed-eye Photo keeps whatever flag it had.
  const tile = p.locator('.grid-v .tile:has([data-testid="eyes-closed"])').first();
  await tile.scrollIntoViewIfNeeded();
  await tile.locator('.ph').screenshot({ path: `${out}/17-eye-badge-tile.png` });
  await tile.dblclick();
  await p.getByTestId('loupe-strip').getByTestId('eyes-closed').waitFor();
  await p.screenshot({ path: `${out}/18-loupe-eye-badge.png` });
  await ctx.close();
});

await check('smoke-restart-to-update', async () => {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const p = await ctx.newPage();
  await p.goto(`${base}?update=ready#/cull`);
  await p.getByTestId('update-restart').waitFor();
  if (!(await p.getByTestId('update-restart').innerText()).includes('0.1.2')) throw new Error('the button does not name the version');
  await p.getByTestId('update-restart').hover();
  await p.waitForTimeout(700);
  await p.screenshot({ path: `${out}/15-update-ready.png` });
  await p.evaluate(() => window.dispatchEvent(new CustomEvent('argus:settings', { detail: 'updates' })));
  await p.getByTestId('settings-update-restart').waitFor();
  await p.screenshot({ path: `${out}/16-settings-updates.png` });
  await ctx.close();
  // No update ready: no button.
  const { p: q, ctx: c2 } = await page('#/cull');
  if (await q.getByTestId('update-restart').count()) throw new Error('Restart to update shows with nothing to install');
  await c2.close();
  // The launch check found a release: one quiet toast while it downloads, no button yet.
  const c3 = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const d = await c3.newPage();
  await d.goto(`${base}?update=downloading#/cull`);
  await d.getByText('Argus 0.1.2 is downloading').waitFor();
  if (await d.getByTestId('update-restart').count()) throw new Error('Restart to update shows before the download is done');
  if (!/Downloading 0\.1\.2/.test(await d.getByTestId('status-update').innerText())) throw new Error('the Status bar does not say the update is downloading');
  await d.screenshot({ path: `${out}/15-update-downloading.png` });
  await c3.close();
});

await check('smoke-settings-nav-only-selected-active', async () => {
  const { p, ctx } = await page('#/cull');
  await p.evaluate(() => window.dispatchEvent(new CustomEvent('argus:settings')));
  await p.getByTestId('settings').waitFor();
  const state = () =>
    p.evaluate(() =>
      [...document.querySelectorAll('.settings-nav-item')]
        .map((b) => ({ id: b.dataset.testid, current: b.getAttribute('aria-current'), bg: getComputedStyle(b).backgroundColor, focused: document.activeElement === b })),
    );
  const transparent = (bg) => bg === 'transparent' || /rgba\(0, 0, 0, 0\)/.test(bg);
  const verify = async (want) => {
    await p.mouse.move(1, 1); // the pointer leaves the nav, so hover can't colour anything
    // The old section's background fades out, which can outlast a fixed pause under load.
    await settled(p, 200, async () => {
      const items = await state();
      if (items.length < 3) throw new Error(`found ${items.length} Settings sections`);
      for (const b of items) {
        const on = b.id === `settings-${want}`;
        if (on !== (b.current === 'page')) throw new Error(`${b.id} aria-current=${b.current} with ${want} open`);
        if (on === transparent(b.bg)) throw new Error(`${b.id} background ${b.bg} with ${want} open`);
      }
    });
  };
  await verify('ai');
  await p.getByTestId('settings-library').click();
  await verify('library');
  await p.getByTestId('settings-keys').click();
  await verify('keys');
  await ctx.close();
});

// Lightroom zoom and pan (ui/zoomPan.ts). Trackpad pinch is a synthetic ctrl+wheel
// (Chromium) and gesture events (WebKit, the Mac app); the Mac thread checks a real one.
await check('smoke-zoom-pan', async () => {
  const { p, ctx } = await page('#/edit/p15');
  const sel = '[data-testid=edit-stage] .stage-fit > .photo';
  const readout = async () => (await p.getByTestId('zoom-readout').textContent()).trim();
  const rect = () => p.locator(sel).evaluate((el) => { const r = el.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; });
  const settle = () => p.waitForTimeout(320);
  const fire = (type, init) =>
    p.locator('[data-testid=edit-stage]').evaluate((el, [type, init]) => {
      const e = type === 'wheel' ? new WheelEvent('wheel', { bubbles: true, cancelable: true, ...init }) : Object.assign(new Event(type, { bubbles: true, cancelable: true }), init);
      el.dispatchEvent(e);
    }, [type, init]);
  const fit = await rect();
  const cx = fit.x + fit.w * 0.3;
  // Mid-height: until the zoomed photo is taller than the stage it stays centred vertically
  // (Lightroom), so an off-centre row would drift by design when Edit's Picks rail narrows the stage.
  const cy = fit.y + fit.h * 0.5;
  // Pinch around a point: the photo spot under the fingers stays put.
  for (let i = 0; i < 10; i++) await fire('wheel', { deltaY: -30, ctrlKey: true, clientX: cx, clientY: cy });
  await settle();
  let r = await rect();
  if (r.w < fit.w * 1.5) throw new Error(`pinch did not zoom (width ${fit.w} -> ${r.w})`);
  const u = (r2) => [(cx - r2.x) / r2.w, (cy - r2.y) / r2.h];
  const [u0, v0] = u(fit);
  const [u1, v1] = u(r);
  if (Math.abs(u0 - u1) > 0.01 || Math.abs(v0 - v1) > 0.01) throw new Error(`pinch drifted: ${u0.toFixed(3)},${v0.toFixed(3)} -> ${u1.toFixed(3)},${v1.toFixed(3)}`);
  if (!/%$/.test(await readout())) throw new Error(`readout says ${await readout()}`);
  // The Navigator starts closed in Edit, opens with a click on its title and stays open.
  const navTitle = p.getByTestId('navigator').locator('.nav-title');
  if ((await navTitle.getAttribute('aria-expanded')) !== 'false') throw new Error('the Navigator starts open');
  await navTitle.click();
  if (!(await p.getByTestId('nav-view').count())) throw new Error('the Navigator shows no visible area');
  await p.reload();
  await p.waitForSelector(sel);
  if ((await p.getByTestId('navigator').locator('.nav-title').getAttribute('aria-expanded')) !== 'true') throw new Error('the Navigator forgot it was open');
  for (let i = 0; i < 10; i++) await fire('wheel', { deltaY: -30, ctrlKey: true, clientX: cx, clientY: cy });
  await settle();
  r = await rect();
  // Two-finger scroll pans.
  const before = await rect();
  await fire('wheel', { deltaX: 60, deltaY: 40, clientX: cx, clientY: cy });
  await settle();
  r = await rect();
  if (Math.abs(before.x - 60 - r.x) > 1 || Math.abs(before.y - 40 - r.y) > 1) throw new Error(`scroll panned ${before.x - r.x},${before.y - r.y}, wanted 60,40`);
  // WebKit's pinch.
  await p.keyboard.press('Space');
  await settle();
  await fire('gesturestart', { scale: 1, clientX: cx, clientY: cy });
  await fire('gesturechange', { scale: 3, clientX: cx, clientY: cy });
  await fire('gestureend', { scale: 3, clientX: cx, clientY: cy });
  await settle();
  r = await rect();
  if (Math.abs(r.w / fit.w - 3) > 0.05) throw new Error(`gesture scale 3 zoomed ${r.w / fit.w}`);
  // A tap of Space toggles Fit and 100% (Z is Pick); ⌘0 fits, ⌘+ steps in.
  await p.keyboard.press('Space');
  await settle();
  if ((await readout()) !== 'Fit') throw new Error(`Space from zoomed left ${await readout()}`);
  await p.keyboard.press('Space');
  await settle();
  if ((await readout()) !== '100%') throw new Error(`Space from Fit went to ${await readout()}`);
  await p.keyboard.press('z');
  await settle();
  if ((await readout()) !== '100%') throw new Error(`Z still zooms (${await readout()})`);
  await p.keyboard.press('ControlOrMeta+0');
  await settle();
  if ((await readout()) !== 'Fit') throw new Error(`⌘0 left ${await readout()}`);
  await p.keyboard.press('ControlOrMeta+Equal');
  await settle();
  if ((await readout()) === 'Fit') throw new Error('⌘+ did not zoom the photo');
  const appZoom = await p.evaluate(() => document.documentElement.style.zoom);
  if (appZoom) throw new Error(`⌘+ zoomed the app (${appZoom}) instead of the photo`);
  await p.keyboard.press('ControlOrMeta+0');
  await settle();
  // Click zooms to 100% at the point, click again fits.
  await p.mouse.click(cx, cy);
  await settle();
  if ((await readout()) !== '100%') throw new Error(`click went to ${await readout()}`);
  // Space-drag is the hand tool.
  r = await rect();
  await p.keyboard.down('Space');
  await p.mouse.move(cx, cy);
  await p.mouse.down();
  await p.mouse.move(cx - 80, cy - 30, { steps: 4 });
  await p.waitForTimeout(100);
  await p.mouse.up();
  await p.keyboard.up('Space');
  await settle();
  const dragged = await rect();
  if (Math.abs(r.x - dragged.x) < 40) throw new Error(`Space-drag moved the photo ${r.x - dragged.x}px`);
  if ((await readout()) !== '100%') throw new Error('Space-drag toggled the zoom');
  await p.waitForTimeout(450);
  await p.mouse.click(cx, cy);
  await settle();
  if ((await readout()) !== 'Fit') throw new Error(`second click left ${await readout()}`);
  // Navigator presets.
  await p.getByTestId('zoom-200').click();
  await settle();
  if ((await readout()) !== '200%') throw new Error(`200% preset shows ${await readout()}`);
  await p.screenshot({ path: `${out}14-edit-zoom-200.png` });
  // The crop box still drags while zoomed, and a click there doesn't toggle the zoom.
  await p.getByRole('tab', { name: 'Crop' }).click();
  await p.getByRole('radio', { name: '4:5' }).click();
  await p.getByTestId('zoom-fit').click();
  await settle();
  await p.keyboard.press('Space');
  await settle();
  const shade = p.locator('.crop-shade');
  const s0 = await shade.boundingBox();
  const vis = await p.getByTestId('edit-stage').boundingBox();
  const sx = Math.max(s0.x, vis.x) + 30;
  const sy = Math.max(s0.y, vis.y) + 30;
  await p.mouse.move(sx, sy);
  await p.mouse.down();
  await p.mouse.move(sx + 60, sy, { steps: 4 });
  await p.mouse.up();
  await settle();
  const s1 = await shade.boundingBox();
  if (Math.abs(s1.x - s0.x - 60) > 3) throw new Error(`crop moved ${s1.x - s0.x}px while zoomed, wanted 60`);
  if ((await readout()) !== '100%') throw new Error(`dragging the crop changed the zoom to ${await readout()}`);
  await ctx.close();
  // The Loupe shares it.
  const l = await page('#/loupe/p15');
  const lr = () => l.p.locator('[data-testid=loupe] .stage-fit > .photo').evaluate((el) => el.getBoundingClientRect().width);
  const w0 = await lr();
  await l.p.locator('[data-testid=loupe]').evaluate((el) => {
    const b = el.getBoundingClientRect();
    for (let i = 0; i < 8; i++) el.dispatchEvent(new WheelEvent('wheel', { bubbles: true, cancelable: true, deltaY: -30, ctrlKey: true, clientX: b.left + b.width / 2, clientY: b.top + b.height / 2 }));
  });
  await l.p.waitForTimeout(320);
  if ((await lr()) < w0 * 1.5) throw new Error('pinch did not zoom the Loupe');
  await l.p.screenshot({ path: `${out}14b-loupe-zoomed.png` });
  await l.p.keyboard.press('ArrowRight');
  await l.p.waitForTimeout(500);
  if ((await lr()) < w0 * 1.5) throw new Error('the zoom did not carry to the next photo');
  await l.ctx.close();
});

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
