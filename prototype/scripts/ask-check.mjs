// A job for an AI app against a real engine, both sides: this script plays the app through
// `argus tool` (its own process, as the connector is) while Chromium is the person in the
// window. Three styles offered, one chosen by key, the first three checked with a fix, saved,
// and taken back. Screenshots in out/shots/ask-*.png.
// Uses frames from outside Apr 2022-Apr 2024 only, so the screenshots can be shown to Greg.
//
//   node scripts/ask-check.mjs

import { execFile } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { benchLibrary, BIN, launchBrowser, startBridge, startVite } from './harness.mjs';

const out = new URL('../out/shots/', import.meta.url).pathname;
mkdirSync(out, { recursive: true });

const FRAMES = [
  ['2024-11-01_DSC07697.jpg', 'A1_room.jpg'],
  ['2024-06-04_DSC04396.jpg', 'A2_panel.jpg'],
  ['2026-06-13_DSC06956.jpg', 'A3_lobby.jpg'],
  ['../greg-hd/2025-12-28_DSC04634.jpg', 'A4_park.jpg'],
  ['2024-06-04_DSC04427.jpg', 'A5_hall.jpg'],
];
const library = benchLibrary('ask', '2026-11-01_Styles', FRAMES);
const { proc: serve } = await startBridge({ library, port: 7884, env: { ARGUS_QUEUE: 'off' } });
/** A call by the AI app. */
const ai = async (tool, args) => {
  const call = ['tool', tool, JSON.stringify(args), '--library', library, '--out', join(library, 'cache/ask.jpg')];
  return JSON.parse((await promisify(execFile)(BIN, call, { env: { ...process.env, ARGUS_QUEUE: 'off' }, maxBuffer: 1e8 })).stdout);
};
const window_ = (cmd, args = {}) => fetch(`http://127.0.0.1:7884/api/${cmd}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(args) }).then((r) => r.json());
const server = await startVite(5204, 7884);
const browser = await launchBrowser();
const errors = [];
let ok = true;
const check = (cond, what) => {
  console.log(`${cond ? 'ok  ' : 'FAIL'} ${what}`);
  ok &&= !!cond;
};
try {
  const p = await (await browser.newContext({ viewport: { width: 1500, height: 940 } })).newPage();
  p.on('pageerror', (e) => errors.push(e.message));
  const shot = (name) => p.screenshot({ path: `${out}ask-${name}.png` });
  /** Every picture on the Ask screen drawn by the engine, not the dimmed stand-in. */
  const drawn = () => p.waitForFunction(() => document.querySelector('img.ask-photo') && !document.querySelector('img.ask-photo.drawing'), null, { timeout: 60000 });

  const ids = (await window_('photos')).map((x) => x.id);
  const shown = ids.slice(0, 3);
  await ai('start_brief', { photo_ids: ids, note: 'Warm, but keep skin natural.' });
  await p.goto('http://localhost:5204/?library=live#/cull');
  await p.getByTestId('status-ai').waitFor();
  // The plan_first Rule: every AI Draft says what leads, where the light comes from, what goes quiet.
  const plan = { leads: 'the people', light_from: 'the low sun, left', quiet: ['the bright sky'], feel: 'a warm evening' };
  const style = (name, note, set) => ({ photo_ids: shown, name, note, set, plan });
  await ai('save_draft', { drafts: [
    style('Natural', 'True to the day\nFaces a little brighter', { exposure: 0.2, shadows: 15 }),
    style('Harbor', 'Cool and deep\nDark edges\nMuted color', { exposure: -0.5, temp: -18, contrast: 20, saturation: -15 }),
    style('Silver', 'Black and white\nHard shadows', { saturation: -100, contrast: 35 }),
  ] });
  const asked = await ai('ask_person', { photo_ids: shown, edits: ['Natural', 'Harbor', 'Silver'], suggested: 'Harbor', note: 'The cool one suits the evening.' });
  check(asked.alike.length === 0, `no two styles look alike (${JSON.stringify(asked.alike)})`);
  // The window was in front, so it says so and waits for the person to look.
  await p.getByRole('button', { name: 'Look' }).click();
  await p.getByTestId('ask-choose').waitFor();
  await drawn();
  await shot('choose');
  await p.keyboard.press('b');
  await p.keyboard.press('Enter');
  const answer = await ai('read_answer', { ask_id: asked.ask_id, wait: 10 });
  check(answer.choice === 'Harbor', `the app reads the choice (${JSON.stringify(answer)})`);

  await ai('inspect_edit', { photo_ids: shown, edit: 'Harbor' });
  const finished = await ai('ask_person', { photo_ids: shown, edits: ['Harbor'] });
  await p.getByRole('button', { name: 'Look' }).click();
  await p.getByTestId('ask-check').waitFor();
  await drawn();
  await shot('check');
  await p.getByTestId(`ask-fix-${shown[1]}`).click();
  await p.keyboard.type('Lift the face');
  await p.getByTestId('ask-finish').click();
  const fixes = (await ai('read_answer', { ask_id: finished.ask_id, wait: 10 })).fixes;
  check(fixes[shown[1]] === 'Lift the face', `the app reads the fix (${JSON.stringify(fixes)})`);

  await ai('commit_drafts', { drafts: [{ photo_ids: shown, name: 'Harbor' }], apply: true });
  const cool = async () => (await Promise.all(shown.map((id) => window_('read_recipe', { photo_id: id })))).filter((e) => e?.recipe?.global?.temp === -18).length;
  check((await cool()) === 3, 'the chosen edit is saved on all 3');
  await p.getByTestId('status-ai').click();
  await p.getByTestId('ai-work-log').getByText('Saved the edits of 3 Photos').waitFor();
  await p.getByTestId('ai-work-panel').evaluate((el) => Promise.all(el.getAnimations().map((a) => a.finished)));
  await shot('working');
  await p.getByTestId('ai-work-undo').click();
  await p.getByTestId('status-ai').waitFor({ state: 'detached' });
  check((await cool()) === 0, 'Undo all takes the edits off');
  check(errors.length === 0, `no page errors ${errors.join(' | ')}`);
} finally {
  await browser.close();
  await server.close();
  serve.kill();
}
console.log(`shots in ${out}ask-*.png`);
process.exit(ok ? 0 : 1);
