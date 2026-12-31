// Open from an empty Library, edit, reopen a mixed set and export twice.
// PW_BROWSER=webkit node scripts/open-photos.mjs
import assert from 'node:assert/strict';
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { launchBrowser, ROOT, startBridge, startVite } from './harness.mjs';
import { scratchDir } from './scratch.mjs';

const tmp = scratchDir('open');
const folder = join(tmp, 'Weekend photos');
const library = join(tmp, 'library');
const shots = join(ROOT, 'prototype/out/shots');
const edited = join(folder, 'Edited');
mkdirSync(shots, { recursive: true });
mkdirSync(folder);
const originals = ['2017-06-15_DSC03868.jpg', '2017-06-15_DSC03890.jpg'].map((name, i) => {
  const file = join(folder, i ? 'Second.jpg' : 'First.jpg');
  copyFileSync(join(ROOT, 'fixtures/bench/edit/greg', name), file);
  return readFileSync(file);
});
const first = join(folder, 'First.jpg');
const { proc, url } = await startBridge({ library, port: 7843, env: { ARGUS_QUEUE: 'off', ARGUS_VOLUMES: join(tmp,'empty') } });
const vite = await startVite(5193, 7843);
const browser = await launchBrowser();
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, reducedMotion: 'reduce' });
  const test = id => page.getByTestId(id);
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  const shot = async name => {
    await page.evaluate(() => document.fonts.ready);
    await page.screenshot({ path: join(shots, 'open-' + name + '.png') });
  };
  const api = async (name, args = {}) => {
    const res = await fetch(url + '/api/' + name, { method: 'POST', body: JSON.stringify(args) });
    assert(res.ok, await res.clone().text());
    return res.json();
  };
  const camera = { folder: join(tmp, 'Camera exports'), shootFolder: true, format: 'original', toGoogle: true };
  await page.addInitScript(s => localStorage.setItem('argus-export', JSON.stringify(s)), camera);
  await page.goto('http://localhost:5193/?library=live&chrome=mac#/cull');
  await test('import-folder-empty').waitFor();
  await shot('import');
  assert.equal(await test('open-photos-empty').count(), 1);
  page.once('dialog', d => d.accept(first));
  await test('open-photos-empty').click();
  await test('edit-stage').waitFor();
  assert.equal((await api('photos')).length, 1);
  const id = (await api('photos'))[0].id;
  const slider = page.getByRole('slider', { name: 'Exposure', exact: true });
  await test('edit-stage').locator('img[src^="data:"]').first().waitFor();
  await slider.focus();
  await page.keyboard.press('ArrowRight');
  await page.waitForFunction(async id => {
    const res = await fetch('/api/read_recipe', { method: 'POST', body: JSON.stringify({ photo_id: id }) });
    return (await res.json())?.recipe?.global?.exposure > 0;
  }, id);
  await shot('single');
  await test('mode-switch').getByText('Library', { exact: true }).click();
  await test('nav-open-folder').waitFor();
  await shot('library');
  page.once('dialog', d => d.accept(folder));
  await test('nav-open-folder').click();
  await test('edit-stage').waitFor();
  await test('film-' + id).waitFor();
  assert.equal(await test('filmstrip').getByRole('button').count(), 2);
  await page.waitForFunction(() => [...document.querySelectorAll('.slider')].some(s => s.textContent.includes('Exposure') && /0\.0[1-9]|0\.[1-9]/.test(s.textContent)));
  await shot('pair');
  await test('mode-switch').getByText('Export', { exact: true }).click();
  await test('export-start').waitFor();
  assert.equal(await page.locator('.export-tile').count(), 2);
  assert.match(await page.locator('.ex-path').innerText(), /Weekend photos\/Edited/);
  await shot('export');
  const reveal = page.getByText('Open in Finder when done', { exact: true });
  await reveal.click();
  await reveal.click();
  for (const count of [2, 4]) {
    const completed = page.waitForResponse(r => r.url().endsWith('/api/run_export') &&
      r.request().method() === 'POST' && !r.request().postDataJSON().action);
    await test('export-start').click();
    assert((await completed).ok());
    await test('export-status').first().waitFor();
    await page.waitForFunction(() => !document.querySelector('[data-testid=export-start]')?.disabled);
    assert.equal(readdirSync(edited).filter(f => f.endsWith('.jpg')).length, count);
  }
  assert(existsSync(join(edited, 'First-2.jpg')));
  assert.notDeepEqual(readFileSync(join(edited, 'First.jpg')), originals[0]);
  assert.deepEqual(readFileSync(first), originals[0]);
  assert.deepEqual(readFileSync(join(folder, 'Second.jpg')), originals[1]);
  assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem('argus-export'))), camera);
  assert((await api('photos')).every(p => p.verdict === 'unflagged'));
  assert.deepEqual(errors, []);
  console.log('Open, edit, reopen, export twice. Originals, flags and camera defaults unchanged.');
} catch (error) {
  for (const p of browser.contexts().flatMap(c => c.pages())) {
    await p.screenshot({ path: join(shots, 'open-error.png') });
    console.error(p.url(), (await p.locator('body').innerText()).slice(-500));
  }
  throw error;
} finally {
  await browser.close();
  await vite.close();
  proc.kill();
}
