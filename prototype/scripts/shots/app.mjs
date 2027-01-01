// Smoke checks for the rest of the app: Shoots, Settings, the Queue, Work and Export, status bar, updates.
import { out, base, browser, running, page, shoot, settled, check, verdict } from './lib.mjs';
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

await check('smoke-settings-focus-follows-section', async () => {
  // Jumping to another section while Settings is open (⌘/, or a link like Library's
  // "Storage and backup…") moves focus to that section's item. It stayed on the old one,
  // which then wore a focus ring beside the selected item (2026-11-30 stress test).
  const { p, ctx } = await page('#/cull');
  await p.keyboard.press('Control+Comma');
  await p.getByTestId('settings').waitFor();
  await p.getByTestId('settings-general').click();
  await p.keyboard.press('Control+Slash');
  await p.locator('.set-h', { hasText: 'Shortcuts' }).waitFor();
  await p.waitForTimeout(100);
  const focused = await p.evaluate(() => document.activeElement?.getAttribute('data-testid'));
  if (focused !== 'settings-keys') throw new Error(`focus stayed on ${focused} after ⌘/ opened Shortcuts`);
  await ctx.close();
});

await check('smoke-combine-shoots', async () => {
  // ⇧-click selects a run of Shoots, right-click offers Combine, the dialog lists them.
  const { p, ctx } = await page('#/cull');
  await p.getByTestId('shoot-dinner').click({ modifiers: ['Shift'] });
  const picked = await p.locator('.nav-item.shoot.selected').count();
  if (picked !== 2) throw new Error(`⇧-click selected ${picked} Shoots`);
  await p.getByTestId('shoot-dinner').click({ button: 'right' });
  await p.getByTestId('shoot-combine').click();
  await p.getByTestId('merge-dialog').waitFor();
  const rows = await p.getByTestId('merge-list').locator('li').count();
  if (rows !== 2) throw new Error(`the dialog lists ${rows} Shoots`);
  if ((await p.getByTestId('merge-name').inputValue()) !== '2026-10-05_Birthday-Dinner') throw new Error('the earliest Shoot should keep its name');
  await p.screenshot({ path: `${out}smoke-combine-shoots.png` });
  await p.keyboard.press('Escape');
  await p.getByTestId('merge-dialog').waitFor({ state: 'hidden' });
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
  await p.keyboard.press('ControlOrMeta+Shift+e');
  await settled(p, 150, async () => {
    if (await p.locator('.export-tile.left-out').count()) throw new Error('⇧⌘E did not restore all Picks');
  });
  // Remove location really toggles, and the Estimate follows the Size (Greg 2026-11-02).
  await p.getByTestId('export-details').click();
  const loc = p.getByTestId('export-remove-location');
  const was = await loc.getAttribute('data-state');
  await loc.click();
  if ((await loc.getAttribute('data-state')) === was) throw new Error('Remove location did not toggle');
  await loc.click();
  const est = () => p.getByTestId('export-estimate').textContent();
  const full = await est();
  // A limit stands in for Quality, as Lightroom's Limit File Size To (Greg 2027-01-01).
  const quality = p.getByRole('slider', { name: 'Quality' });
  if (!full?.includes('15 MB') || (await quality.count())) throw new Error(`Export should start at full size under 15 MB: ${full}`);
  await p.getByTestId('export-max-mb').fill('8');
  await settled(p, 100, async () => {
    if (!(await est())?.includes('about 8 MB')) throw new Error(`The file-size limit did not reach the Estimate: ${await est()}`);
  });
  await p.locator('.ex-form').screenshot({ path: `${out}05j-export-file-size.png` });
  await p.getByTestId('export-limit-size').click();
  await quality.waitFor();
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
  if (!/Denoise DSC08290\.ARW/.test(text) || !/Waiting: the language model is answering/.test(text) || !/Suggestions · 2026-10-12_Tahoe/.test(text)) throw new Error(`The panel reads "${text}"`);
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
  const text = await line.getAttribute('title');
  if (!/^AI is using \d+% of the Mac/.test(text) || (await line.innerText()).trim()) throw new Error(`meter hint reads "${text}"`);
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
