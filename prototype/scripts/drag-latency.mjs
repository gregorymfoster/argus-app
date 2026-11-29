// Drag-to-pixel latency of an Edit slider: how long after the slider moves the photo shows
// it. Drives the Color mixer's orange Hue slider (Greg's report, 2026-11-09) with real
// pointer drags at ~60 Hz against the real engine through `argus serve`, in Chromium, and
// times each frame from the moment the slider showed a value to the moment the photo on
// screen showed that value (render request, engine, JPEG, transfer, image decode).
//
//   drag latency    per frame shown during a drag: slider value -> those pixels on screen
//   frames/s        photo updates per second while dragging
//   settle          last slider move -> the full-size (sharp) render on screen
//
// Two Recipes: `plain` (only the Hue) and `look` (Greg's usual look plus Clarity, Texture
// and Sharpening, which make the render several times dearer). Five drags per Photo per
// Recipe; prints medians and spread, writes JSON to out/perf/.
//
//   node scripts/drag-latency.mjs [--photos 2] [--drags 5] [--label name]
//   (`just drag-latency` builds the CLI first.) Imports the sample RAWs into a temp Library.
//   ARGUS_BIN=../target/fast/argus    the bridge binary (default shown)

import { createServer } from 'vite';
import { chromium } from 'playwright';
import { spawn, execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, mkdirSync, readdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const argv = process.argv.slice(2);
const opt = (name, d) => {
  const i = argv.indexOf(`--${name}`);
  return i >= 0 ? argv.splice(i, 2)[1] : d;
};
const nPhotos = Number(opt('photos', '2'));
const nDrags = Number(opt('drags', '5'));
const label = opt('label', new Date().toISOString().slice(0, 16).replace(/[:T]/g, '-'));
const port = Number(opt('port', String(7900 + Math.floor(Math.random() * 90))));
const bin = process.env.ARGUS_BIN ?? new URL('../../target/fast/argus', import.meta.url).pathname;
const stamp = () => new Date().toISOString().slice(11, 19);
const log = (s) => console.log(`[${stamp()}] ${s}`);

// A Library of the first sample RAWs (A7R V first: Greg's camera).
const library = join(mkdtempSync(join(tmpdir(), 'argus-drag-')), 'lib');
const raws = ['raw-a7rv', 'raw'].map((d) => new URL(`../../fixtures/${d}`, import.meta.url).pathname).filter((d) => existsSync(d));
const src = join(mkdtempSync(join(tmpdir(), 'argus-drag-src-')), 'in');
mkdirSync(src);
for (const f of raws.flatMap((d) => readdirSync(d).filter((f) => /\.arw$/i.test(f)).map((f) => join(d, f))).slice(0, nPhotos)) {
  execFileSync('ln', ['-s', f, join(src, f.split('/').pop())]);
}
log(`importing ${nPhotos} sample RAWs`);
execFileSync(bin, ['import', src, '--library', library, '--camera-previews'], { stdio: 'ignore' });

const bridge = spawn(bin, ['serve', '--library', library, '--port', String(port)], { stdio: ['ignore', 'ignore', 'inherit'], env: { ...process.env, ARGUS_QUEUE: 'off' } });
const api = (cmd, args = {}) => fetch(`http://127.0.0.1:${port}/api/${cmd}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(args) }).then((r) => r.json());
for (let i = 0; ; i++) {
  try {
    await api('list_shoots');
    break;
  } catch (e) {
    if (i > 100) throw e;
    await new Promise((r) => setTimeout(r, 200));
  }
}
const photos = (await api('photos')).map((p) => p.id);

const RECIPES = {
  plain: {},
  // Greg's usual look (project memory) plus the neighbourhood effects that cost the most.
  look: { highlights: -63, shadows: 47, vibrance: 14, tint: 6, clarity: 20, texture: 15, sharpen: 40 },
};

const server = await createServer({
  configFile: new URL('../vite.config.ts', import.meta.url).pathname,
  server: { port: 5199, strictPort: true, proxy: { '/api': `http://127.0.0.1:${port}`, '/previews': `http://127.0.0.1:${port}` } },
  logLevel: 'error',
});
await server.listen();
let browser;

// In the page: which render request carried which Hue, and when each came back on screen.
function instrument() {
  const w = window;
  w.__drag = { values: [], moves: [], renders: new Map(), shown: [] };
  // The pointer moves that drive the slider: a frame's age counts from the move that made its value.
  w.addEventListener('pointermove', (e) => w.__drag.moves.push(e.timeStamp), { capture: true });
  const hueOf = (recipe) => recipe?.global?.hsl?.orange?.hue ?? 0;
  const orig = w.fetch.bind(w);
  w.fetch = async (input, init) => {
    const url = typeof input === 'string' ? input : input.url;
    const m = /\/api\/(render_photo|render_detail)$/.exec(url);
    if (!m) return orig(input, init);
    const args = JSON.parse(init.body);
    const sent = performance.now();
    const res = await orig(input, init);
    const body = await res.clone().json();
    const img = body?.images?.[0];
    if (img) w.__drag.renders.set(img, { hue: hueOf(args.recipe), edge: args.long_edge ?? 0, sent, back: performance.now(), cmd: m[1] });
    return res;
  };
  // A photo <img> whose src became a render: time it once decoded and painted.
  new MutationObserver((muts) => {
    for (const mu of muts) {
      const el = mu.target;
      if (el.tagName !== 'IMG' || !el.closest('.stage-fit')) continue;
      const r = w.__drag.renders.get(el.src);
      if (!r) continue;
      el.decode()
        .then(() => requestAnimationFrame(() => w.__drag.shown.push({ ...r, at: performance.now() })))
        .catch(() => {});
    }
  }).observe(document, { subtree: true, attributes: true, attributeFilter: ['src'], childList: true });
}

const results = [];
try {
  browser = await chromium.launch(process.env.PW_CHROMIUM ? { executablePath: process.env.PW_CHROMIUM } : {});
  const ctx = await browser.newContext({ viewport: { width: 1500, height: 1000 }, deviceScaleFactor: 1 });
  const page = await ctx.newPage();
  await page.addInitScript(instrument);
  for (const [name, global] of Object.entries(RECIPES)) {
    for (const id of photos) {
      await api('edit', { photo_id: id, recipe: { global }, label: 'drag-latency setup' });
      await page.goto(`http://localhost:5199/?library=live#/edit/${id}`);
      await page.getByTestId('edit-panel').waitFor();
      // Sections remember being open across reloads.
      if (!(await page.getByRole('radio', { name: 'Orange' }).isVisible())) await page.locator('[data-testid=section-mixer] .dev-section-toggle').click();
      await page.getByRole('radio', { name: 'Orange' }).click();
      const thumb = page.locator('[data-testid=section-mixer]').getByRole('slider', { name: 'Hue', exact: true });
      await thumb.scrollIntoViewIfNeeded();
      // Wait for the first full render, so the RAW is decoded and cached as it is when Greg drags.
      await page.waitForFunction(() => window.__drag.shown.length > 0, null, { timeout: 60000 });
      await page.waitForTimeout(800);
      for (let d = 0; d < nDrags; d++) {
        await page.evaluate(() => {
          window.__drag.values.length = 0;
          window.__drag.moves.length = 0;
          window.__drag.shown.length = 0;
        });
        // Record when the slider showed each value (on this drag's thumb: the panel can remount it).
        await thumb.evaluate((el) => {
          window.__drag.watch?.disconnect();
          window.__drag.watch = new MutationObserver(() => window.__drag.values.push({ v: Number(el.getAttribute('aria-valuenow')), at: performance.now() }));
          window.__drag.watch.observe(el, { attributes: true, attributeFilter: ['aria-valuenow'] });
        });
        // The "Use this look on the rest of the Shoot?" card sits over the panel's foot: keep the slider clear of it.
        await thumb.evaluate((el) => el.scrollIntoView({ block: 'center' }));
        // The first edit brings in the "Use this look on the rest of the Shoot?" card: wait for the layout to stop moving.
        let box = await thumb.boundingBox();
        for (let i = 0; i < 20; i++) {
          await page.waitForTimeout(150);
          const b = await thumb.boundingBox();
          if (Math.abs(b.x - box.x) + Math.abs(b.y - box.y) < 0.5) break;
          box = b;
        }
        const track = await thumb.locator('xpath=ancestor::*[contains(@class,"slider-root")][1]').boundingBox();
        const y = box.y + box.height / 2;
        let x = box.x + box.width / 2;
        await page.mouse.move(x, y);
        await page.mouse.down();
        // 1.5 s drag at ~60 Hz, sweeping a third of the track one way then back.
        const span = track.width / 3;
        const dir = x > track.x + track.width / 2 ? -1 : 1;
        const steps = 90;
        // Paced by the clock, not by sleeps, so a slow move doesn't stretch the drag.
        const t0 = Date.now();
        for (let i = 1; i <= steps; i++) {
          const t = i / steps;
          const off = (t < 0.5 ? t * 2 : 2 - t * 2) * span * dir;
          await page.mouse.move(x + off + (i % 2 ? 0.5 : 0), y);
          const wait = t0 + i * 16.7 - Date.now();
          if (wait > 0) await new Promise((r) => setTimeout(r, wait));
        }
        await page.mouse.up();
        const lastInput = await page.evaluate(() => performance.now());
        // Settled once a full-size render of the final value is on screen.
        const settled = await page
          .waitForFunction(
            () => {
              const D = window.__drag;
              const last = D.values[D.values.length - 1];
              return last && D.shown.some((s) => s.hue === last.v && s.edge >= 1536 && s.at > last.at);
            },
            null,
            { timeout: 15000 },
          )
          .then(() => true, () => false);
        await page.waitForTimeout(300);
        const D = await page.evaluate(() => ({ values: window.__drag.values, moves: window.__drag.moves, shown: window.__drag.shown }));
        const lastValue = D.values[D.values.length - 1];
        // Each frame's age: from the latest time the slider showed that value before the render went out.
        const ages = [];
        let dragFrames = 0;
        for (const s of D.shown) {
          // The value first showed up either as the slider's position or as this render going
          // out (the request can leave before the thumb repaints); the pointer move just before
          // that made it.
          const near = D.values.filter((x) => x.v === s.hue && Math.abs(x.at - s.sent) < 300).sort((a, b) => Math.abs(a.at - s.sent) - Math.abs(b.at - s.sent))[0];
          const appeared = Math.min(s.sent, near?.at ?? s.sent);
          const move = [...D.moves].reverse().find((t) => t <= appeared);
          if (move == null) continue;
          if (s.at <= lastInput) {
            ages.push(s.at - move);
            dragFrames++;
          }
        }
        const sharp = D.shown.find((s) => lastValue && s.hue === lastValue.v && s.edge >= 1536 && s.at > lastValue.at);
        const first = D.values[0];
        const dragMs = lastValue && first ? lastValue.at - first.at : 0;
        results.push({
          recipe: name,
          photo: id,
          drag: d,
          inputs: D.values.length,
          inputs_per_s: dragMs ? (D.values.length / dragMs) * 1000 : 0,
          frames: dragFrames,
          fps: dragMs ? (dragFrames / dragMs) * 1000 : 0,
          age_median: median(ages),
          age_p90: pct(ages, 0.9),
          settle: settled && sharp ? sharp.at - D.moves[D.moves.length - 1] : null,
          edges: [...new Set(D.shown.map((s) => s.edge))],
        });
        const r = results[results.length - 1];
        log(`${name} photo ${id} drag ${d + 1}: ${r.inputs} values (${r.inputs_per_s.toFixed(0)}/s), ${r.frames} frames (${r.fps.toFixed(1)}/s), age median ${fmt(r.age_median)} p90 ${fmt(r.age_p90)} ms, settle ${fmt(r.settle)} ms, edges ${r.edges.join('/')}`);
      }
    }
  }
} finally {
  await browser?.close();
  await server.close();
  bridge.kill();
}

function median(v) {
  return pct(v, 0.5);
}
function pct(v, p) {
  if (!v.length) return null;
  const s = [...v].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.floor(p * (s.length - 1) + 0.5))];
}
function fmt(n) {
  return n == null ? '-' : Math.round(n);
}

const summary = {};
for (const name of Object.keys(RECIPES)) {
  const rs = results.filter((r) => r.recipe === name);
  const col = (k) => rs.map((r) => r[k]).filter((x) => x != null);
  const stat = (k) => ({ median: Math.round(median(col(k))), min: Math.round(Math.min(...col(k))), max: Math.round(Math.max(...col(k))) });
  summary[name] = { runs: rs.length, age_median_ms: stat('age_median'), age_p90_ms: stat('age_p90'), fps: stat('fps'), settle_ms: stat('settle'), settle_missed: rs.filter((r) => r.settle == null).length };
}
const report = { label, at: new Date().toISOString(), cpus: (await import('node:os')).cpus().length, summary, runs: results };
const dir = new URL('../out/perf/', import.meta.url).pathname;
mkdirSync(dir, { recursive: true });
writeFileSync(join(dir, `drag-${label}.json`), JSON.stringify(report, null, 2));
console.log(JSON.stringify(summary, null, 2));
