// Live smoke test: the prototype against a real Library through `argus serve`.
// Works on a temporary copy of the Library, so the original is never changed.
// Starts the bridge and Vite, opens ?library=live, checks every Photo shows its
// engine preview, flags one with X or P and confirms the Verdict reached the Library
// (and that ⌘Z, ⇧⌘Z and star keys are engine writes too, and View › Zoom and pinch zoom the
// app in the grid and the photo in Loupe),
// then runs the AI cull from the toolbar against a mock model endpoint and checks the AI
// Verdicts and Stacks land, runs Auto all and undoes it from its toast, and exports
// the Picks through the Export dialog and checks the files. Last it adds a Sky Mask and checks the
// engine renders it and the overlay shows the engine's own Mask. Screenshots land in
// out/shots/live-*.png.
//
//   node scripts/live.mjs <library-dir>     (build one with `argus import <folder> --library <dir>`)
//   node scripts/live.mjs <lib> --only zoom,flags   just those steps (or LIVE_ONLY=zoom,flags)
//   ARGUS_BIN=../target/fast/argus          to pick the binary (default shown)
//   PW_BROWSER=webkit                       WebKit instead of Chromium

import { createServer } from 'vite';
import { chromium, webkit } from 'playwright';
import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync } from 'node:fs';
import { createServer as httpServer } from 'node:http';
import { scratchDir } from './scratch.mjs';
import { join } from 'node:path';
// On the charger, whatever the Mac says (see mac-e2e.mjs; 0.1.40, 2026-12-21).
process.env.ARGUS_POWER ??= 'ac';

const source = process.argv[2];
if (!source) {
  console.error('usage: node scripts/live.mjs <library-dir>');
  process.exit(2);
}
// --only flags,zoom runs just those steps (each one navigates for itself), for a fast loop.
const STEPS = ['grid', 'flags', 'rotate', 'zoom', 'cancel', 'cull', 'auto', 'export', 'sliders', 'suggest', 'masks', 'rename', 'remove', 'switch', 'views', 'keywords', 'lensblur', 'deep', 'people', 'search', 'backup', 'merge'];
const onlyArg = process.argv.indexOf('--only');
const only = onlyArg > 0 ? process.argv[onlyArg + 1]?.split(',').filter(Boolean) ?? [] : (process.env.LIVE_ONLY?.split(',').filter(Boolean) ?? []);
const unknown = only.filter((s) => !STEPS.includes(s));
if (unknown.length) {
  console.error(`live: unknown step(s) ${unknown.join(', ')}; steps are ${STEPS.join(', ')}`);
  process.exit(2);
}
// The step running now and its page, for the failure report at the end.
let current = 'setup';
let page = null;
const run = (step) => (!only.length || only.includes(step)) && ((current = step), true);
const bin = process.env.ARGUS_BIN ?? new URL('../../target/fast/argus', import.meta.url).pathname;
const out = new URL('../out/shots/', import.meta.url).pathname;
mkdirSync(out, { recursive: true });

const library = join(scratchDir('live'), 'lib');
cpSync(source, library, { recursive: true });

// A stand-in for the model (Ollama's /api/chat, or the Messages API): picks photo 1,
// stacks 1 and 2, rejects the rest.
let mockCalls = 0;
// When the mock heard each cull request and finished answering it, for a failure dump.
const mockLog = [];
let suggestCalls = 0;
const mock = httpServer((req, res) => {
  let body = '';
  req.on('data', (c) => (body += c));
  req.on('end', () => {
    // Ollama's /api/tags and /api/ps (is it running, which models): the models Argus asks for,
    // loaded. The Queue holds local-model jobs while their model isn't pulled (81f9d25), so a
    // stand-in that lists only 'mock' left Suggestions queued forever.
    if (!body) return res.end(JSON.stringify({ models: ['qwen3.8:27b', 'qwen3-vl:2b-instruct', 'mock'].map((name) => ({ name, size: 1 })) }));
    const req = JSON.parse(body);
    res.setHeader('content-type', 'application/json');
    // Ollama model load (Argus loads before it culls): no messages, nothing to answer.
    if (req.messages.length === 0) return res.end(JSON.stringify({ message: { role: 'assistant', content: '' }, done: true }));
    // Suggestions for one Photo (the background Queue): three takes, one with a crop.
    if (req.format?.required?.includes('suggestions')) {
      suggestCalls++;
      const takes = { suggestions: [
        { title: 'Mock natural', why: 'Lifts the shadows.', set: { exposure: 0.3, shadows: 25 } },
        { title: 'Mock airy', why: 'Brighter, cropped in.', set: { exposure: 0.7, 'crop.w': 0.8, 'crop.h': 0.8, 'crop.x': 0.1, 'crop.y': 0.1 } },
        { title: 'Mock mono', why: 'Black and white.', set: { saturation: -100, contrast: 25 } },
      ] };
      return res.end(JSON.stringify({ message: { content: JSON.stringify(takes) }, done: true }));
    }
    mockCalls++;
    const t0 = Date.now();
    const stamp = (what) => mockLog.push(`${what} +${Date.now() - t0} ms`);
    stamp('cull request');
    res.on('finish', () => stamp('cull reply sent'));
    const ollama = !Array.isArray(req.messages[0].content);
    const n = ollama ? req.messages.filter((m) => m.images).length : req.messages[0].content.filter((b) => b.type === 'image').length;
    const photos = Array.from({ length: n }, (_, i) => ({
      n: i + 1,
      verdict: i === 0 ? 'pick' : 'reject',
      reason: i === 0 ? 'best of 2' : 'weaker frame',
      stack: i < 2 ? 1 : null,
      rank: i < 2 ? i + 1 : null,
    }));
    const text = JSON.stringify({ summary: 'Mock cull.', photos });
    // Ollama culls stream: think, then send each Photo's answer a beat apart, so the
    // cull's progress bar has something to show.
    if (ollama && req.stream) {
      res.setHeader('content-type', 'application/x-ndjson');
      const line = (v) => res.write(JSON.stringify(v) + '\n');
      const pieces = text.split(/(?=\{"n":)/);
      line({ message: { content: '', thinking: 'Looking' }, done: false });
      let i = 0;
      const next = () => {
        if (i < pieces.length) {
          line({ message: { content: pieces[i++] }, done: false });
          return void setTimeout(next, 700);
        }
        line({ message: { content: '' }, done: true });
        res.end();
      };
      return void setTimeout(next, 700);
    }
    res.end(JSON.stringify(ollama ? { message: { content: text }, done: true } : { stop_reason: 'end_turn', content: [{ type: 'text', text }] }));
  });
}).listen(7879, '127.0.0.1');

// The mock model needs no turn at the real one: a private model lock and Foreground markers,
// so a cull Greg's app is running neither stalls this check nor holds its Queue (2026-10-20).
const modelLockDir = scratchDir('model');
const foregroundDir = scratchDir('foreground');
const bridge = spawn(bin, ['serve', '--library', library, '--port', '7878'], {
  stdio: ['ignore', 'inherit', 'inherit'],
  // Full: never throttle (pause) a real Ollama on this machine during a smoke test.
  env: { ...process.env, ARGUS_PROVIDER: 'ollama', ARGUS_CULL_CHECK: 'model', ARGUS_CULL_ASK: 'all', OLLAMA_HOST: '127.0.0.1:7879', ARGUS_COMPUTE: 'full', ARGUS_REFINE_ROUNDS: '1', ARGUS_MODEL_LOCK_DIR: modelLockDir, ARGUS_FOREGROUND_DIR: foregroundDir },
});
// A crash must not leave the engine holding its port for the next run ("Address already in use").
process.on('exit', () => bridge.kill());
const api = (p, init) => fetch(`http://127.0.0.1:7878${p}`, init).then((r) => r.json());
for (let i = 0; ; i++) {
  try {
    await api('/api/list_shoots');
    break;
  } catch (e) {
    if (i > 50) throw e;
    await new Promise((r) => setTimeout(r, 100));
  }
}

const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 5198, strictPort: true }, logLevel: 'error' });
await server.listen();
// PW_BROWSER=webkit drives WebKit, the engine behind the Mac app's webview.
const browser = await (process.env.PW_BROWSER === 'webkit' ? webkit.launch() : chromium.launch(process.env.PW_CHROMIUM ? { executablePath: process.env.PW_CHROMIUM } : {}));
const failures = [];
const check = (ok, msg) => {
  if (ok) return console.log(`ok   ${msg}`);
  failures.push(msg);
  console.log(`FAIL ${msg}`);
  // What the screen showed, kept beside the thrown-step dump (live-fail-<step>-<n>.png).
  void page?.screenshot({ path: `${out}live-fail-${current}-${failures.length}.png` }).catch(() => {});
};

try {
  const shoots = await api('/api/list_shoots');
  const shoot = shoots[shoots.length - 1];
  // A Library imported in the app has a cull queued, which the bridge's Queue worker runs at
  // start. It writes Verdicts and stars, so it must land before the steps read what "before"
  // was: under ui-gate's load it landed inside the flags step (Undo then put back the cull's
  // stars, not the ones read earlier) and beside the cancel step's own cull (2026-11-30).
  const waitForCull = async () => {
    // Tagging can stay queued until the Mac is idle. Only a cull or check
    // can change the Verdicts and stars these assertions read.
    for (const t0 = Date.now(); Date.now() - t0 < 120_000; ) {
      const active = await Promise.all(['queued', 'running'].map((status) =>
        api('/api/list_jobs', { method: 'POST', body: JSON.stringify({ status, limit: 200 }) })));
      if (!active.flat().some((j) => ['cull_shoot', 'check_shoot', 'rate_shoot'].includes(j.kind))) return;
      await new Promise((r) => setTimeout(r, 250));
    }
    throw new Error('Background cull still pending after two minutes. Verdicts may change during Undo.');
  };
  await waitForCull();
  const photos = await api(`/api/photos?shoot_id=${shoot.id}`);
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const p = await ctx.newPage();
  page = p;
  // Loading the dev build can take over 30 s when the ui-gate runs every check side by side; that is load, not a stall.
  p.setDefaultNavigationTimeout(90_000);
  // WebKit rejects a fetch that a navigation (p.goto) cancels with "… due to access control checks"
  // or "Load failed": the screen was being left, not broken, so only other page errors fail the run.
  const aborted = /due to access control checks|^TypeError: Load failed$/;
  p.on('pageerror', (e) => aborted.test(e.message) || failures.push(`page error: ${e.message}`));
  // A failed wait: a screenshot, the cull row's text and the engine's tasks and jobs, then stop.
  const dump = async (step, why) => {
    await p.screenshot({ path: `${out}live-fail-${step}.png` }).catch(() => {});
    const row = await p.getByTestId('cull-progress').innerText({ timeout: 1000 }).catch(() => 'not on screen');
    const tasks = JSON.stringify((await api('/api/progress')).tasks ?? []);
    const jobs = JSON.stringify(((await api('/api/list_jobs', { method: 'POST', body: JSON.stringify({ limit: 20 }) })) ?? []).filter((j) => j.status === 'running' || j.status === 'queued').map((j) => [j.kind, j.status]));
    throw new Error(`${step}: ${why}. Row: ${row}. Tasks: ${tasks}. Jobs: ${jobs}. Shot: out/shots/live-fail-${step}.png`);
  };
  const state = async (id) => (await api(`/api/photos?shoot_id=${shoot.id}`)).find((x) => x.id === id);
  // The page says when it's idle (data/live.ts: no write queued, no engine call in flight);
  // up to 10 s, then the check runs anyway and reports what it reads.
  const idle = async () => {
    for (const t0 = Date.now(); !(await p.evaluate(() => window.__argusIdle?.() ?? true).catch(() => true)) && Date.now() - t0 < 10000; ) await p.waitForTimeout(100);
  };
  // After a key or click: the pause a person would take, then keep asking until `ok` holds or
  // 10 s pass, instead of reading once after a fixed pause (those lost races under ui-gate's
  // load, 2026-11-02). The check that follows reads again and reports what it found.
  const settle = async (ms, ok) => {
    await p.waitForTimeout(ms);
    await idle();
    for (const t0 = Date.now(); !(await ok().catch(() => false)) && Date.now() - t0 < 10000; ) await p.waitForTimeout(150);
  };
  // A screen read right after an action: ask again for up to `ms` until it holds, so a close
  // animation or a redraw still in flight isn't read as the end state (Mac release runs,
  // 2026-11-30: three one-shot reads lost races in a row). The check reads what it ends on.
  const soon = async (f, ms = 3000) => {
    let v;
    for (const t0 = Date.now(); !(v = await f().catch(() => false)) && Date.now() - t0 < ms; ) await p.waitForTimeout(100);
    return v;
  };
  const recipeOf = async (id) => (await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: id }) }))?.recipe?.global ?? {};
  const target = photos[photos.length - 1].id;
  const gotoGrid = async () => {
    const url = 'http://localhost:5198/?library=live#/cull';
    // The app can start its own navigation to the same hash route while goto waits for "load"
    // (2026-11-29, under load ~30: "interrupted by another navigation" to this very URL). That
    // lands where we asked, so accept it and wait for the grid; any other error still throws.
    await p.goto(url).catch((e) => {
      if (!String(e?.message).includes(`interrupted by another navigation to "${url}"`)) throw e;
    });
    await p.waitForURL(url, { timeout: 30000 });
    await p.waitForSelector('.tile', { state: 'visible', timeout: 30000 });
  };
  const gotoEdit = async () => {
    await p.goto(`http://localhost:5198/?library=live#/edit/${target}`);
    await p.waitForSelector('.stage .photo img');
    await p.waitForTimeout(1000);
  };

  if (run('grid')) {
    await p.goto('http://localhost:5198/?library=live#/cull');
    await p.waitForSelector('.tile');
    await p.waitForTimeout(800);
    await p.screenshot({ path: `${out}live-cull.png` });

    const tiles = await p.locator('.tile').count();
    check(tiles === Math.min(photos.length, tiles) && tiles > 0, `grid shows Photos from "${shoot.name}" (${tiles} tiles, ${photos.length} in Library)`);
    const srcs = await p.locator('.tile img').evaluateAll((imgs) => imgs.map((i) => [i.getAttribute('src'), i.naturalWidth]));
    check(srcs.length > 0 && srcs.every(([s, w]) => s.startsWith('/previews/') && w > 0), 'tiles load engine preview JPEGs');
  }

  if (run('flags')) {
    await gotoGrid();
    await waitForCull();
    // Re-read: the Queue worker may have culled since `photos` was read (an app-imported
    // Library has a cull queued), and ⌘Z must put back what was there just before the key.
    const first = (await api(`/api/photos?shoot_id=${shoot.id}`)).find((x) => x.id === photos[0].id);
    const want = first.verdict === 'pick' ? 'reject' : 'pick';
    await p.locator(`[data-testid="tile-${first.id}"]`).click();
    await p.keyboard.press(want === 'pick' ? 'p' : 'x');
    await settle(500, async () => { const after = (await api(`/api/photos?shoot_id=${shoot.id}`)).find((x) => x.id === first.id); return after.verdict === want && after.verdict_by === 'person'; });
    const after = (await api(`/api/photos?shoot_id=${shoot.id}`)).find((x) => x.id === first.id);
    check(after.verdict === want && after.verdict_by === 'person', `pressing ${want === 'pick' ? 'P' : 'X'} wrote ${want} to the Library (got ${after.verdict} by ${after.verdict_by})`);
    await p.screenshot({ path: `${out}live-flagged.png` });

    // The Library is the only source of truth: ⌘Z is the engine's undo_batch, ⇧⌘Z undoes the Undo.
    await p.keyboard.press('ControlOrMeta+z');
    await settle(500, async () => { const unflagged = await state(first.id); return unflagged.verdict === first.verdict && unflagged.verdict_by === first.verdict_by; });
    const unflagged = await state(first.id);
    check(unflagged.verdict === first.verdict && unflagged.verdict_by === first.verdict_by, `⌘Z undid the flag in the Library (got ${unflagged.verdict} by ${unflagged.verdict_by})`);
    await p.keyboard.press('ControlOrMeta+Shift+z');
    await settle(500, async () => { const redone = await state(first.id); return redone.verdict === want && redone.verdict_by === 'person'; });
    const redone = await state(first.id);
    check(redone.verdict === want && redone.verdict_by === 'person', `⇧⌘Z redid it (got ${redone.verdict} by ${redone.verdict_by})`);
    await p.locator(`[data-testid="tile-${first.id}"]`).click(); // P moved on to the next Photo
    await p.keyboard.press('3');
    await settle(500, async () => { const starred = await state(first.id); return starred.stars === 3 && starred.stars_by === 'person'; });
    const starred = await state(first.id);
    check(starred.stars === 3 && starred.stars_by === 'person', `pressing 3 wrote three stars to the Library (got ${starred.stars} by ${starred.stars_by})`);
    // Edit › Undo in the app's menu bar takes the same path as ⌘Z (src/ui/editMenu.ts).
    await p.evaluate(() => window.dispatchEvent(new CustomEvent('argus:edit-menu', { detail: 'undo' })));
    await settle(500, async () => (await state(first.id)).stars === first.stars);
    const undone = await state(first.id);
    const focus = await p.evaluate(() => { const el = document.activeElement; return el ? `${el.tagName.toLowerCase()}${el.getAttribute('data-testid') ? `[${el.getAttribute('data-testid')}]` : ''}` : 'none'; });
    check(undone.stars === first.stars, `Edit › Undo put the stars back (got ${undone.stars} stars, ${undone.verdict}, focus on ${focus})`);
    const shown = await p.locator(`[data-testid="tile-${first.id}"]`).getAttribute('data-verdict');
    check(shown === want, `the tile shows what the Library has (${shown})`);
    // A ⌘ or Ctrl pressed on its own after ⌘Z flags nothing. The hotkey library keeps Z
    // "held" after ⌘Z (macOS sends no keyup for a key pressed with ⌘), and a bare modifier
    // then fired the Z (Pick) hotkey with no Verdict: an error and a Photo set to Unflagged
    // (2026-11-30, found as "⌘Z after Remove lost the Photo's flag").
    const verdicts = async () => JSON.stringify((await api(`/api/photos?shoot_id=${shoot.id}`)).map((x) => [x.id, x.verdict]));
    const before = await verdicts();
    const errors = failures.length;
    await p.keyboard.press('ControlOrMeta');
    await p.keyboard.press('Shift');
    await p.waitForTimeout(800);
    check((await verdicts()) === before && failures.length === errors, 'a bare ⌘ or Shift after ⌘Z flags nothing');
  }

  if (run('rotate')) {
    // Rotate Left / Right (src/ui/rotate.ts): ⌘] turns the grid's selection as one Undo, the
    // tiles show the turned render, Photo › Rotate Left in the app menu takes the same path,
    // and Edit's Crop shows the turned frame.
    await gotoGrid();
    const [a, b] = photos;
    const turns = async (id) => (await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: id }) }))?.recipe?.crop?.turns ?? 0;
    const tileShape = (id) => p.locator(`[data-testid="tile-${id}"] img`).first().evaluate((i) => (i.naturalWidth > i.naturalHeight ? 'landscape' : 'portrait'));
    const was = await tileShape(a.id);
    await p.locator(`[data-testid="tile-${a.id}"]`).click();
    await p.locator(`[data-testid="tile-${b.id}"]`).click({ modifiers: ['Shift'] });
    await p.keyboard.press('ControlOrMeta+BracketRight');
    await settle(500, async () => (await turns(a.id)) === 1 && (await turns(b.id)) === 1);
    check((await turns(a.id)) === 1 && (await turns(b.id)) === 1, `⌘] rotated both selected Photos right (turns ${await turns(a.id)}, ${await turns(b.id)})`);
    const turned = was === 'landscape' ? 'portrait' : 'landscape';
    await settle(500, async () => (await tileShape(a.id)) === turned);
    check((await tileShape(a.id)) === turned, `the tile shows the turned Photo (${await tileShape(a.id)}, was ${was})`);
    await p.screenshot({ path: `${out}live-rotated.png` });
    await p.keyboard.press('ControlOrMeta+z');
    await settle(500, async () => (await turns(a.id)) === 0 && (await turns(b.id)) === 0);
    check((await turns(a.id)) === 0 && (await turns(b.id)) === 0, '⌘Z put both back upright in one step');
    await p.locator(`[data-testid="tile-${a.id}"]`).click();
    await p.evaluate(() => window.dispatchEvent(new CustomEvent('argus:edit-menu', { detail: 'rotate-left' })));
    await settle(500, async () => (await turns(a.id)) === 3);
    check((await turns(a.id)) === 3 && (await turns(b.id)) === 0, `Photo › Rotate Left turned just that Photo (turns ${await turns(a.id)}, ${await turns(b.id)})`);
    await p.goto(`http://localhost:5198/?library=live#/edit/${a.id}`);
    await p.waitForSelector('.stage .photo img');
    await p.keyboard.press('c');
    await p.waitForSelector('[data-testid="crop-panel"]');
    await settle(800, async () => (await p.locator('.stage .photo img').first().evaluate((i) => (i.naturalWidth > i.naturalHeight ? 'landscape' : 'portrait'))) === turned);
    const cropShape = await p.locator('.stage .photo img').first().evaluate((i) => (i.naturalWidth > i.naturalHeight ? 'landscape' : 'portrait'));
    check(cropShape === turned, `Crop shows the turned frame (${cropShape})`);
    await p.screenshot({ path: `${out}live-rotated-crop.png` });
    await p.locator('[data-testid="crop-rotate-right"]').click();
    await settle(500, async () => (await turns(a.id)) === 0);
    check((await turns(a.id)) === 0, `Crop's Rotate right turned it back upright (turns ${await turns(a.id)})`);
    await p.keyboard.press('Escape');
  }

  if (run('zoom')) {
    await gotoGrid();
    // View › Zoom and pinch, which used to need Greg's eyes on the Mac (src/ui/zoom.ts, zoomPan.ts).
    // The menu sends the same event the app's Tauri menu does; pinch is ctrl+wheel in Chromium
    // and gesture events in WebKit, both dispatched straight at the stage.
    const zoomMenu = (step) => p.evaluate((s) => window.dispatchEvent(new CustomEvent('argus:zoom', { detail: s })), step);
    const pageZoom = () => p.evaluate(() => document.documentElement.style.zoom || '1');
    await zoomMenu('in');
    check((await pageZoom()) === '1.1', `View › Zoom In in the grid zooms the app (${await pageZoom()})`);
    await zoomMenu('reset');
    check((await pageZoom()) === '1', `View › Actual Size puts it back (${await pageZoom()})`);
    await p.locator(`[data-testid="tile-${photos[0].id}"]`).click();
    await p.keyboard.press('e');
    await p.waitForSelector('[data-testid="loupe"] img');
    await p.waitForTimeout(400);
    const photoZoom = () => p.evaluate(() => Number([...document.querySelectorAll('[data-testid="loupe"] *')].find((n) => n.style?.getPropertyValue('--zoom'))?.style.getPropertyValue('--zoom') ?? 1));
    await zoomMenu('in');
    await settle(300, async () => (await photoZoom()) > 1 && (await pageZoom()) === '1');
    check((await photoZoom()) > 1 && (await pageZoom()) === '1', `View › Zoom In in Loupe zooms the photo, not the app (photo ${await photoZoom()}, app ${await pageZoom()})`);
    await zoomMenu('reset');
    await settle(300, async () => (await photoZoom()) === 1);
    check((await photoZoom()) === 1, `View › Actual Size fits the photo again (${await photoZoom()})`);
    await p.evaluate(() => {
      const st = document.querySelector('[data-testid="loupe"]');
      const r = st.getBoundingClientRect();
      st.dispatchEvent(new WheelEvent('wheel', { ctrlKey: true, deltaY: -60, clientX: r.x + r.width / 2, clientY: r.y + r.height / 2, bubbles: true, cancelable: true }));
    });
    await settle(300, async () => { const pinched = await photoZoom(); return pinched > 1; });
    const pinched = await photoZoom();
    check(pinched > 1, `a trackpad pinch (ctrl+wheel) zooms the photo (${pinched})`);
    await zoomMenu('reset');
    await p.evaluate(() => {
      const st = document.querySelector('[data-testid="loupe"]');
      const r = st.getBoundingClientRect();
      const g = (type, scale) => Object.assign(new Event(type, { bubbles: true, cancelable: true }), { scale, clientX: r.x + r.width / 2, clientY: r.y + r.height / 2 });
      st.dispatchEvent(g('gesturestart', 1));
      st.dispatchEvent(g('gesturechange', 2));
      st.dispatchEvent(g('gestureend', 2));
    });
    await settle(300, async () => (await photoZoom()) >= 1.9);
    check((await photoZoom()) >= 1.9, `a WebKit pinch gesture zooms the photo (${await photoZoom()})`);
    await p.screenshot({ path: `${out}live-loupe-zoomed.png` });
    await zoomMenu('reset');
  }

  if (run('cancel')) {
    await gotoGrid();
    // Cancel in the cull's progress row stops it mid-reply, and the cull changes nothing.
    const before = JSON.stringify((await api(`/api/photos?shoot_id=${shoot.id}`)).map((x) => [x.verdict, x.verdict_by, x.stars, x.stack]));
    await p.getByTestId('ai-cull').click();
    // Mid-reply means the engine has heard back about at least one Photo. Wait on its own state,
    // not a fixed 10 s for the row's text: on 2026-11-30 the Mac's release run (a release build
    // beside it, 32 min against 1:25) sat 10 s after "cull: 3 Photos in 1 request(s)" with
    // nothing to show for it. A failure now says how far the engine and the mock got.
    const midReply = async () => ((await api('/api/progress')).tasks ?? []).find((t) => t.kind === 'cull' && t.done >= 1);
    let heard;
    for (const t0 = Date.now(); !heard && Date.now() - t0 < 60_000; await new Promise((r) => setTimeout(r, 200))) heard = await midReply();
    if (!heard) await dump('cancel', `the AI cull never got past its first Photo (mock: ${mockLog.slice(-4).join('; ') || 'no request'})`);
    await p.getByTestId('cull-progress').getByText(/[1-9]\d* of \d+/).waitFor({ timeout: 10000 }).catch(() => dump('cancel', 'the engine heard back but the progress row shows no "N of M"'));
    await p.screenshot({ path: `${out}live-cull-cancel.png` });
    await p.getByTestId('cull-progress-cancel').click();
    await p.getByText('Cull stopped').waitFor({ timeout: 5000 });
    await p.screenshot({ path: `${out}live-cull-stopped.png` });
    const after = JSON.stringify((await api(`/api/photos?shoot_id=${shoot.id}`)).map((x) => [x.verdict, x.verdict_by, x.stars, x.stack]));
    check(after === before, 'Cancel stopped the AI cull within a moment and changed nothing');
    const tasks = (await api('/api/progress')).tasks ?? [];
    check(!tasks.some((t) => t.kind === 'cull'), 'the cull task is gone once stopped');
  }

  if (run('cull')) {
    await gotoGrid();
    // AI cull from the toolbar button, against the mock endpoint. Clear person flags first,
    // since the cull never overrides them.
    await api('/api/flag', { method: 'POST', body: JSON.stringify({ ids: photos.map((x) => x.id), verdict: 'unflagged', author: 'ai' }) });
    await p.reload();
    await p.waitForSelector('.tile');
    // Count from here: a Library imported in the app has its own cull and Suggestions
    // queued, which the bridge's Queue worker runs at start.
    const callsBefore = mockCalls;
    await p.getByTestId('ai-cull').click();
    // The bar moves as the model's answer streams in, Photo by Photo, with an ETA.
    const bar = p.getByTestId('cull-progress');
    await bar.getByText(/[1-9]\d* of \d+/).waitFor({ timeout: 10000 });
    await p.screenshot({ path: `${out}live-cull-progress.png` });
    check(/Culling/.test(await bar.innerText()), 'the cull bar says what the model is doing');
    // A cull started from the toolbar shows as a foreground task (status-task), not Queue work.
    const work = (await p.locator('[data-testid="status-task"], [data-testid="queue-progress"]').allInnerTexts()).join(' ');
    check(/AI cull/.test(work), 'Background work in the Status bar shows the running cull');
    await p.locator('.status-bar').screenshot({ path: `${out}live-cull-sidebar.png` }).catch(() => {});
    // The result toast says what changed, with Undo.
    await p.getByText(/Culled the Shoot in \d+ s/).waitFor({ timeout: 15000 });
    await p.screenshot({ path: `${out}live-culled.png` });
    const culled = await api(`/api/photos?shoot_id=${shoot.id}`);
    check(mockCalls - callsBefore === 1, 'the cull sent one Shoot-wide request to the model (Ollama by default)');
    check(culled[0].verdict === 'unflagged' && culled[0].verdict_by === 'ai' && culled[0].reason === 'best of 2', 'AI Verdicts and reasons reached the Library, and the cautious cull left picking to the person');
    check(photos.length < 2 || (culled[0].stack != null && culled[0].stack === culled[1].stack), 'the burst was stacked');
    await p.waitForTimeout(3000); // the panel reloads from the Library
    await p.waitForSelector('.tile');
    await p.screenshot({ path: `${out}live-after-cull.png` });

    // Stacks view (N): Enter keeps the AI's best frame of the burst as your Pick, the rest
    // stay as they were (Unflagged or the AI's Reject), and ⌘Z undoes it in the Library.
    if (photos.length >= 2) {
      await p.keyboard.press('n');
      await p.waitForSelector('.burst-cell');
      await p.waitForTimeout(600);
      await p.screenshot({ path: `${out}live-bursts.png` });
      const stack = culled.filter((x) => x.stack === culled[0].stack).sort((a, b) => a.stack_rank - b.stack_rank);
      await p.keyboard.press('Enter');
      await settle(600, async () => { const kept = (await api(`/api/photos?shoot_id=${shoot.id}`)).filter((x) => stack.some((y) => y.id === x.id)); const best = kept.find((x) => x.id === stack[0].id); return best.verdict === 'pick' && best.verdict_by === 'person' && kept.filter((x) => x.verdict === 'pick').length === 1; });
      const kept = (await api(`/api/photos?shoot_id=${shoot.id}`)).filter((x) => stack.some((y) => y.id === x.id));
      const best = kept.find((x) => x.id === stack[0].id);
      check(best.verdict === 'pick' && best.verdict_by === 'person' && kept.filter((x) => x.verdict === 'pick').length === 1, `Enter in the Stacks view kept the best frame of the burst (got ${kept.map((x) => `${x.verdict}/${x.verdict_by}`)})`);
      await p.keyboard.press('ControlOrMeta+z');
      await settle(500, async () => (await state(stack[0].id)).verdict_by === 'ai');
      check((await state(stack[0].id)).verdict_by === 'ai', '⌘Z undid keeping it');
      await p.keyboard.press('Escape');
      await p.waitForSelector('.tile');
    }
  }

  if (run('auto')) {
    await gotoGrid();
    // Auto all: a progress row in a toast while the engine measures each Photo, the same
    // in Background work, then the result with Undo (Greg, 2026-10-21).
    const before = await Promise.all(photos.map((x) => recipeOf(x.id)));
    await p.getByTestId('auto-all').click();
    // Auto all opens the Apply popover with each Photo measured; Apply runs it.
    await p.getByTestId('apply-edit-go').waitFor({ timeout: 10000 });
    await p.getByTestId('apply-edit-reading').waitFor({ state: 'detached', timeout: 120000 }).catch(() => {});
    // Auto all skips Rejects, and Photos edited by hand start left out (36f08fb): only the ticked tiles change.
    const ticked = (await p.getByTestId('apply-edit-tile').evaluateAll((els) => els.filter((e) => e.getAttribute('aria-pressed') !== 'false').map((e) => e.getAttribute('aria-label') ?? ''))).map((l) => l.split(',')[0]);
    await p.getByTestId('apply-edit-go').click();
    // The result is a Sonner toast (Sonner also keeps a hidden copy for screen readers).
    const autoDone = p.locator('[data-sonner-toast]', { hasText: /Auto applied to \d+ Photos?/ });
    const row = p.getByTestId('auto-progress');
    // The row can come and go between the wait and the read on a slow box (Mac thread,
    // 2026-11-02: innerText timed out): read it once, short, and accept a run that already ended.
    // A fast run ends before the row draws: wait for whichever comes first, not the row alone,
    // or the result toast can time out while this waits.
    await Promise.race([row.waitFor({ timeout: 10000 }), autoDone.waitFor({ timeout: 10000 })]).catch(() => {});
    const rowText = await row.innerText({ timeout: 2000 }).catch(() => '');
    const endedFirst = !rowText && (await autoDone.isVisible());
    check(/Auto on \d+ Photos?/.test(rowText) || endedFirst, `Auto all shows a progress row (${rowText ? 'row read' : endedFirst ? 'finished before it could be read' : 'none'})`);
    // Only while it still runs: once Auto is done this wait burned its whole 10 s, and on a
    // slow box the result toast (12 s) closed before its Undo was clicked (2026-12-05).
    await Promise.race([row.getByText(/\d+ of \d+/).waitFor({ timeout: 10000 }), autoDone.waitFor({ timeout: 10000 })]).catch(() => {});
    await p.screenshot({ path: `${out}live-auto-progress.png` });
    // A fast machine can finish 3 Photos before the sidebar is read: poll, and only let
    // that pass when Auto was already done.
    let side = '';
    let finished = false;
    for (let i = 0; i < 50; i++) {
      side = (await p.locator('[data-testid="status-task"], [data-testid="queue-progress"]').allInnerTexts()).join(' ');
      if (/Auto/.test(side)) break;
      finished = await autoDone.isVisible();
      if (finished) break;
      await p.waitForTimeout(100);
    }
    await p.locator('.status-bar').screenshot({ path: `${out}live-auto-sidebar.png` }).catch(() => {});
    check(/Auto/.test(side) || finished, `Background work shows Auto while it runs (got "${side.replace(/\n/g, ' | ')}"${finished ? ', Auto already done' : ''})`);
    await autoDone.waitFor({ timeout: 120000 });
    await p.screenshot({ path: `${out}live-auto-done.png` });
    const after = await Promise.all(photos.map((x) => recipeOf(x.id)));
    const isIn = (i) => ticked.includes(photos[i].file_name);
    const wrong = photos.filter((x, i) => (JSON.stringify(after[i]) !== JSON.stringify(before[i])) !== isIn(i)).map((x) => x.file_name);
    check(ticked.length > 0 && !wrong.length, `Auto all changed every ticked Photo and nothing else (ticked: ${ticked.join(', ')}; wrong: ${wrong.join(', ') || 'none'})`);
    // Click it where it is: Sonner moves and re-renders its stack (hover expands it, a progress
    // toast leaves), so on a starved Mac a pointer click waited 30 s for it to hold still
    // (2026-11-30). The click is the same; only the wait for a steady pointer target goes.
    await p.locator('[data-sonner-toast]', { hasText: /Auto applied/ }).getByRole('button', { name: 'Undo' }).dispatchEvent('click');
    await settle(1500, async () => { const undone = await Promise.all(photos.map((x) => recipeOf(x.id))); return undone.every((g, i) => JSON.stringify(g) === JSON.stringify(before[i])); });
    const undone = await Promise.all(photos.map((x) => recipeOf(x.id)));
    check(undone.every((g, i) => JSON.stringify(g) === JSON.stringify(before[i])), 'Undo in the toast put every Recipe back');
  }

  if (run('export')) {
    await gotoGrid();
    // Export the Picks to a folder chosen in the dialog (a prompt in a browser), with an
    // XMP-free JPEG preset, and check the files land named by Shoot.
    const exportDir = scratchDir('export');
    // The AI never picks (cautious cull), so the person picks the best frame for the rest.
    await api('/api/flag', { method: 'POST', body: JSON.stringify({ ids: [photos[0].id], verdict: 'pick', author: 'person' }) });
    await p.reload();
    await p.waitForSelector('.tile');
    const picks = (await api(`/api/photos?shoot_id=${shoot.id}`)).filter((x) => x.verdict === 'pick').length;
    await p.keyboard.press('ControlOrMeta+e');
    p.once('dialog', (d) => d.accept(exportDir));
    await p.getByRole('button', { name: 'Choose…' }).click();
    await p.getByRole('button', { name: /^Web/ }).click();
    await p.getByTestId('export-start').click();
    // The result toast lives 10 s. Read it in the page in the same moment it is found: on a busy
    // Mac the wait for its text returned late and the next read found it gone (0.1.40, 2026-12-21).
    const saved = `${picks} ${picks === 1 ? 'file' : 'files'} saved`;
    const { destination, fits } = await (await p.waitForFunction((want) => {
      for (const el of document.querySelectorAll('[data-sonner-toast]')) {
        const status = el.querySelector('[data-testid="export-status"]');
        if (!status || !el.textContent?.includes(want)) continue;
        const box = el.getBoundingClientRect();
        const finder = el.querySelector('[data-button]')?.getBoundingClientRect();
        return { destination: status.querySelector('[title]')?.getAttribute('title'),
          fits: !!finder && finder.right <= box.right && finder.left >= box.left };
      }
      return null;
    }, saved, { timeout: 60000, polling: 100 })).jsonValue();
    check(fits, 'Show in Finder fits inside the result');
    await p.waitForTimeout(300); // let the bar finish its transition
    await p.screenshot({ path: `${out}live-exported.png` });
    const shootDir = readdirSync(exportDir);
    const files = shootDir.length === 1 ? readdirSync(join(exportDir, shootDir[0])) : [];
    check(shootDir.length === 1 && destination === join(exportDir, shootDir[0]), 'the Export result points at the folder on disk');
    check(files.length === picks && files.every((f) => f.endsWith('.jpg') && !f.includes(' ') && f.startsWith(shootDir[0] + '_')), `Export wrote ${picks} Picks into a Shoot folder (${shootDir.join(', ')}: ${files.join(', ')})`);
    await p.keyboard.press('Escape');
  }

  if (run('sliders')) {
    await gotoEdit();
    // A slider drag is one engine batch: ⌘Z is undo_batch on it, ⇧⌘Z undoes the Undo.
    const exposure = async () => (await recipeOf(target)).exposure ?? 0;
    await p.getByRole('tab', { name: 'Edit', exact: true }).click(); // History is open
    const thumb = p.getByRole('slider', { name: 'Exposure', exact: true });
    const versionCount = async () => (await api('/api/list_versions', { method: 'POST', body: JSON.stringify({ photo_id: target }) })).length;
    // Wait for what the check is about, not a fixed time: a busy box (ui-gate runs five checks
    // side by side) took longer than the old fixed sleeps and failed these checks at random.
    const until = async (ok, ms = 10000) => {
      for (let t = 0; t < ms; t += 200) {
        if (await ok()) return true;
        await p.waitForTimeout(200);
      }
      return false;
    };
    const nudge = async (n) => {
      const had = await versionCount();
      await thumb.focus();
      for (let i = 0; i < n; i++) await p.keyboard.press('ArrowRight');
      await p.waitForTimeout(1700); // the drag rests, then saves
      await until(async () => (await versionCount()) > had);
    };
    const versionsBefore = await versionCount();
    await nudge(4);
    const dragged = await exposure();
    await nudge(2);
    const second = await exposure();
    const drags = (await api('/api/list_versions', { method: 'POST', body: JSON.stringify({ photo_id: target }) })).slice(versionsBefore);
    check(dragged > 0 && second > dragged && drags.length === 2 && drags.every((v) => v.author === 'person' && /^Exposure /.test(v.label ?? '')), `two Exposure drags saved as two Versions (${drags.map((v) => v.label).join(', ')})`);
    await p.locator('.stage').click();
    await p.keyboard.press('ControlOrMeta+z');
    await until(async () => (await exposure()) === dragged);
    check((await exposure()) === dragged, `⌘Z undid the last drag in the Library (exposure ${await exposure()}, want ${dragged})`);
    await p.keyboard.press('ControlOrMeta+z');
    await until(async () => (await exposure()) === 0);
    check((await exposure()) === 0, `⌘Z again undid the first drag (exposure ${await exposure()})`);
    await p.keyboard.press('ControlOrMeta+Shift+z');
    await until(async () => (await exposure()) === dragged);
    const redid = (await exposure()) === dragged;
    // If not: what the app said (an Undo or save error shows as a toast) and the Versions since.
    const why = redid ? '' : `; toasts ${JSON.stringify(await p.locator('[data-sonner-toast]').allInnerTexts().catch(() => []))}, Versions ${(await api('/api/list_versions', { method: 'POST', body: JSON.stringify({ photo_id: target }) })).slice(versionsBefore).map((v) => `${v.author}:${v.label}`).join(' | ')}, focus ${await p.evaluate(() => document.activeElement?.className || document.activeElement?.tagName)}`;
    check(redid, `⇧⌘Z redid it (exposure ${await exposure()}${why})`);
    const exposureSlider = p.locator('.slider').filter({ has: p.locator('.slider-label', { hasText: /^Exposure$/ }) });
    await until(async () => !!(await exposureSlider.textContent())?.includes(dragged.toFixed(2)));
    const label = await exposureSlider.textContent();
    check(label?.includes(dragged.toFixed(2)), `the slider shows what the Library has (${label})`);
  }

  if (run('suggest')) {
    await gotoEdit();
    // Suggestions: R queues new takes, the bridge's Queue worker builds them with no model
    // (ADR 0019: Auto, the Edit head and each character's look), and the takes show up first
    // in the Edit panel; accepting one saves it as a Version.
    await p.locator('.stage').click();
    const suggestBefore = suggestCalls;
    const recipeBefore = JSON.stringify((await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) }))?.recipe);
    await p.keyboard.press('r');
    await p.locator('.take-name', { hasText: 'Punchy' }).waitFor({ timeout: 90000 }); // the Queue runs the takes behind other work; 30 s ran out under heavy load (2026-11-02)
    check(suggestCalls === suggestBefore, `Suggestions asked no model (${suggestCalls - suggestBefore} calls)`);
    // Hovering a take previews it on the photo; leaving puts your edit back (Greg, 2026-11-01).
    await p.getByTestId('take').filter({ hasText: 'Punchy' }).hover();
    await p.getByTestId('previewing').getByText(/Punchy/).waitFor({ timeout: 5000 });
    await p.locator('.stage').hover();
    await p.getByTestId('previewing').waitFor({ state: 'detached', timeout: 5000 });
    check(true, 'hovering a take previews it, leaving puts your edit back');
    await p.keyboard.press('Tab');
    await p.keyboard.press('Tab');
    await p.getByTestId('previewing').getByText(/Punchy/).waitFor({ timeout: 5000 });
    await p.waitForTimeout(800); // the take's render
    await p.screenshot({ path: `${out}live-suggestions.png` });
    const history0 = (await api('/api/list_versions', { method: 'POST', body: JSON.stringify({ photo_id: target }) })).length;
    await p.keyboard.press('Enter');
    await settle(1200, async () => (await api('/api/list_versions', { method: 'POST', body: JSON.stringify({ photo_id: target }) })).length > history0);
    const accepted = await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) });
    check(JSON.stringify(accepted?.recipe) !== recipeBefore, `accepting a take saved its edit (${JSON.stringify(accepted?.recipe?.global)})`);
    const history = await api('/api/list_versions', { method: 'POST', body: JSON.stringify({ photo_id: target }) });
    check(history.at(-1)?.label === 'Suggestion: Punchy', `the take is a Version of its own (${history.at(-1)?.label})`);
    // Accepting is one step of the shared Undo (store/library.tsx): ⌘Z puts the edit back
    // (a Photo never edited before reads back as an empty Recipe).
    const sliders = async () => JSON.stringify((await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) }))?.recipe?.global ?? {});
    const slidersBefore = JSON.stringify(JSON.parse(recipeBefore ?? '{}')?.global ?? {});
    await p.keyboard.press('ControlOrMeta+z');
    await settle(1200, async () => (await sliders()) === slidersBefore);
    const undone = await sliders();
    if (undone !== slidersBefore) {
      const historyNow = await post('/api/list_versions', { photo_id: target });
      console.error('Suggestion Undo', historyNow.slice(-4).map((v) => [v.version, v.batch_id, v.label]), await p.evaluate(() => ({ focus: document.activeElement?.tagName, writes: window.__argusWrites?.(), hash: location.hash })));
    }
    check(undone === slidersBefore, `⌘Z undid the accepted take (${undone} vs ${slidersBefore})`);
  }

  if (run('masks')) {
    // Edit: a Sky Mask is rendered by the engine and its real Mask is tinted on top.
    await p.goto(`http://localhost:5198/?library=live#/edit/${target}`);
    await p.waitForSelector('.stage .photo img');
    await p.waitForTimeout(1500);
    const before = await p.locator('.stage .photo img').first().getAttribute('src');
    const cropW = (await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) }))?.recipe?.crop?.w;
    // Auto: the engine measures the Photo and saves Lightroom's Auto sliders as one batch.
    await p.getByRole('tab', { name: 'Edit', exact: true }).click(); // History may still be open
    // Wait for Auto's own save, not just a new picture: the accepted take's late render also
    // changes the src, and on the Mac (2026-12-01) `autoed` was then read as the take's Recipe.
    const versions = () => api('/api/list_versions', { method: 'POST', body: JSON.stringify({ photo_id: target }) });
    const preAuto = await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) });
    const versionsBeforeAuto = (await versions()).length;
    await p.getByTestId('auto').click();
    await p.waitForFunction((b) => document.querySelector('.stage .photo img')?.getAttribute('src') !== b, before, { timeout: 20000 });
    let autoVersion = null;
    for (const t0 = Date.now(); !autoVersion && Date.now() - t0 < 20000; await p.waitForTimeout(200)) {
      const vs = await versions();
      if (vs.length > versionsBeforeAuto) autoVersion = vs.slice(versionsBeforeAuto).find((v) => /Auto/.test(v.label ?? '')) ?? null;
    }
    check(!!autoVersion, `Auto saved its own Version (${autoVersion?.label ?? 'none in 20 s'})`);
    const autoed = await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) });
    check(JSON.stringify(autoed?.recipe?.global) !== JSON.stringify(preAuto?.recipe?.global), 'Auto changed the Recipe it started from');
    const autoKeys = ['exposure', 'contrast', 'highlights', 'shadows', 'whites', 'blacks', 'temp', 'tint', 'vibrance'].filter((k) => autoed?.recipe?.global?.[k]);
    check(autoKeys.length >= 3 && autoed?.recipe?.crop?.w === cropW, `Auto set ${autoKeys.join(', ')} and kept the crop`);
    const afterAuto = await p.locator('.stage .photo img').first().getAttribute('src');
    // A preset is the person's own edit: its sliders reach the Library, the rest is kept.
    await p.getByRole('tab', { name: 'Presets' }).click();
    // Film is closed by default and remembers being opened; Suggested may list Warm film too.
    const film = p.getByTestId('section-presets-Film');
    if ((await film.locator('.dev-section-toggle').getAttribute('aria-expanded')) !== 'true') await film.locator('.dev-section-toggle').click();
    // How much it warms is the preset's own business (halved for the new rendering, 2026-12-31).
    const warmth = JSON.parse(readFileSync(new URL('../../engine/presets/builtin.json', import.meta.url), 'utf8')).presets.find((x) => x.id === 'warm-film').global.temp;
    await film.getByTestId('preset-warm-film').click();
    await settle(1500, async () => { const preset = await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) }); const warmed = (preset?.recipe?.global?.temp ?? 0) - (autoed?.recipe?.global?.temp ?? 0); return warmed === warmth && preset?.recipe?.presets?.some((x) => x.id === 'warm-film') && preset?.recipe?.crop?.w === cropW; });
    const preset = await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) });
    const warmed = (preset?.recipe?.global?.temp ?? 0) - (autoed?.recipe?.global?.temp ?? 0);
    // Every slider the preset moved, so a failure shows whether it started from Auto's Recipe.
    const moved = [...new Set([...Object.keys(autoed?.recipe?.global ?? {}), ...Object.keys(preset?.recipe?.global ?? {})])].filter((k) => typeof (preset?.recipe?.global?.[k] ?? 0) === 'number' && (preset?.recipe?.global?.[k] ?? 0) !== (autoed?.recipe?.global?.[k] ?? 0)).map((k) => `${k} ${autoed?.recipe?.global?.[k] ?? 0}→${preset?.recipe?.global?.[k] ?? 0}`);
    check(warmed === warmth && preset?.recipe?.presets?.some((x) => x.id === 'warm-film') && preset?.recipe?.crop?.w === cropW, `the Warm film preset was saved on top of Auto (temp ${autoed?.recipe?.global?.temp ?? 0}→${preset?.recipe?.global?.temp ?? 0}, +${warmed}; moved ${moved.join(', ')}; remembered: ${(preset?.recipe?.presets ?? []).map((x) => x.id).join(', ')})`);
    // The first look at the Presets asks the engine to rank them for the Shoot in the background.
    const ranking = await api('/api/list_jobs', { method: 'POST', body: JSON.stringify({ kind: 'rank_presets', limit: 5 }) });
    check(ranking?.some((j) => j.args?.shoot_id === shoot.id), 'opening Presets queued rank_presets for the Shoot');
    const afterPreset = await p.locator('.stage .photo img').first().getAttribute('src');
    await p.getByRole('tab', { name: 'Masking' }).click();
    await p.getByRole('button', { name: 'Sky', exact: true }).click();
    await p.waitForFunction((b) => document.querySelector('.stage .photo img')?.getAttribute('src') !== b, afterPreset, { timeout: 20000 });
    check(true, 'adding a Sky Mask re-rendered the Photo through the engine');
    // The Masking tool shows the overlay by itself.
    const tint = await p.waitForSelector('[data-testid="mask-tint"]', { timeout: 20000 }).then(() => true, () => false);
    const style = tint ? await p.locator('[data-testid="mask-tint"]').first().getAttribute('style') : '';
    check(tint && /data:image\/png/.test(style ?? ''), "Masking tints the engine's own Mask (view_mask)");
    await p.waitForTimeout(800);
    await p.screenshot({ path: `${out}live-edit-masks.png` });
    const saved = await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) });
    check(saved?.recipe?.local?.some((l) => l.mask.kind === 'sky'), 'the Sky Mask was saved in the Recipe');
    // Select People: the engine finds who is there (analyze_photo) and saves a person Mask.
    await p.getByTestId('mask-create').getByRole('button', { name: 'People' }).click();
    const found = await p.getByTestId('people-picker').getByText(/found\./).waitFor({ timeout: 30000 }).then(() => true, () => false);
    await p.waitForTimeout(1500);
    await p.screenshot({ path: `${out}live-people.png` });
    const person = await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) });
    check(found && person?.recipe?.local?.some((l) => l.mask.kind === 'person' && l.mask.parts.includes('face_skin')), `the people picker asked the engine and a person Mask was saved (${await p.getByTestId('people-picker').locator('.people-note').textContent().catch(() => '?')})`);
    // A suggested Look from Presets and a one-click fix from the Edit tool reach the Library.
    await p.getByRole('tab', { name: 'Presets' }).click();
    // Find, click and read the first suggestion inside one page.evaluate. A locator.evaluate
    // resolves the element first and runs the function in a second step; when the Shoot's
    // ranking landed between the two (no model now, so it can be fast), the unranked tile had
    // been replaced and el.click() on the detached node sent nothing (2026-11-29: every failure
    // was "natural", the unranked list's first tile; 2026-11-28: a click waited 30 s for a gone tile).
    // The first suggestion may be a Look (it takes Warm film's place) or an Adaptive Preset or
    // fix (it stacks on Warm film): since 2026-11-28 the ranking goes by colour, with no model.
    await p.getByTestId('presets-suggested').locator('[data-testid^="preset-"]').first().waitFor();
    const [recTile, recSlot] = await p.evaluate(() => {
      const el = document.querySelector('[data-testid="presets-suggested"] [data-testid^="preset-"]');
      el.click();
      return [el.getAttribute('data-testid'), el.getAttribute('data-slot')];
    });
    const recId = recTile.slice(7);
    const lookNow = (on) => on.includes('warm-film') === (recSlot !== 'look');
    // Lift shadows goes right after, with no wait for the Recipe: fast back-to-back clicks stay covered.
    await p.getByRole('tab', { name: 'Edit', exact: true }).click();
    // Auto may already have added Lift shadows (it adds the Quick fixes a Photo needs): the click toggles it.
    if ((await p.getByTestId('edit-helpers').count()) && (await p.getByTestId('edit-helpers').getAttribute('aria-expanded')) === 'false') await p.getByTestId('edit-helpers').click();
    const shadowsWas = (await p.getByTestId('fix-shadows').getAttribute('aria-pressed')) === 'true';
    await p.getByTestId('fix-shadows').click();
    const fixed = (on) => on.includes('fix-shadows') !== shadowsWas;
    await settle(1500, async () => { const rec = await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) }); const on = (rec?.recipe?.presets ?? []).map((x) => x.id); return on.includes(recId) && fixed(on) && lookNow(on); });
    const rec = await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) });
    const on = (rec?.recipe?.presets ?? []).map((x) => x.id);
    check(on.includes(recId) && fixed(on) && lookNow(on), `the first suggested Preset (${recId}) ${recSlot === 'look' ? 'replaced Warm film' : 'stacked on Warm film'} and Lift shadows ${shadowsWas ? 'came off' : 'stacked on it'} (${on.join(', ')})`);
  }

  if (run('rename')) {
    // Renaming the Shoot from the sidebar goes through rename_shoot: the stored name follows
    // the naming rules and every Photo still finds its original.
    await p.goto('http://localhost:5198/?library=live#/cull');
    await p.waitForSelector('.tile');
    const row = p.getByTestId(`shoot-${shoot.id}`);
    await row.dblclick();
    await p.keyboard.press('ControlOrMeta+a');
    await p.keyboard.type('2026-10-10 Boat tour');
    await p.keyboard.press('Enter');
    await settle(500, async () => { const renamed = (await api('/api/list_shoots')).find((s) => s.id === shoot.id); return renamed.name === '2026-10-10_Boat-tour'; });
    const renamed = (await api('/api/list_shoots')).find((s) => s.id === shoot.id);
    check(renamed.name === '2026-10-10_Boat-tour', `renaming in the sidebar stored the Shoot as ${renamed.name}`);
    check((await row.textContent()).includes('2026-10-10_Boat-tour'), 'the sidebar shows the new name');
    const missing = await api('/api/find_missing_originals', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' });
    check(Array.isArray(missing.missing ?? missing) && (missing.missing ?? missing).length === 0, 'no original went missing after the rename');
  }

  if (run('remove')) {
    await gotoGrid();
    // Remove from Library: ⌫ asks, Remove takes the Photo out of the Library (originals stay),
    // ⌘Z right after puts it back with its flag.
    const inShoot = await api(`/api/photos?shoot_id=${shoot.id}`);
    const victim = inShoot[0];
    await p.locator(`[data-testid="tile-${victim.id}"]`).click();
    await p.keyboard.press('Backspace');
    await p.getByTestId('remove-dialog').waitFor();
    await p.screenshot({ path: `${out}live-remove-ask.png` });
    await p.getByTestId('remove-confirm').click();
    await settle(600, async () => { const without = await api(`/api/photos?shoot_id=${shoot.id}`); return without.length === inShoot.length - 1 && !without.some((x) => x.id === victim.id); });
    const without = await api(`/api/photos?shoot_id=${shoot.id}`);
    check(without.length === inShoot.length - 1 && !without.some((x) => x.id === victim.id), `Remove took ${victim.file_name} out of the Library (${without.length} left)`);
    check(existsSync(victim.path), 'its original is still on disk');
    check(await soon(async () => (await p.locator(`[data-testid="tile-${victim.id}"]`).count()) === 0), 'the grid dropped it');
    await p.screenshot({ path: `${out}live-removed.png` });
    await p.keyboard.press('ControlOrMeta+z');
    await settle(800, async () => { const back = (await api(`/api/photos?shoot_id=${shoot.id}`)).find((x) => x.id === victim.id); return back && back.verdict === victim.verdict; });
    const back = (await api(`/api/photos?shoot_id=${shoot.id}`)).find((x) => x.id === victim.id);
    check(back && back.verdict === victim.verdict, `⌘Z put it back with its Verdict (${back?.verdict})`);
    check(await soon(async () => (await p.locator(`[data-testid="tile-${victim.id}"]`).count()) === 1), 'the grid shows it again');
  }

  if (run('keywords')) {
    // Keywords and caption in the loupe, saved by the engine (read_tags), as the person's own.
    await gotoGrid();
    const id = photos[0].id;
    await p.locator(`[data-testid="tile-${id}"]`).click();
    await p.keyboard.press('e');
    await p.waitForSelector('[data-testid="keywords"]');
    await p.keyboard.press('k');
    await p.keyboard.type('Places > Portugal > Lisbon');
    await p.waitForTimeout(300);
    await p.keyboard.press('Enter');
    await p.keyboard.press('Escape');
    await p.getByLabel('Caption').fill('Lunch in Alfama.');
    await p.getByLabel('Caption').blur();
    await settle(500, async () => { const tags = (await api('/api/read_tags', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ photo_ids: [Number(id)] }) }))[0]; return tags?.keywords?.some((k) => k.keyword === 'Places|Portugal|Lisbon' && !k.suggested); });
    const tags = (await api('/api/read_tags', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ photo_ids: [Number(id)] }) }))[0];
    check(tags?.keywords?.some((k) => k.keyword === 'Places|Portugal|Lisbon' && !k.suggested), `K adds a kept Keyword in the engine (${JSON.stringify(tags?.keywords)})`);
    check(tags?.caption?.text === 'Lunch in Alfama.' && !tags.caption.suggested, `the caption is saved as the person's (${JSON.stringify(tags?.caption)})`);
    check(await soon(async () => (await p.getByText('Portugal › Lisbon').count()) > 0), 'the new Keyword shows as a chip');
    await p.screenshot({ path: `${out}live-keywords.png` });
  }
  if (run('lensblur')) {
    // Lens Blur: the Amount slider saves to the Recipe, the engine finds depth (Depth Anything
    // V2) and the blurred render replaces the photo.
    await gotoEdit();
    await p.getByRole('tab', { name: 'Edit', exact: true }).click();
    const sec = p.getByTestId('section-lensblur');
    if ((await sec.locator('.dev-section-toggle').getAttribute('aria-expanded')) !== 'true') await sec.locator('.dev-section-toggle').click();
    const before = await p.locator('.stage .photo img').first().getAttribute('src');
    await sec.getByRole('slider', { name: 'Lens Blur amount' }).focus();
    for (let i = 0; i < 10; i++) await p.keyboard.press('ArrowRight');
    await settle(1700, async () => { const lb = (await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) }))?.recipe?.lensBlur; return lb?.amount > 0; });
    const lb = (await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) }))?.recipe?.lensBlur;
    check(lb?.amount > 0, `the Lens Blur Amount saved to the Recipe (${JSON.stringify(lb)})`);
    const depth = await p.getByTestId('depth-bar').waitFor({ timeout: 60000 }).then(() => true, () => false);
    check(depth, 'the engine found depth and the focal range shows it');
    const changed = await p.waitForFunction((b) => document.querySelector('.stage .photo img')?.getAttribute('src') !== b, before, { timeout: 60000 }).then(() => true, () => false);
    check(changed, 'the photo re-rendered with Lens Blur');
    await p.screenshot({ path: `${out}live-lens-blur.png` });
  }
  if (run('deep')) {
    // Deep mode: D opens the Layers panel, Dodge & Burn adds its pair, a stroke paints into it,
    // blend and opacity save, and the engine draws the result. Esc puts the brush
    // down, then leaves Deep mode, not Edit.
    await gotoEdit();
    const layers = async () => (await api('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: target }) }))?.recipe?.local ?? [];
    const had = (await layers()).length;
    const stage = p.locator('.stage .photo img').first();
    const before = await stage.getAttribute('src');
    await p.keyboard.press('d');
    await p.getByTestId('layers-panel').waitFor();
    await p.getByTestId('layer-dodge-burn').click();
    await soon(async () => (await p.getByTestId('layer-group-Dodge & Burn').count()) === 1);
    const box = await p.getByTestId('edit-stage').locator('img').first().boundingBox();
    await p.mouse.move(box.x + box.width * 0.3, box.y + box.height * 0.5);
    await p.mouse.down();
    await p.mouse.move(box.x + box.width * 0.6, box.y + box.height * 0.5, { steps: 8 });
    await p.mouse.up();
    await p.getByRole('slider', { name: 'Layer opacity' }).focus();
    for (let i = 0; i < 5; i++) await p.keyboard.press('ArrowLeft');
    const pair = async () => (await layers()).filter((l) => l.group === 'Dodge & Burn');
    const saved = (l) => l.length === 2 && l.every((x) => x.blend === 'softLight') && l.some((x) => x.opacity < 100);
    await settle(1200, async () => saved(await pair()));
    const now = await pair();
    check(saved(now), `Dodge & Burn, a stroke and a lower Opacity saved as Layers (${JSON.stringify(now.map((l) => [l.name, l.blend, l.opacity]))})`);
    const drawn = await p.waitForFunction((b) => document.querySelector('.stage .photo img')?.getAttribute('src') !== b, before, { timeout: 60000 }).then(() => true, () => false);
    check(drawn, 'the engine drew the photo with its Layers');
    await p.screenshot({ path: `${out}live-deep.png` });
    await p.keyboard.press('Escape');
    check(await soon(async () => !(await p.getByTestId('mask-new-brush').innerText()).includes('Painting')) && (await p.getByTestId('layers-panel').count()) === 1, 'the first Esc puts the brush down');
    await p.keyboard.press('Escape');
    check(await soon(async () => (await p.getByTestId('layers-panel').count()) === 0 && /#\/edit/.test(p.url())), 'Esc left Deep mode and stayed in Edit');
    // Words the engine doesn't know say so and leave no empty Layer (0.1.42 nearly shipped one).
    await p.keyboard.press('d');
    await p.getByTestId('layer-words').fill('the red bicycle');
    await p.getByTestId('layer-words').press('Enter');
    check(await soon(async () => (await p.getByText(/by words needs|Found no red bicycle/).count()) > 0, 30000), 'words it cannot find say so (which words work, or none found here)');
    await p.getByTestId('layer-words').fill('the sky');
    await p.getByTestId('layer-words').press('Enter');
    check(await soon(async () => (await layers()).some((l) => l.mask.kind === 'words' && l.mask.text === 'the sky'), 20000), 'selecting the sky by words saved a Layer');
    check(!(await layers()).some((l) => l.mask.text === 'the red bicycle'), 'no Layer for the words it could not find');
    await p.getByTestId('layer-words').blur();
    await p.keyboard.press('Escape');
    check((await layers()).length === had + 3, `leaving Deep mode kept the Layers (${had} before, ${(await layers()).length} now)`);
  }
  if (run('people')) {
    // People: the face models read the Shoot in the Queue, and list_people groups the faces.
    // This throwaway Library's Queue must run on battery too: on an unplugged Mac it otherwise
    // waits for the charger and the face read never starts (2026-11-02, release-candidate).
    await api('/api/set_queue', { method: 'POST', body: JSON.stringify({ run_on_battery: true }) });
    const queued = await api('/api/read_faces', { method: 'POST', body: '{}' });
    let people = await api('/api/list_people', { method: 'POST', body: '{}' });
    // The Queue reaches the face read after the Shoot's earlier jobs (pre-edit, Shoot match), which
    // can take a few minutes on a busy Mac, so allow up to 4 minutes.
    for (let i = 0; i < 240 && people?.unread_photos > 0; i++) {
      await p.waitForTimeout(1000);
      people = await api('/api/list_people', { method: 'POST', body: '{}' });
    }
    check(queued != null && people != null && people.unread_photos === 0, `the face models read every Photo for People (${JSON.stringify(people)?.slice(0, 160)})`);
  }
  if (run('search')) {
    // ⌘K finds Photos by their Keywords across the Library, ⌘↵ opens them all in the grid,
    // and the search saves as an Album in the sidebar.
    await gotoGrid();
    // Two Photos from different Stacks: the grid shows a Stack as one tile, and the AI cull
    // above stacks the burst.
    const now = await api(`/api/photos?shoot_id=${shoot.id}`);
    const ids = now.filter((x, i) => x.stack == null || now.findIndex((y) => y.stack === x.stack) === i).slice(0, 2).map((x) => Number(x.id));
    await api('/api/set_keywords', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ photo_ids: ids, add: ['Activities|Sports|pickleball'] }) });
    await p.keyboard.press('ControlOrMeta+k');
    await p.keyboard.type('pickle');
    await p.waitForSelector('[data-testid="palette-show-all"]', { timeout: 5000 }).catch(() => {});
    check(await soon(async () => (await p.locator('.found-thumb').count()) >= 2), `⌘K shows the Photos it found (${await p.locator('.found-thumb').count()})`);
    await p.screenshot({ path: `${out}live-search-palette.png` });
    await p.keyboard.press('ControlOrMeta+Enter');
    await p.waitForURL(/#\/cull/).catch(() => {});
    // The search grid asks the engine for the matches; under the release gate's load (five
    // checks side by side on four cores) that took over 15 s once, so wait for its header.
    await p.waitForSelector('.found-line', { timeout: 30000 }).catch(() => {});
    await p.waitForSelector('[data-testid^="tile-"]', { timeout: 30000 }).catch(() => {});
    await settle(500, async () => { const tiles = await p.locator('[data-testid^="tile-"]').count(); return tiles >= 2 && tiles < photos.length + 1; });
    const tiles = await p.locator('[data-testid^="tile-"]').count();
    check(tiles >= 2 && tiles < photos.length + 1, `⌘↵ opens the matches in the grid (${tiles} tiles)`);
    check(/in 1 Shoot/.test(await p.locator('.found-line').innerText().catch(() => '')), 'the header says how many it found');
    await p.getByTestId('save-album').click();
    await p.waitForSelector('[data-testid="nav-album"]', { timeout: 15000 }).catch(() => {});
    check(await soon(async () => (await p.getByTestId('nav-album').innerText().catch(() => '')).includes('Pickle')), 'Save as Album adds it to the sidebar');
    await p.screenshot({ path: `${out}live-search-album.png` });
  }
  if (run('switch')) {
    // Switching Shoots or views keeps the screen up until the next one is ready (Greg,
    // 2026-11-09: "the whole page flicks grey for a sec"). Each animation frame records whether
    // the sidebar and the grid were both on screen; a page reload would also drop the marker.
    await gotoGrid();
    // Greg, 2026-11-27 ("clicking across stuff causes full screen flicker"): the redraw also
    // replayed every photo's fade-in from black. `fading` counts frames where a tile's image was
    // mid-fade; going back to a Shoot already on screen must show its photos at once.
    await p.evaluate(() => {
      window.__sameDocument = true;
      window.__blankFrames = 0;
      window.__fadingFrames = 0;
      const look = () => {
        if (!document.querySelector('.sidebar') || !document.querySelector('.tile')) window.__blankFrames++;
        const imgs = [...document.querySelectorAll('.tile .ph img')];
        if (imgs.some((i) => i.getAnimations().some((a) => a.playState === 'running'))) window.__fadingFrames++;
        requestAnimationFrame(look);
      };
      requestAnimationFrame(look);
    });
    const faded = () => p.waitForFunction(() => document.querySelectorAll('.tile .ph img').length && ![...document.querySelectorAll('.tile .ph img')].some((i) => i.getAnimations().some((a) => a.playState === 'running')), null, { timeout: 30000 }).catch(() => {});
    await p.getByTestId('nav-all').click();
    await p.waitForFunction(() => document.querySelector('h1')?.textContent === 'All photos', null, { timeout: 30000 }).catch(() => {});
    await faded();
    const away = await p.evaluate(() => window.__fadingFrames);
    await p.evaluate(() => (window.__fadingFrames = 0));
    await p.getByTestId(`shoot-${shoot.id}`).click();
    await p.waitForFunction(() => document.querySelector('h1')?.textContent !== 'All photos', null, { timeout: 30000 }).catch(() => {});
    await p.waitForSelector('.tile');
    await faded();
    const seen = await p.evaluate(() => ({ same: window.__sameDocument === true, blank: window.__blankFrames ?? -1, fading: window.__fadingFrames ?? -1 }));
    check(seen.same, 'switching to All photos and back to the Shoot did not reload the page');
    check(seen.blank === 0, `the sidebar and grid stayed on screen through both switches (${seen.blank} blank frames)`);
    check(seen.fading === 0, `back in the Shoot, its photos show at once with no fade from black (${seen.fading} fading frames; ${away} opening All photos)`);
    check(await soon(async () => (await p.locator('h1').first().textContent()) !== 'All photos'), 'the Shoot is open again');
  }

  if (run('views')) {
    await gotoGrid();
    // Library-wide views from the sidebar: every Photo, then every Pick.
    const everything = await api('/api/photos');
    await p.getByTestId('nav-all').click();
    await p.waitForSelector('.tile');
    await settle(600, async () => (await p.locator('h1').first().textContent()) === 'All photos');
    check(await soon(async () => (await p.locator('h1').first().textContent()) === 'All photos'), 'All photos opens a Library-wide grid');
    check((await p.locator('[data-testid="ai-cull"]').count()) === 0, 'the Library-wide grid hides the Shoot-only AI cull');
    await p.getByTestId('nav-picks').click();
    await p.waitForSelector('[data-testid="nav-picks"].active');
    await settle(600, async () => { const picksShown = Number(await p.getByTestId('nav-picks').locator('.count').textContent()); return picksShown === everything.filter((x) => x.verdict === 'pick').length; });
    const picksShown = Number(await p.getByTestId('nav-picks').locator('.count').textContent());
    check(picksShown === everything.filter((x) => x.verdict === 'pick').length, `Picks shows every Pick in the Library (${picksShown})`);
    await p.screenshot({ path: `${out}live-picks.png` });
  }

  if (run('backup')) {
    // Settings › Storage and backup on the real Library: the parts table, then a Backup
    // place added through "Another folder…", backed up on the Queue, and its copy on disk.
    await gotoGrid();
    const disk = join(scratchDir('backup'), 'disk');
    mkdirSync(disk);
    p.once('dialog', (d) => void d.accept(disk));
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-storage').click();
    await p.getByTestId('storage-settings').waitFor();
    check(await soon(async () => (await p.getByTestId('part-db').innerText()).includes('library.db')), 'Storage lists the Library database');
    await p.getByTestId('add-backup').click();
    await p.getByTestId('add-backup-place').waitFor();
    await p.getByText('Another folder…').click();
    await p.getByTestId('backup-estimate').waitFor({ timeout: 10000 });
    await p.getByTestId('add-backup-go').click();
    await p.getByTestId('backup-place').first().waitFor();
    let st;
    for (let i = 0; i < 60; i++) {
      st = await api('/api/backup_places', { method: 'POST', body: '{}' });
      if (st.places?.[0]?.last_ok) break;
      await p.waitForTimeout(1000);
    }
    const place = st.places?.[0];
    check(place?.last_ok && place.waiting === 0, `the first backup ran on the Queue (${place?.status}, ${place?.photos_in} Photos)`);
    check(existsSync(join(place?.copy_dir ?? disk, 'library.db')), 'the copy holds library.db');
    await p.getByTestId('backup-place').first().click();
    await p.getByTestId('backup-detail').waitFor();
    // The page asks again every 3 s.
    await p.getByTestId('backup-detail').getByText('First backup').waitFor({ timeout: 8000 }).catch(() => {});
    check(await soon(async () => (await p.getByTestId('backup-detail').innerText()).includes('First backup')), "the place's history shows the first backup");
    await p.screenshot({ path: `${out}live-backup.png` });
  }

  if (run('merge')) {
    // Combine Shoots: split the Shoot in two through the engine, then ⌘-click both in the
    // sidebar, right-click, Combine. One Shoot is left with every Photo, flags and edits intact.
    const post = (path, body) => api(path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
    const all = await api(`/api/photos?shoot_id=${shoot.id}`);
    const tail = all.slice(-2).map((x) => x.id);
    // Something to keep: an edit and a Pick on a Photo that moves.
    await post('/api/edit_recipe', { photo_ids: [tail[0]], set: { exposure: 0.4 } });
    await post('/api/set_verdict', { photo_ids: [tail[0]], verdict: 'pick', as: 'person' });
    // Opening either half refreshes the AI's stars on non-Rejects. Give
    // those Photos distinct personal ratings before taking the snapshot.
    // Leave the AI's ratings on Rejects in place and verify both authors.
    const rated = all.filter((x) => x.verdict !== 'reject' || x.id === tail[0]);
    for (const stars of [2, 4]) {
      const ids = rated.filter((x) => (tail.includes(x.id) ? 4 : 2) === stars).map((x) => x.id);
      if (ids.length) await post('/api/set_rating', { photo_ids: ids, stars, as: 'person' });
    }
    const split = await post('/api/move_photos', { photo_ids: tail, new_shoot_name: 'Second half' });
    const mark = (x) => JSON.stringify([x.verdict, x.verdict_by, x.stars, x.stars_by]);
    const before = await api('/api/photos');
    const states = new Map(before.map((x) => [x.id, mark(x)]));
    const personal = new Map(before.filter((x) => x.stars_by === 'person').map((x) => [x.id, x.stars]));
    check(rated.every((x) => personal.get(x.id) === (tail.includes(x.id) ? 4 : 2)), 'the personal ratings are saved before Combine');
    const recipes = Object.fromEntries(await Promise.all(all.map(async (x) => [x.id, JSON.stringify(await recipeOf(x.id))])));
    check(split.shoot_id > 0, `split the Shoot in two first (${JSON.stringify(split)})`);
    // A fresh load, so the sidebar lists the Shoot the engine just made.
    await gotoGrid();
    await p.reload();
    await p.waitForSelector('.tile');
    const rowA = p.getByTestId(`shoot-${shoot.id}`);
    const rowB = p.getByTestId(`shoot-${split.shoot_id}`);
    await rowB.waitFor();
    await rowA.click();
    await p.locator(`[data-testid="shoot-${shoot.id}"][aria-current]`).waitFor();
    await p.waitForSelector('.tile');
    await rowB.click({ modifiers: ['ControlOrMeta'] });
    check(await soon(async () => (await p.locator('.nav-item.shoot.selected').count()) === 2), '⌘-click selected both Shoots in the sidebar');
    await rowB.click({ button: 'right' });
    await p.getByTestId('shoot-combine').click();
    await p.getByTestId('merge-dialog').waitFor();
    check(await soon(async () => (await p.getByTestId('merge-list').locator('li').count()) === 2), 'the Combine dialog lists both Shoots');
    await p.screenshot({ path: `${out}live-merge-ask.png` });
    await p.getByTestId('merge-confirm').click();
    await settle(500, async () => (await api('/api/list_shoots')).length === shoots.length);
    const after = await api('/api/list_shoots');
    check(after.length === shoots.length, `Combine left one Shoot where there were two (${after.length} Shoots)`);
    const merged = after.find((s) => s.id === shoot.id || s.id === split.shoot_id);
    const inside = merged ? await api(`/api/photos?shoot_id=${merged.id}`) : [];
    check(inside.length === all.length, `the combined Shoot holds all ${all.length} Photos (${inside.length})`);
    const changed = inside.filter((x) => states.get(x.id) !== mark(x)).map((x) => [x.id, states.get(x.id), mark(x)]);
    check(!changed.length, 'every Photo kept its flag, stars and authors' + (changed.length ? ' ' + JSON.stringify(changed) : ''));
    check(inside.find((x) => x.id === tail[0])?.verdict === 'pick' && JSON.parse(recipes[tail[0]]).exposure === 0.4, 'including the Pick and the +0.4 exposure on a moved Photo');
    const same = await Promise.all(inside.map(async (x) => JSON.stringify(await recipeOf(x.id)) === recipes[x.id]));
    check(same.every(Boolean), 'every Photo kept its edits');
    const missing = await post('/api/find_missing_originals', {});
    check((missing.missing ?? missing).length === 0, 'no original went missing');
    await p.waitForSelector('.tile');
    await p.getByText(/Combined 2 Shoots into/).waitFor({ timeout: 10000 }).catch(() => {});
    check(await soon(async () => (await p.getByText(/Combined 2 Shoots into/).count()) > 0), 'a toast says the Shoots were combined');
    check(await soon(async () => (await p.locator('.nav-item.shoot').count()) === after.length), 'the sidebar shows the combined Shoot once');
    // The app takes clicks again (2026-11-30: 0.1.26 froze after Combine).
    // Radix holds pointer-events: none on body through the dialog's close animation, so wait it
    // out; then make sure it stays off (0.1.26 left it on for good).
    const pointer = () => p.evaluate(() => getComputedStyle(document.body).pointerEvents);
    await soon(async () => (await pointer()) !== 'none');
    await p.waitForTimeout(2000);
    const body = await pointer();
    check(body !== 'none', `the app takes clicks again after Combine and stays so (body pointer-events ${body})`);
    check((await p.locator('[role="dialog"]').count()) === 0, 'no dialog is left open');
    await p.screenshot({ path: `${out}live-merged.png` });
    // A real click: All photos opens.
    await p.getByTestId('nav-all').click({ timeout: 5000 }).catch(() => {});
    await p.waitForFunction(() => document.querySelector('h1')?.textContent === 'All photos', null, { timeout: 10000 }).catch(() => {});
    check(await soon(async () => (await p.locator('h1').first().textContent()) === 'All photos'), 'a click in the sidebar works after Combine (All photos opened)');
  }

  await ctx.close();
} catch (e) {
  // Any step that throws: what was on screen and what the engine was doing, in the log (the
  // release watcher keeps its log, not out/), plus a screenshot in out/shots/.
  const toasts = page ? await page.locator('[data-sonner-toast]').allInnerTexts().catch(() => []) : [];
  const tasks = await api('/api/progress').then((r) => JSON.stringify(r.tasks ?? []), () => 'unreadable');
  if (page) await page.screenshot({ path: `${out}live-fail-${current}.png` }).catch(() => {});
  const text = page ? (await page.locator('body').innerText({ timeout: 2000 }).catch(() => '')).replace(/\s+/g, ' ').slice(0, 600) : '';
  console.error(`live: step '${current}' failed: ${e?.message ?? e}\n  toasts: ${JSON.stringify(toasts)}\n  engine tasks: ${tasks}\n  mock: ${mockLog.slice(-4).join('; ') || 'no cull request'}\n  screen: ${text}\n  shot: out/shots/live-fail-${current}.png`);
  throw e;
} finally {
  await browser.close();
  await server.close();
  bridge.kill();
  mock.close();
}
if (failures.length) {
  console.error(`\n${failures.length} live check(s) failed:\n${failures.join('\n')}`);
  process.exit(1);
}
console.log('\nlive: all checks passed');
