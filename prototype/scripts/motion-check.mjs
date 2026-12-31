// Checks the app's small motion through the real UI (src/ui/motion.tsx; docs/design.md, Feedback and
// motion): a flag stamps on, its count ticks, the key's hint lights, the photo flies between grid and
// Loupe, sliders glide only when set for them, Import's Photos pop in, a finished step's tick draws,
// and with Reduce motion on none of it plays. With --clips it also records a short webm per moment.
//
//   node scripts/motion-check.mjs [--clips DIR]

import { createServer } from 'vite';
import { chromium } from 'playwright';
import { mkdirSync } from 'node:fs';

const at = process.argv.indexOf('--clips');
const clips = at > 0 ? process.argv[at + 1] : null;
if (clips) mkdirSync(clips, { recursive: true });

const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 5197, strictPort: false }, logLevel: 'error' });
await server.listen();
const base = `http://localhost:${server.httpServer.address().port}/?chrome=mac`;
const browser = await chromium.launch(process.env.PW_CHROMIUM ? { executablePath: process.env.PW_CHROMIUM } : {});
const fails = [];
const errors = [];
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) fails.push(what);
};

async function open(path, { name, reduced = false } = {}) {
  const ctx = await browser.newContext({
    viewport: { width: 1280, height: 800 },
    reducedMotion: reduced ? 'reduce' : 'no-preference',
    ...(clips && name ? { recordVideo: { dir: `${clips}/.raw-${name}`, size: { width: 1280, height: 800 } } } : {}),
  });
  const p = await ctx.newPage();
  p.on('pageerror', (e) => errors.push(`${path}: ${e.message}`));
  await p.goto(`${base}${path}`);
  // Note every class and data-zoom the motion sets, so a check can ask afterwards what played.
  await p.evaluate(() => {
    window.__seen = new Set();
    const note = (el) => {
      for (const c of ['stamp', 'tick-up', 'tick-down', 'echo', 'arrive', 'draw']) if (el.classList?.contains(c)) window.__seen.add(c);
    };
    new MutationObserver((ms) => {
      for (const m of ms) {
        if (m.type === 'attributes' && m.target === document.documentElement && document.documentElement.dataset.zoom) window.__seen.add(`zoom-${document.documentElement.dataset.zoom}`);
        if (m.type === 'attributes') note(m.target);
        m.addedNodes.forEach((n) => {
          if (n.nodeType !== 1) return;
          note(n);
          n.querySelectorAll?.('.stamp, .tick-up, .tick-down, .echo, .arrive, .draw').forEach(note);
        });
      }
    }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['class', 'data-zoom'] });
  });
  await p.waitForTimeout(1500);
  return { p, ctx, seen: async () => new Set(await p.evaluate(() => [...window.__seen])), reset: () => p.evaluate(() => window.__seen.clear()) };
}

async function close({ p, ctx }, name) {
  await ctx.close();
  if (clips && name) {
    const { execFileSync } = await import('node:child_process');
    const raw = await p.video().path();
    execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-i', raw, '-c:v', 'libvpx-vp9', '-b:v', '0', '-crf', '36', `${clips}/${name}.webm`]);
  }
}

// Flagging in the grid: the chip stamps on, the Picks count ticks, P's hint lights.
{
  const s = await open('#/cull', { name: 'flag' });
  await s.p.locator('.grid-v .tile').nth(2).click();
  await s.p.waitForTimeout(400);
  for (const k of ['p', 'p', 'x', 'p']) {
    await s.p.keyboard.press(k);
    await s.p.waitForTimeout(650);
  }
  const seen = await s.seen();
  check(seen.has('stamp'), 'a flag stamps its chip on');
  check(seen.has('tick-up') || seen.has('tick-down'), 'the flag counts tick');
  check(seen.has('echo'), "the pressed key's hint lights in the footer");
  await s.reset();
  await s.p.keyboard.press('z');
  await s.p.waitForTimeout(200);
  const lit = await s.p.evaluate(() => [...document.querySelectorAll('.echo')].map((e) => e.textContent ?? ''));
  check(lit.some((t) => t.includes('Pick')), 'Z lights the Pick hint');
  check(!lit.some((t) => t.includes('⌘')), 'plain Z does not light ⌘Z');
  const grid = s.p.locator('.grid-v');
  await s.p.mouse.move(10, 10);
  await grid.evaluate((el) => el.scrollTop = el.scrollHeight);
  await s.p.waitForTimeout(300);
  await s.reset();
  await grid.evaluate((el) => el.scrollTop = 0);
  await s.p.waitForTimeout(250);
  const back = await s.seen();
  check(!back.has('stamp') && !back.has('arrive'), 'scrolling back does not replay flags or arrivals');
  await close(s, 'flag');
}

// The Survey is a separate screen. A repeat Pick is silent, and the last key wins.
{
  const s = await open('#/moments', { name: 'survey' });
  const mark = s.p.locator('.burst-cell.focus figcaption .v-chip').first();
  await s.p.keyboard.press('z');
  await s.p.waitForTimeout(70);
  check(await mark.evaluate((el) => el.classList.contains('pick') && getComputedStyle(el).animationDuration === '0.15s'), 'Cull stamps the visible Pick');
  await s.p.waitForTimeout(240);
  await s.reset();
  await s.p.keyboard.press('z');
  await s.p.waitForTimeout(50);
  check(!(await s.seen()).has('echo') && !(await s.seen()).has('stamp'), 'Z on a Pick stays quiet');
  for (const key of ['x', 'u', 'z', 'x']) await s.p.keyboard.press(key);
  check((await mark.innerText()).includes('Reject') && (await s.p.locator('.view-foot').innerText()).includes('0 kept'), 'rapid changes leave the right mark and count');
  await close(s, 'survey');
}

// The photo grows from its tile into the Loupe and back.
{
  const s = await open('#/cull', { name: 'zoom' });
  const vt = await s.p.evaluate(() => typeof document.startViewTransition === 'function');
  await s.p.locator('.grid-v .tile').nth(7).click();
  await s.p.waitForTimeout(500);
  await s.p.keyboard.press('Enter');
  await s.p.waitForTimeout(900);
  check(await s.p.locator('[data-testid="loupe"]').isVisible(), 'Enter opens the Loupe');
  await s.p.keyboard.press('g');
  await s.p.waitForTimeout(900);
  const seen = await s.seen();
  check(!vt || (seen.has('zoom-in') && seen.has('zoom-out')), 'grid and Loupe swap with the photo zoom');
  await s.reset();
  await s.p.keyboard.press('Enter');
  await s.p.waitForTimeout(700);
  await s.reset();
  await s.p.keyboard.press('ArrowRight');
  await s.p.waitForTimeout(400);
  check(![...(await s.seen())].some((x) => x.startsWith('zoom')), 'photo to photo in the Loupe never animates');
  await close(s, 'zoom');
}

// Sliders glide when set for them and follow the pointer at once while dragged.
{
  const s = await open('#/edit/p3', { name: 'sliders' });
  const stage = s.p.getByTestId('edit-stage');
  await stage.locator('.stage-fit img').first().click();
  const zoom = () => stage.locator('.stage-fit > .photo').evaluate((el) => getComputedStyle(el).transform);
  await s.p.waitForFunction(() => document.querySelector('[data-testid="edit-stage"]').dataset.zoom === 'in', null, { timeout: 2500 });
  // On a busy host 250 ms of wall time can be only halfway through the zoom.
  await stage.locator('.stage-fit > .photo').evaluate((el) => Promise.allSettled(el.getAnimations().map((a) => a.finished)));
  const before = await zoom();
  await s.p.keyboard.down('Backslash');
  await s.p.waitForTimeout(80);
  check(await s.p.getByTestId('edit-head').getByText('Before', { exact: true }).isVisible() && !(await stage.getByText('Before').count()), 'Before sits in the header off the Photo');
  check(before !== 'none' && before === await zoom(), 'Before keeps zoom and pan');
  await s.p.keyboard.up('Backslash');
  const glide = await s.p.evaluate(() => {
    const w = document.querySelector('.slider-root span:has(> .slider-thumb)');
    return w ? getComputedStyle(w).transitionProperty : '';
  });
  check(/left/.test(glide), 'a slider set from outside glides');
  const root = s.p.locator('.slider-root').first();
  const box = await root.boundingBox();
  await s.p.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await s.p.mouse.down();
  check((await root.getAttribute('data-live')) != null, 'a dragged slider follows the pointer without the glide');
  await s.p.mouse.up();
  await s.p.waitForTimeout(600);
  await s.p.keyboard.press('Shift+A');
  await s.p.waitForTimeout(900);
  await s.p.keyboard.press('Meta+z');
  await s.p.waitForTimeout(900);
  await close(s, 'sliders');
}

// Import's Photos pop into the grid as they arrive.
{
  const s = await open('#/import', { name: 'import' });
  await s.p.getByRole('button', { name: /^Import \d+ photos/ }).click();
  await s.p.waitForTimeout(2600);
  check((await s.seen()).has('arrive'), "Import's Photos pop into the grid");
  await close(s, 'import');
}

// The 32px drawing needs a 32px slot, including when Sonner's CSS loads last.
{
  const s = await open('#/export');
  await s.p.getByTestId('export-start').click();
  const result = s.p.locator('[data-sonner-toast]').filter({ has: s.p.getByTestId('export-status') });
  await result.waitFor();
  const clean = await result.evaluate((el) => {
    const tray = el.querySelector('.saved-tray')?.getBoundingClientRect();
    const text = el.querySelector('[data-content]')?.getBoundingClientRect();
    return tray && text && tray.right + 4 <= text.left && el.querySelector('[data-testid="export-status"] [title]') && (el.innerText.match(/files? saved/g) ?? []).length === 1;
  });
  check(clean, 'Export shows one count, the folder and a clear check');
  await close(s);
}

// A cropped, quarter-turned original replaces an upright preview under zoom.
// Use fractional dimensions so rounding a layout pixel can't pass at 8x.
{
  const s = await open('#/cull');
  const error = await s.p.evaluate(async () => {
    const { ZoomPan } = await import('/src/ui/zoomPan.ts');
    const z = new ZoomPan();
    const stage = document.createElement('div');
    stage.style.cssText = 'position:fixed; inset:0; width:900px; height:600px';
    stage.innerHTML = '<div class="stage-fit" style="width:100%; height:100%"><div class="photo" style="width:899.5px"></div></div>';
    document.body.append(stage);
    z.stage = stage;
    z.set({ s: 8, x: -3100, y: -1850 });
    z.pointer = { clientX: 478, clientY: 301 };
    const photo = z.photo();
    const before = photo.getBoundingClientRect();
    const x = (478 - before.left) / before.width;
    const y = (301 - before.top) / before.height;
    z.originalReady([0, -0.5, 0.6, 0, 0.25, 0.7]);
    photo.style.cssText += '; width:333.33px; aspect-ratio:5/9';
    await new Promise(requestAnimationFrame);
    const after = photo.getBoundingClientRect();
    stage.remove();
    return Math.hypot(after.left + (0.7 - y) / 0.5 * after.width - 478, after.top + (x - 0.25) / 0.6 * after.height - 301);
  });
  check(error < 0.1, `original keeps detail under cursor at 8× (${error.toFixed(3)} px)`);
  await close(s);
}

// With Reduce motion on, none of it plays.
{
  const s = await open('#/cull', { reduced: true });
  await s.p.locator('.grid-v .tile').nth(2).click();
  await s.p.keyboard.press('p');
  await s.p.waitForTimeout(300);
  await s.p.keyboard.press('Enter');
  await s.p.waitForTimeout(500);
  const seen = await s.seen();
  check(!seen.has('echo') && ![...seen].some((x) => x.startsWith('zoom')), 'Reduce motion turns off key echo and the zoom');
  const d = await s.p.evaluate(() => {
    const el = document.createElement('span');
    el.className = 'chip pick stamp';
    document.body.append(el);
    return getComputedStyle(el).animationDuration;
  });
  check(d === '0.001s', 'Reduce motion cuts the stamp to nothing');
  const still = await s.p.evaluate(async () => {
    const probe = document.createElement('div');
    probe.innerHTML = '<div class="tile arrive" style="--i:24"></div><div class="empty-body"></div><div class="shimmer"></div><div class="spin-icon"></div><div class="zoom-sharpening"></div><div class="gp-dot wait"></div>';
    document.body.append(probe);
    const settled = () => [...probe.children].every((node) => {
      const style = getComputedStyle(node);
      return style.animationDelay === '0s' && style.opacity === '1' && !node.getAnimations().some((a) => a.playState === 'running' && a.effect.getTiming().iterations === Infinity);
    });
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const immediate = settled();
    await new Promise((resolve) => setTimeout(resolve, 500));
    return immediate && settled();
  });
  check(still, 'Reduce Motion leaves no delayed content or loops after two frames or 500 ms');
  await close(s);
}

check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
await browser.close();
await server.close();
if (clips) {
  const { rmSync, readdirSync } = await import('node:fs');
  for (const d of readdirSync(clips)) if (d.startsWith('.raw-')) rmSync(`${clips}/${d}`, { recursive: true });
}
process.exit(fails.length ? 1 : 0);
