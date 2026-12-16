// WebKit + local engine. Generated JPEGs, disposable Library, simulated clipboard,
// no access to a real photo collection or destination. Run after building the fast CLI.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdirSync, readdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createServer } from 'vite';
import { webkit } from 'playwright';
import { scratchDir } from './scratch.mjs';

const root = scratchDir('review');
const port = 8100 + Math.floor(Math.random() * 500);
const target = 'http://127.0.0.1:' + port;
const bridge = spawn(process.env.ARGUS_BIN ?? '../target/fast/argus', ['serve', '--library', join(root, 'lib'), '--port', String(port)], {
  env: { ...process.env, ARGUS_QUEUE: 'off' }, stdio: ['ignore', 'ignore', 'inherit'],
});
async function api(name, args = {}) {
  const response = await fetch(target + '/api/' + name, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(args) });
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname,
  server: { port: 5263, strictPort: true, proxy: { '/api': target, '/previews': target } }, logLevel: 'error' });
let browser;
try {
  for (let attempt = 0; ; attempt++) {
    try { await api('list_shoots'); break; }
    catch (e) {
      if (attempt >= 100 || bridge.exitCode != null) throw e;
      await new Promise((r) => setTimeout(r, 100));
    }
  }
  await server.listen();
  browser = await webkit.launch();
  const page = await browser.newPage({ viewport: { width: 1450, height: 950 } });
  const errors = [];
  page.on('pageerror', (err) => errors.push(err.message));
  page.setDefaultTimeout(10000);
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'clipboard', { value: {
      writeText: async (s) => { window.selectionText = s; },
      readText: async () => window.selectionText,
    } });
  });
  const bytes = await page.evaluate(() => {
    const c = document.createElement('canvas');
    c.width = 900;
    c.height = 600;
    const g = c.getContext('2d');
    const gradient = g.createLinearGradient(0, 0, 900, 600);
    gradient.addColorStop(0, '#b58532');
    gradient.addColorStop(1, '#144d82');
    g.fillStyle = gradient;
    g.fillRect(0, 0, 900, 600);
    return c.toDataURL('image/jpeg').split(',')[1];
  });
  for (const [folder, count] of [['first', 56], ['second', 39]]) {
    const dir = join(root, folder);
    mkdirSync(dir);
    for (let i = 0; i < count; i++) {
      const name = folder + i + '.jpg';
      writeFileSync(join(dir, name), Buffer.concat([Buffer.from(bytes, 'base64'), Buffer.from(name)]));
    }
    await api('import_folder', { folder: dir });
  }
  const ids = (await api('photos')).map((p) => p.id).reverse();
  assert.equal(ids.length, 95);
  const id = ids[0];
  const crop = { x: 0.1754, y: 0, w: 0.5332, h: 1, angle: 0 };
  await api('edit', { photo_id: id, recipe: { crop, global: { exposure: 0.2 } } });
  const selected = await api('review_selection', { photo_ids: ids });
  const pair = await api('review_selection', { selection: selected.selection, numbers: [1, 95] });
  // Build the module graph before timing a browser interaction on a cold server.
  await server.warmupRequest('/src/main.tsx');
  await server.waitForRequestsIdle();
  await page.goto('http://localhost:5263/?library=live#/cull');
  await page.locator('.tile').first().waitFor();
  const command = async (label) => {
    await page.keyboard.press('ControlOrMeta+k');
    await page.getByText(label, { exact: true }).first().click();
  };
  await page.evaluate((s) => { window.selectionText = s; }, pair.selection);
  await command('Open selection from clipboard');
  await page.getByTestId('survey-grid').waitFor();
  assert.deepEqual(await page.locator('figure.burst-cell').evaluateAll((els) => els.map((e) => Number(e.dataset.testid.split('-')[1]))), pair.photo_ids);
  await page.evaluate(() => { window.selectionText = ''; });
  await command('Copy selection for assistant');
  await page.waitForFunction(() => !!window.selectionText);
  assert.equal(await page.evaluate(() => window.selectionText), pair.selection);
  console.log('95 ordered frames, two Shoots, return pair and copy from Survey passed');
  const saved = page.waitForResponse((r) => r.url().endsWith('/api/read_recipe'));
  await page.evaluate((n) => { location.hash = '#/edit/' + n; }, id);
  const thumb = page.getByRole('slider', { name: 'Exposure', exact: true });
  await thumb.waitFor();
  await (await saved).finished();
  await page.waitForFunction((el) => Number(el.getAttribute('aria-valuenow')) !== 0, await thumb.elementHandle());
  const before = await api('read_recipe', { photo_id: id });
  await thumb.focus();
  await page.keyboard.press('ArrowRight');
  await api('edit_recipe', { photo_ids: [id], expected: { [id]: before.revision }, set: { exposure: 1.2 } });
  await page.getByText('Unsaved draft', { exact: true }).waitFor();
  await page.getByText('Compare saved edit', { exact: true }).click();
  await page.getByText('Use saved edit', { exact: true }).click();
  assert.equal((await api('read_recipe', { photo_id: id })).recipe.global.exposure, 1.2);
  await page.getByRole('tab', { name: 'History' }).click();
  await page.locator('button.version').last().click();
  await page.getByTestId('version-preview').waitFor();
  assert.equal((await api('list_versions', { photo_id: id })).length, 2);
  console.log('concurrent slider and assistant save, compare and read-only History passed');
  // Exercise the actual handle component with engine transforms, including WebKit zoom.
  for (const turns of [0, 1, 2, 3]) {
    const frame = await api('render_photo', { photo_id: id, recipe: { crop: { ...crop, turns, angle: turns ? 7 : 0 } } });
    const [a,b,c,d,x,y] = frame.to_original;
    const point = { x: a * 0.5 + c * 0.5 + x, y: b * 0.5 + d * 0.5 + y };
    if (!turns) assert.ok(Math.abs(point.x - 0.442) < 0.0001);
    await page.evaluate(async ({matrix, point}) => {
      const dep = (n) => performance.getEntriesByType('resource').find((r) => r.name.includes('/deps/' + n + '.js')).name;
      const { createElement } = (await import(dep('react'))).default;
      const { createRoot } = (await import(dep('react-dom_client'))).default;
      const { MaskHandles } = await import('/src/ui/MaskHandles.tsx');
      const el = document.createElement('div');
      document.getElementById('review-test')?.remove();
      el.id = 'review-test';
      el.style.cssText = 'position: fixed; top: 80px; left: 80px; width: 400px; height: 400px; transform-origin: top left; transform: scale(1.5); z-index: 9999';
      document.body.append(el);
      window.placed = null;
      createRoot(el).render(createElement(MaskHandles, { matrix, mask: { kind: 'radial', ...point, rx: 0.1, ry: 0.08 }, onChange: (m) => { window.placed = m; } }));
    }, { matrix: frame.to_original, point });
    const handle = page.locator('#review-test .handle[title="Move"]');
    const rect = await handle.boundingBox();
    assert.ok(Math.abs(rect.x + rect.width / 2 - 380) < 2 && Math.abs(rect.y + rect.height / 2 - 380) < 2);
    await page.mouse.move(380,380);
    await page.mouse.down();
    await page.mouse.move(320,440);
    await page.mouse.up();
    const placed = await page.evaluate(() => window.placed);
    assert.ok(Math.abs(placed.x - (a * 0.4 + c * 0.6 + x)) < 0.002 && Math.abs(placed.y - (b * 0.4 + d * 0.6 + y)) < 0.002);
  }
  assert.deepEqual(errors, []);
  console.log('zoomed handle placement across all four turns passed');

  await page.evaluate(() => document.getElementById('review-test')?.remove());
  // A real Export with one correction. Navigating through Edit must not
  // widen the selection, and the numbered rerun must only write the missing file.
  const destination = join(root, 'export');
  const subset = ids.slice(0, 3);
  await page.evaluate(({ subset, destination }) => {
    localStorage.setItem('argus-export', JSON.stringify({ folder: destination, shootFolder: false, naming: 'sequence' }));
    location.hash = '#/export/sel/' + subset.join(',');
  }, { subset, destination });
  const tile = (i) => page.getByTestId('export-' + subset[i]);
  await tile(1).click();
  await page.keyboard.press('Backspace');
  await page.waitForFunction(id => document.querySelector('[data-testid="export-' + id + '"]')?.getAttribute('aria-pressed') === 'false', subset[1]);
  await tile(0).dblclick();
  await page.getByTestId('mode-export').click();
  await tile(1).waitFor();
  assert.equal(await tile(1).getAttribute('aria-pressed'), 'false');
  assert.deepEqual(await page.locator('.export-tile').evaluateAll(els => els.map(e => Number(e.dataset.testid.split('-')[1]))), subset);
  assert.match(await page.getByTestId('export-start').innerText(), /Export 2/);
  await tile(2).focus();
  await page.keyboard.press('ControlOrMeta+3');
  await page.waitForFunction(id => location.hash === '#/edit/' + id, subset[2]);
  await page.getByRole('tab', { name: 'History' }).waitFor();
  await page.keyboard.press('ControlOrMeta+4');
  await tile(1).waitFor();
  assert.equal(await tile(1).getAttribute('aria-pressed'), 'false');
  assert.match(await tile(2).getAttribute('class'), /focus/);
  await page.keyboard.press('ControlOrMeta+4');
  await page.keyboard.press('ControlOrMeta+e');
  assert.equal(new URL(page.url()).hash, '#/export/sel/' + subset.join(','));
  assert.equal(await tile(1).getAttribute('aria-pressed'), 'false');
  await page.getByTestId('export-start').click();
  const check = page.getByTestId('export-changes');
  await check.waitFor();
  assert.equal(readdirSync(destination).length, 2);
  await check.click();
  await page.getByText('All files match', { exact: true }).waitFor();
  const missing = readdirSync(destination).find(f => f.endsWith('_002.jpg'));
  unlinkSync(join(destination, missing));
  await check.click();
  await page.getByText('Export 1 change', { exact: true }).waitFor();
  assert.equal(await tile(2).getByText('to export').count(), 1);
  if (process.env.REPEAT_SHOT) await page.screenshot({ path: process.env.REPEAT_SHOT });
  await check.click();
  await page.getByText('Check for changes', { exact: true }).waitFor();
  assert.equal(readdirSync(destination).length, 2);
  assert.ok(readdirSync(destination).includes(missing));
  await page.getByTestId('export-all-picks').click();
  await page.waitForFunction(() => location.hash === '#/export');
  console.log('Export kept order, exclusions and focus, and re-created just the missing output');

  const extra = join(root, 'third');
  mkdirSync(extra);
  for (let i = 0; i < 20; i++) {
    writeFileSync(join(extra, i + '.jpg'), Buffer.concat([Buffer.from(bytes, 'base64'), Buffer.from('extra' + i)]));
  }
  await api('import_folder', { folder: extra });
  const all = (await api('photos')).map(p => p.id);
  assert.equal(all.length, 115);
  const reviewed = await api('review_selection', { photo_ids: all });
  const large = await api('export_plan', { photo_ids: all, expected: reviewed.revisions,
    export: { folder: join(root, 'other') }, verify: true });
  assert.deepEqual(large.changes, all);
  console.log('115-photo preflight preserves the complete requested order');

  // Fake just the destination receipt. This test never asks Photos to send anything.
  const uncertain = ['/out/one.jpg', '/out/two.jpg'];
  const delivery = { id: 731, kind: 'send_photos', status: 'failed',
    args: { to: 'apple_photos', album: 'Test album', uncertain, remaining: [...uncertain, '/out/three.jpg'] } };
  await page.route('**/api/list_jobs', (route) => {
    const args = route.request().postDataJSON();
    return args.kind === 'send_photos' && args.status === 'failed'
      ? route.fulfill({ json: [delivery] }) : route.continue();
  });
  let request;
  await page.route('**/api/reconcile_delivery', (route) => {
    request = route.request().postDataJSON();
    return route.fulfill({ json: { queued: delivery.id } });
  });
  await page.goto('http://localhost:5263/?library=live#/work');
  const receipt = page.getByTestId('delivery-check');
  await receipt.waitFor();
  assert.ok(await receipt.getByRole('button', { name: 'Send 3 remaining' }).isDisabled());
  await receipt.getByRole('checkbox', { name: 'one.jpg' }).click();
  assert.equal(request, undefined);
  await receipt.getByRole('checkbox', { name: 'I checked Apple Photos' }).click();
  if (process.env.REVIEW_SHOT) await page.screenshot({ path: process.env.REVIEW_SHOT });
  const response = page.waitForResponse('**/api/reconcile_delivery');
  await receipt.getByRole('button', { name: 'Send 2 remaining' }).click();
  await response;
  assert.deepEqual(request, { job_id: delivery.id, uncertain, accepted: [uncertain[0]] });
  assert.deepEqual(errors, []);
  console.log('Work requires a destination check and confirms the exact files that arrived');

  // Only two Picks still need attention. One has a saved edit plus a newer draft.
  const shoot = (await api('list_shoots')).at(-1).id;
  const picked = (await api('photos', { shoot_id: shoot })).slice(0, 3).map(p => p.id);
  await api('set_verdict', { photo_ids: picked, verdict: 'pick' });
  await api('edit_recipe', { photo_ids: picked.slice(0, 2), set: { exposure: 0.3 } });
  const current = await api('review_selection', { picks_of: shoot });
  await api('propose_edits', { expected: current.revisions, edits: [{ photo_id: picked[1], set: { exposure: 0.4 } }] });
  await page.evaluate(id => sessionStorage.setItem('argus:shoot', String(id)), shoot);
  await page.goto('http://localhost:5263/?library=live&takeover=1#/cull');
  await page.locator('.tile').first().waitFor();
  await command('Copy Picks for assistant');
  await page.waitForFunction(() => !!window.selectionText);
  const copied = await page.evaluate(() => window.selectionText);
  assert.ok(copied.length < 70);
  const handoff = await api('review_selection', { selection: copied });
  assert.equal(handoff.picks_of, shoot);
  assert.deepEqual(handoff.photo_ids, picked);
  await command('Take over remaining Picks');
  await page.getByTestId('survey-grid').waitFor();
  assert.deepEqual(await page.locator('figure.burst-cell').evaluateAll(els => els.map(e => Number(e.dataset.testid.split('-')[1]))), picked.slice(1));
  await api('set_verdict', { photo_ids: [picked[2]], verdict: 'reject', as: 'person' });
  await assert.rejects(api('review_selection', { selection: copied }), /Picks changed/);
  await command('Take over remaining Picks');
  await page.waitForFunction(id => location.hash === '#/edit/' + id, picked[1]);
  assert.deepEqual(errors, []);
  console.log('Copy Picks preserved Shoot scope and takeover opened only remaining Picks in Survey and Edit');
} finally {
  await browser?.close();
  await server.close();
  bridge.kill();
}
