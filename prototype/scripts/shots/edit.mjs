// Smoke checks for Edit: keys, Looks, Paste and Sync, Presets, Suggestions, crop and zoom.
import { out, page, settled, check, shot, applyPresetTab } from './lib.mjs';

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

// Cull from Edit, as in Lightroom's Develop (Greg, 2026-12-12): Z Picks, X Rejects, U clears, and a
// right-click on the photo or filmstrip does the same. Rejecting a Pick moves on to the next Pick.
await check('smoke-edit-cull', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await p.getByTestId('edit-stage').waitFor();
  const at = () => p.evaluate(() => location.hash);
  // p15 is a Pick in the dummy Library.
  await p.getByTestId('pick-row-p15').waitFor({ timeout: 3000 });
  await p.keyboard.press('x');
  await p.getByText(/Rejected .*⌘Z undoes it/).first().waitFor({ timeout: 3000 });
  await settled(p, 300, async () => {
    if (await p.getByTestId('pick-row-p15').count()) throw new Error('p15 stayed in the Picks rail after X');
    if ((await at()) === '#/edit/p15') throw new Error('Rejecting the open Pick did not move on to the next Pick');
  });
  // Right-click the photo: the flag menu, and Reject from it.
  const here = (await at()).replace('#/edit/', '');
  await p.getByTestId('edit-stage').click({ button: 'right' });
  await p.getByTestId('flag-menu').waitFor({ timeout: 3000 });
  await p.screenshot({ path: `${out}/edit-flag-menu.png` });
  await p.getByTestId('flag-menu-reject').click();
  await settled(p, 300, async () => {
    if (await p.getByTestId(`pick-row-${here}`).count()) throw new Error(`${here} stayed a Pick after Reject from the menu`);
  });
  // ⌘Z brings it back.
  await p.keyboard.press(process.platform === 'darwin' ? 'Meta+z' : 'Control+z');
  await p.getByTestId(`pick-row-${here}`).waitFor({ timeout: 3000 });
  // Z on a Photo that isn't a Pick Picks it.
  await p.evaluate(() => (location.hash = '#/edit/p15'));
  await p.getByTestId('edit-stage').waitFor();
  await p.keyboard.press('z');
  await p.getByText(/Picked .*⌘Z undoes it/).first().waitFor({ timeout: 3000 });
  await p.getByTestId('pick-row-p15').waitFor({ timeout: 3000 });
  await p.locator('[data-testid^="pick-row-"]:visible, [data-testid^="film-"]:visible').first().click({ button: 'right' });
  await p.getByTestId('flag-menu-pick').waitFor({ timeout: 3000 });
  await p.keyboard.press('Escape');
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

await check('smoke-edit-v2-recommended-fixes-people-crop', async () => {
  const { p, ctx } = await page('#/edit/p15');
  // A Look from Presets (Edit's Recommended row moved there, Greg 2026-10-22), then a fix that toggles.
  const temp = async () => Number((await p.locator('.slider', { hasText: 'Temp' }).first().locator('.val').textContent()).replace('−', '-'));
  const t0 = await temp();
  await applyPresetTab(p, 'warm-film', 'Film');
  if ((await temp()) !== t0 + 6) throw new Error(`Warm film should add 6 to temp ${t0}, got ${await temp()}`);
  await applyPresetTab(p, 'natural', 'Essentials');
  if ((await temp()) !== t0) throw new Error(`switching Looks left temp ${await temp()}, was ${t0}`);
  if ((await p.getByTestId('edit-helpers').count()) && (await p.getByTestId('edit-helpers').getAttribute('aria-expanded')) === 'false') await p.getByTestId('edit-helpers').click();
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
  const off = seg.getByRole('radio', { name: 'No lens corrections', exact: false });
  if ((await off.getAttribute('data-state')) !== 'on') throw new Error('Lens corrections should start Off');
  await seg.getByText('As camera', { exact: true }).click();
  await p.waitForTimeout(150);
  await optics.scrollIntoViewIfNeeded();
  await p.screenshot({ path: `${out}smoke-lens-corrections.png` });
  // ⌘Z puts it back.
  await p.keyboard.press('Control+z');
  await settled(p, 150, async () => {
    if ((await off.getAttribute('data-state')) !== 'on') throw new Error('Undo should put Lens corrections back to Off');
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

// History: clicking an older Version restores it as a new Version, which ⌘Z takes back.
await check('smoke-history-restore-and-undo', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await p.getByRole('tab', { name: 'Presets' }).click();
  await p.getByTestId('section-presets-Black and white').locator('.dev-section-toggle').click();
  await p.getByTestId('preset-bw-contrast').click();
  await settled(p, 200, async () => {
    if ((await p.locator('.preset.on').count()) !== 1) throw new Error('the preset did not apply');
  });
  const amount = p.getByTestId('preset-amount');
  const val = async () => Number(await amount.locator('.val').textContent());
  await amount.getByRole('slider').focus();
  await p.keyboard.press('PageDown');
  await settled(p, 200, async () => {
    if ((await val()) >= 100) throw new Error('the Amount did not go down');
  });
  const lowered = await val();
  await p.getByRole('tab', { name: 'History' }).click();
  const versions = p.locator('button.version');
  const before = await versions.count();
  await versions.last().click();
  await p.getByTestId('version-preview').waitFor();
  if (await versions.count() !== before) throw new Error('preview wrote a Version');
  await p.getByTestId('restore-version').click();
  await settled(p, 200, async () => {
    if (!/Restored v1/.test((await versions.first().textContent()) ?? '')) throw new Error('the newest Version is not "Restored v1"');
  });
  await p.getByRole('tab', { name: 'Presets' }).click();
  await settled(p, 200, async () => {
    if ((await val()) !== 100) throw new Error(`restoring v1 left the Amount at ${await val()}`);
  });
  await p.keyboard.press('ControlOrMeta+z');
  await settled(p, 200, async () => {
    if ((await val()) !== lowered) throw new Error(`Undo put the Amount at ${await val()}, not ${lowered}`);
  });
  await ctx.close();
});

await check('smoke-suggestions-preview-accept-undo', async () => {
  const { p, ctx } = await page('#/edit/p15');
  if ((await p.getByTestId('edit-helpers').count()) && (await p.getByTestId('edit-helpers').getAttribute('aria-expanded')) === 'false') await p.getByTestId('edit-helpers').click();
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

// Lightroom zoom and pan (ui/zoomPan.ts). Trackpad pinch is a synthetic ctrl+wheel
// (Chromium) and gesture events (WebKit, the Mac app); the Mac thread checks a real one.
await check('smoke-zoom-pan', async () => {
  const { p, ctx } = await page('#/edit/p15');
  const sel = '[data-testid=edit-stage] .stage-fit > .photo';
  const readout = async () => (await p.getByTestId('zoom-readout').textContent()).trim();
  const rect = () => p.locator(sel).evaluate((el) => { const r = el.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; });
  // Settled = the beat a Space tap or click takes to land, then the photo still for 200 ms. The beat
  // alone read the crop box mid-zoom on a loaded box (ui-gate 2026-12-12: "crop moved -267px while
  // zoomed, wanted 60").
  const settle = async () => {
    await p.waitForTimeout(320);
    await p.waitForFunction(
      (sel) => {
        const r = document.querySelector(sel)?.getBoundingClientRect();
        if (!r) return false;
        const k = `${r.left},${r.top},${r.width},${r.height}`;
        const now = performance.now();
        if (window.__settleKey !== k) return ((window.__settleKey = k), (window.__settleAt = now), false);
        return now - window.__settleAt > 200;
      },
      sel,
      { polling: 50, timeout: 10000 },
    );
  };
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
  await settled(p, 0, async () => {
    if ((await readout()) !== 'Fit') throw new Error('Fit did not land');
  });
  await p.keyboard.press('Space');
  // Read the crop box only once the zoom has landed: on a loaded box Space's zoom can arrive after
  // the beat (ui-gate 2026-12-12: "crop moved -754px while zoomed, wanted 60").
  await settled(p, 0, async () => {
    if ((await readout()) !== '100%') throw new Error(`Space from Fit left ${await readout()}`);
  });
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

// Deep mode (Greg, 2026-12-30): D in Edit opens the Layers panel in the filmstrip's place;
// a Layer hides with its eye, takes a blend mode and opacity, and Esc leaves Deep mode
// before it leaves Edit.
const deepWithLayers = async (p) => {
  await p.getByTestId('edit-stage').waitFor();
  await p.keyboard.press('d');
  await p.getByTestId('layers-panel').waitFor();
  await p.getByTestId('mask-new-sky').click();
  await p.getByTestId('mask-new-radial').click();
};
shot('edit-deep', '#/edit/p15', { act: deepWithLayers });
await check('smoke-edit-deep', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await deepWithLayers(p);
  if (await p.locator('.filmstrip').count()) throw new Error('the filmstrip stayed in Deep mode');
  const rows = p.locator('[data-testid^="layer-"][role="option"]');
  await settled(p, 200, async () => {
    if ((await rows.count()) !== 2) throw new Error(`wanted 2 Layers, saw ${await rows.count()}`);
  });
  // Top of the list is the last Layer added (Radial), as in Photoshop.
  if (!/Radial/.test(await rows.first().innerText())) throw new Error('the newest Layer is not on top');
  await rows.nth(1).getByRole('button', { name: /^Hide/ }).click();
  await settled(p, 200, async () => {
    if (!(await rows.nth(1).getAttribute('class')).includes('off')) throw new Error('the eye did not hide the Layer');
  });
  await rows.first().click();
  await p.getByRole('combobox', { name: 'Blend mode' }).click();
  await p.getByRole('option', { name: 'Soft Light' }).click();
  await settled(p, 200, async () => {
    if (!/Soft/.test(await rows.first().innerText())) throw new Error('the blend mode did not show on the Layer');
  });
  // Deep mode carries the rest of Lightroom's local sliders.
  for (const name of ['Clarity', 'Dehaze', 'Whites']) {
    if (!(await p.getByRole('slider', { name }).count())) throw new Error(`no ${name} slider on the Layer`);
  }
  await p.keyboard.press('Escape');
  await settled(p, 300, async () => {
    if (await p.getByTestId('layers-panel').count()) throw new Error('Esc did not leave Deep mode');
    if (!(await p.evaluate(() => location.hash)).startsWith('#/edit')) throw new Error('Esc left Edit too');
  });
  await ctx.close();
});
await check('smoke-edit-refine-edge', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await deepWithLayers(p);
  const feather = p.getByTestId('refine-edge').getByRole('slider', { name: 'Edge feather' });
  await feather.focus();
  for (let i = 0; i < 5; i++) await p.keyboard.press('ArrowRight');
  await settled(p, 200, async () => {
    const v = Number(await feather.getAttribute('aria-valuenow'));
    if (!(v > 0)) throw new Error(`Feather did not move: ${v}`);
  });
  await p.keyboard.press('Escape');
  if (await p.getByTestId('refine-edge').count()) throw new Error('Refine edge stayed after leaving Deep mode');
  await ctx.close();
});

// Dodge & Burn in Deep mode: one click adds the pair in a group, and every stroke paints
// into the selected Layer instead of making a new one.
await check('smoke-edit-each-person', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await p.getByTestId('edit-stage').waitFor();
  await p.keyboard.press('d');
  await p.getByTestId('layer-each-person').click();
  const rows = p.locator('[data-testid^="layer-"][role="option"]');
  await settled(p, 200, async () => {
    const names = await rows.allInnerTexts();
    if (!names.length || !names.every((n) => /Person \d/.test(n))) throw new Error(`wanted a Layer per person, saw ${JSON.stringify(names)}`);
  });
  if (!(await p.getByTestId('layer-each-person').isDisabled())) throw new Error('A Layer per person stayed on after adding them');
  await ctx.close();
});
await check('smoke-edit-dodge-burn', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await p.getByTestId('edit-stage').waitFor();
  await p.keyboard.press('d');
  await p.getByTestId('layer-dodge-burn').click();
  const rows = p.locator('[data-testid^="layer-"][role="option"]');
  await settled(p, 200, async () => {
    if ((await rows.count()) !== 2) throw new Error(`wanted Dodge and Burn, saw ${await rows.count()} Layers`);
    if (!(await p.getByTestId('layer-group-Dodge & Burn').count())) throw new Error('no Dodge & Burn group');
  });
  const box = await p.getByTestId('edit-stage').locator('img').first().boundingBox();
  for (const y of [0.4, 0.6]) {
    await p.mouse.move(box.x + box.width * 0.3, box.y + box.height * y);
    await p.mouse.down();
    await p.mouse.move(box.x + box.width * 0.5, box.y + box.height * y, { steps: 8 });
    await p.mouse.up();
  }
  await settled(p, 300, async () => {
    if ((await rows.count()) !== 2) throw new Error(`strokes made new Layers: ${await rows.count()}`);
    if (!/Dodge/.test(await rows.first().innerText())) throw new Error('Dodge is not on top');
  });
  if (!(await p.getByTestId('mask-new-brush').innerText()).includes('Painting')) throw new Error('the brush stopped after a stroke');
  await p.getByRole('tab', { name: /History/ }).click();
  await p.getByRole('button', { name: /Show all/ }).click();
  await settled(p, 300, async () => {
    const painted = await p.getByText('Painted on Dodge').count();
    if (painted !== 2) throw new Error(`wanted 2 strokes on Dodge in History, saw ${painted}`);
  });
  await ctx.close();
});

// Match layer: the selected Layer goes to the rest of the Shoot in one Undo, with a bar.
await check('smoke-edit-match-layer', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await p.getByTestId('edit-stage').waitFor();
  await p.keyboard.press('d');
  await p.getByTestId('mask-new-radial').click();
  await p.getByTestId('layer-match').click();
  await settled(p, 300, async () => {
    if (!(await p.getByText(/^Matched Radial on \d+ Photos/).count())) throw new Error('no Matched toast');
  });
  const start = await p.evaluate(() => location.hash);
  await p.keyboard.press('ArrowRight');
  await settled(p, 300, async () => {
    if ((await p.evaluate(() => location.hash)) === start) throw new Error('→ did not move on');
    const n = await p.locator('[data-testid^="layer-"][role="option"]').count();
    if (n !== 1) throw new Error(`the next Photo ${await p.evaluate(() => location.hash)} has ${n} Layers, wanted the matched Radial; ${await p.getByText(/^Matched/).allInnerTexts()}`);
  });
  await p.keyboard.press('Meta+z');
  await p.keyboard.press('Control+z');
  await settled(p, 300, async () => {
    const n = await p.locator('[data-testid^="layer-"][role="option"]').count();
    if (n !== 0) throw new Error(`Undo left ${n} Layers on the next Photo`);
  });
  await ctx.close();
});

// Deep mode's Select tool (W): a click starts a Selection Layer, Alt-click and a box add to
// it, and the words box makes a Layer from words. Esc puts the tool down before leaving.
await check('smoke-edit-select', async () => {
  const { p, ctx } = await page('#/edit/p15');
  await p.getByTestId('edit-stage').waitFor();
  await p.keyboard.press('d');
  await p.getByTestId('layers-panel').waitFor();
  await p.keyboard.press('w');
  const rows = p.locator('[data-testid^="layer-"][role="option"]');
  const img = await p.getByTestId('edit-stage').locator('img').first().boundingBox();
  const pt = (x, y) => [img.x + img.width * x, img.y + img.height * y];
  await p.mouse.click(...pt(0.3, 0.6));
  await settled(p, 300, async () => {
    if ((await rows.count()) !== 1 || !/Selection/.test(await rows.first().innerText())) throw new Error('a click did not start a Selection');
  });
  if (/\bin\b/.test((await p.getByTestId('zoom-readout').getAttribute('class').catch(() => '')) ?? '')) throw new Error('a Select click zoomed in');
  await p.keyboard.down('Alt');
  await p.mouse.click(...pt(0.7, 0.6));
  await p.keyboard.up('Alt');
  await p.mouse.move(...pt(0.2, 0.4));
  await p.mouse.down();
  await p.mouse.move(...pt(0.45, 0.9), { steps: 6 });
  await p.mouse.up();
  await settled(p, 300, async () => {
    if ((await rows.count()) !== 1) throw new Error(`Alt-click and box made new Layers: ${await rows.count()}`);
  });
  await p.getByTestId('layer-words').fill('the sky');
  await p.getByTestId('layer-words').press('Enter');
  await settled(p, 300, async () => {
    if ((await rows.count()) !== 2 || !/The sky/.test(await rows.first().innerText())) throw new Error('the words box did not add "The sky"');
  });
  await p.getByTestId('layer-words').blur();
  await p.keyboard.press('Escape');
  await settled(p, 300, async () => {
    if ((await p.getByTestId('layer-select-tool').getAttribute('aria-pressed')) !== 'false') throw new Error('Esc did not put the Select tool down');
    if (!(await p.getByTestId('layers-panel').count())) throw new Error('the first Esc left Deep mode too');
  });
  await ctx.close();
});
