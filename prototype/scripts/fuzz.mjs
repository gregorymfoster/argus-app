// Keyboard fuzz on a real Library: seeded random flag, star, move and undo/redo keys in the
// grid, Loupe and Cull's Survey, as fast as a person mashing keys. Fails on page errors, console
// errors and engine calls that error, and checks that the Library agrees with the screen:
// after the run, undoing everything must leave every Photo as it started, and redoing it all
// must land on the same Verdicts and stars the run ended with.
// `node scripts/fuzz.mjs <library-dir> [seed] [steps]`; shots in out/shots/fuzz-*.png.
import { chromium } from 'playwright';
import { createServer } from 'vite';
import { spawn } from 'node:child_process';
import { cpSync, mkdirSync } from 'node:fs';
import { scratchDir } from './scratch.mjs';
import { join } from 'node:path';

const [source, seedArg = '1', stepsArg = '300'] = process.argv.slice(2);
if (!source) {
  console.error('usage: node scripts/fuzz.mjs <library-dir> [seed] [steps]');
  process.exit(2);
}
let seed = Number(seedArg) >>> 0 || 1;
const rand = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32);
const pick = (xs) => xs[Math.floor(rand() * xs.length)];
const bin = process.env.ARGUS_BIN ?? new URL('../../target/fast/argus', import.meta.url).pathname;
const out = new URL('../out/shots/', import.meta.url).pathname;
mkdirSync(out, { recursive: true });
const library = join(scratchDir('fuzz'), 'lib');
cpSync(source, library, { recursive: true });

const PORT = 7869;
const bridge = spawn(bin, ['serve', '--library', library, '--port', String(PORT)], {
  stdio: ['ignore', 'ignore', 'inherit'],
  env: { ...process.env, ARGUS_PROVIDER: 'ollama', OLLAMA_HOST: '127.0.0.1:9', ARGUS_QUEUE: 'off' },
});
// A bridge left over from a killed run holds the port: this one would exit and the fuzz
// would quietly drive the old Library.
bridge.on('exit', (code) => code && (console.error(`fuzz: argus serve exited (${code}); is port ${PORT} taken?`), process.exit(1)));
const api = (p) => fetch(`http://127.0.0.1:${PORT}${p}`).then((r) => r.json());
for (let i = 0; ; i++) {
  try {
    await api('/api/list_shoots');
    break;
  } catch (e) {
    if (i > 50) throw e;
    await new Promise((r) => setTimeout(r, 100));
  }
}
const server = await createServer({
  configFile: new URL('../vite.config.ts', import.meta.url).pathname,
  server: { port: 5189, strictPort: true, proxy: { '/api': `http://127.0.0.1:${PORT}`, '/previews': `http://127.0.0.1:${PORT}`, '/library-file': `http://127.0.0.1:${PORT}` } },
  logLevel: 'error',
});
await server.listen();
const browser = await chromium.launch(process.env.PW_CHROMIUM ? { executablePath: process.env.PW_CHROMIUM } : {});
const problems = [];
let step = 'start';
const note = (m) => (problems.push(`[${step}] ${m}`), console.log(`FAIL [${step}] ${m}`));

const shoots = await api('/api/list_shoots');
const shootId = shoots[shoots.length - 1].id;
const state = async () => {
  const photos = await api(`/api/photos?shoot_id=${shootId}`);
  return Object.fromEntries(photos.map((p) => [p.id, `${p.verdict}/${p.stars ?? 0}`]));
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
// The page's Library writes (flags, stars, Undo, Redo) on the wire.
const WRITES = /\/api\/(flag|rate|undo_batch|edit|as_person)$/;
let writing = 0;
// Every engine call still open, for a settle that gives up.
const onWire = new Map();
let page;
// Settled means the page's write queue is empty (live.ts counts it) and the Library has
// stopped changing. Watching the wire alone read too early: on a starved box an Undo spent
// 4 to 10 s between its engine calls with nothing on the wire, and the check read the
// Library mid-way through Undo all (release gate, 2026-12-01: "3 Photos changed").
const settled = async () => {
  let last = await state();
  for (let i = 0; i < 600; i++) {
    await new Promise((r) => setTimeout(r, 500));
    const now = await state();
    const queued = await page.evaluate(() => window.__argusWrites?.() ?? 0);
    if (!queued && !writing && same(now, last)) return now;
    last = now;
  }
  const open = [...onWire.values()].map((r) => `${r.path} ${r.body} for ${Math.round((Date.now() - r.at) / 1000)} s`);
  note(`the page still had ${await page.evaluate(() => window.__argusWrites?.())} Library writes queued after 5 minutes; on the wire: ${open.join('; ') || 'nothing'}`);
  return last;
};
const diff = (a, b) => Object.keys(a).filter((k) => a[k] !== b[k]).map((k) => `${k}: ${a[k]} vs ${b[k]}`).join(', ');

try {
  const start = await state();
  const p = (page = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage());
  // The first full stack of each kind goes to the log: it names the component in a loop.
  const stacks = new Set();
  const stack = (kind, text) => !stacks.has(kind) && (stacks.add(kind), console.log(`--- first ${kind} in full:\n${text}\n---`));
  p.on('pageerror', (e) => (stack('page error', e.stack ?? e.message), note(`page error: ${e.message}`)));
  p.on('console', (m) => {
    if (m.type() !== 'error' || /Failed to load resource/.test(m.text())) return;
    stack('console error', m.text());
    note(`console: ${m.text().slice(0, 200)}`);
  });
  // FUZZ_CPU=4 slows the page's CPU fourfold, to shake out timing-dependent bugs.
  if (process.env.FUZZ_CPU) await (await p.context().newCDPSession(p)).send('Emulation.setCPUThrottlingRate', { rate: Number(process.env.FUZZ_CPU) });
  p.on('request', (r) => WRITES.test(new URL(r.url()).pathname) && writing++);
  p.on('request', (r) => r.url().includes('/api/') && onWire.set(r, { path: new URL(r.url()).pathname, body: (r.postData() ?? '').slice(0, 80), at: Date.now() }));
  const wrote = (r) => WRITES.test(new URL(r.url()).pathname) && writing--;
  p.on('requestfinished', wrote);
  p.on('requestfailed', wrote);
  p.on('requestfinished', (r) => onWire.delete(r));
  p.on('requestfailed', (r) => onWire.delete(r));
  p.on('response', async (r) => {
    if (!r.url().includes('/api/') || r.ok()) return;
    note(`${r.status()} ${new URL(r.url()).pathname} ${(r.request().postData() ?? '').slice(0, 120)}: ${(await r.text().catch(() => '')).slice(0, 160)}`);
  });
  // FUZZ_SLOW_READS=ms holds each read-back after a write that long: the page's queue is busy
  // with nothing on the wire, as on a starved box. A settle that watches only the wire reads
  // the Library too early under it.
  if (process.env.FUZZ_SLOW_READS) await p.route('**/api/photo_states', async (r) => (await new Promise((ok) => setTimeout(ok, Number(process.env.FUZZ_SLOW_READS))), r.continue()));
  await p.goto(`http://localhost:5189/?library=live#/cull`);
  await p.waitForSelector('.tile');
  await p.locator('.tile').first().click();

  // Keys that change a Verdict or star Rating, and keys that move or switch screens.
  // Z is the Pick key beside X (2026-11-01). Mid-run ⌘Z and bare modifiers too: a bare ⌘
  // after ⌘Z once fired Z with no Verdict (2026-11-30).
  const change = ['z', 'p', 'x', 'u', '0', '1', '2', '3', '4', '5', 'ControlOrMeta+z', 'ControlOrMeta+Shift+z'];
  const move = ['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp', 'Tab', 'Shift+Tab', 'ControlOrMeta', 'Shift'];
  // View keys from the Shortcuts list: thumbnail size, tile info, Stacks, sorts, Loupe, moments.
  const screens = ['Escape', 'Space', 'c', 'e', 'g', 'n', 'j', 's', '=', '-', 'Shift+S', 'Shift+K', 't', 'ControlOrMeta+1', 'ControlOrMeta+2'];
  const steps = Number(stepsArg);
  step = 'mash';
  // The last keys and where each was pressed, for a failure about where the run ended up.
  const recent = [];
  // At most this many Redo steps can be left at the end.
  let undos = 0;
  for (let i = 0; i < steps; i++) {
    const r = rand();
    const key = r < 0.55 ? pick(change) : r < 0.85 ? pick(move) : pick(screens);
    recent.push(`${key} at ${p.url().split('#')[1]}`);
    if (recent.length > 12) recent.shift();
    if (key === 'ControlOrMeta+z') undos++;
    await p.keyboard.press(key);
    // Mostly no wait at all: a person mashing keys doesn't wait for the engine either.
    if (rand() < 0.1) await p.waitForTimeout(Math.floor(rand() * 200));
  }
  // A route change lands on the next hashchange, so give the last key a human beat first.
  await p.waitForTimeout(100);
  await p.keyboard.press('Escape');
  if (!p.url().includes('#/cull')) note(`Esc left the app on ${p.url().split('#')[1]}, not the grid; the last keys: ${recent.join(', ')}`);
  await p.screenshot({ path: `${out}fuzz-mashed.png` });
  // A run that ends on ⌘Z leaves Redo steps, and redo-all below would redo them past the
  // end of the run (2026-12-01: "9: unflagged/4 vs unflagged/0" was a 4-star Rating undone
  // by the last key). Redo them first, so the end is where redo-all must land.
  for (let i = 0; i < undos; i++) await p.keyboard.press('ControlOrMeta+Shift+z');
  const end = await settled();
  console.log(`mashed ${steps} keys: ${Object.values(end).filter((v) => v !== 'unflagged/0').length} Photos changed`);

  // A quick ⌘Z ⌘Z … ⇧⌘Z ⇧⌘Z …: each Redo's step is an Undo still in flight, and they must
  // still reach the Library in the order pressed.
  step = 'undo-redo-burst';
  for (let i = 0; i < 12; i++) await p.keyboard.press('ControlOrMeta+z');
  for (let i = 0; i < 12; i++) await p.keyboard.press('ControlOrMeta+Shift+z');
  const burst = await settled();
  if (!same(burst, end)) note(`undo then redo in a burst doesn't land where the run ended: ${diff(burst, end)}`);

  step = 'undo-all';
  for (let i = 0; i < steps + 5; i++) await p.keyboard.press('ControlOrMeta+z');
  const undone = await settled();
  if (!same(undone, start)) note(`undoing everything left the Library changed: ${diff(undone, start)}`);
  await p.screenshot({ path: `${out}fuzz-undone.png` });

  step = 'redo-all';
  for (let i = 0; i < steps + 5; i++) await p.keyboard.press('ControlOrMeta+Shift+z');
  const redone = await settled();
  if (!same(redone, end)) note(`redoing everything doesn't match the end of the run: ${diff(redone, end)}`);

  // The screen must agree with the Library after a reload.
  step = 'reload';
  await p.reload();
  await p.waitForSelector('.tile', { timeout: 8000 }).catch(async () => {
    note(`no grid after a reload at ${p.url().split('#')[1]}`);
    await p.screenshot({ path: `${out}fuzz-reload-broken.png` });
  });
  await p.waitForTimeout(800);
  await p.screenshot({ path: `${out}fuzz-reloaded.png` });
} finally {
  await browser.close();
  await server.close();
  bridge.kill();
}
console.log(problems.length ? `\n${problems.length} problem(s)` : '\nfuzz: no problems');
process.exit(problems.length ? 1 : 0);
