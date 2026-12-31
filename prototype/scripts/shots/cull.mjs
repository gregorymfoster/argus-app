// Smoke checks for Cull, the Loupe and the grid: flags, stars, filters, Stacks, rounds.
import { out, base, queued, page, shot, settled, check, verdict, stars } from './lib.mjs';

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
  // Observe before Escape. A busy browser can dismiss a short-lived toast before
  // Playwright polls the DOM. Also verify we actually left Cull and got the right count.
  const expected = `${before - n} ${before - n === 1 ? 'Photo is' : 'Photos are'} still unflagged`;
  await p.evaluate(() => {
    window.cullWarnings = [];
    const observer = new MutationObserver(() => {
      for (const el of document.querySelectorAll('[data-sonner-toast]')) {
        if (el.textContent.includes('still unflagged')) window.cullWarnings.push(el.textContent);
      }
      if (window.cullWarnings.length) observer.disconnect();
    });
    observer.observe(document.body, { childList: true, characterData: true, subtree: true });
  });
  await p.keyboard.press('Escape');
  await p.waitForURL('**/#/cull');
  await p.waitForFunction((text) => window.cullWarnings.some((warning) => warning.includes(text)), expected, { timeout: 5000 });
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
  const frames = await done.locator('.finish-strip .photo').count();
  if (frames !== 5 || !await done.getByTestId('edit-picks').isVisible()) throw new Error(`Expected five Picks and Edit Picks, got ${frames}`);
  await p.keyboard.press('ControlOrMeta+z');
  await p.locator('.burst-cell.focus').waitFor();
  for (let i = 0; i < 20 && !(await done.count()); i++) {
    await p.keyboard.press('Enter');
    await p.waitForTimeout(50);
  }
  if (!(await done.count())) throw new Error('Undo broke the last moment');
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
  if (await done.locator('.finish-strip .photo').count() !== 1) throw new Error('Round 2 included a cut');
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
  await p.getByTestId('next-more').click();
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

await check('smoke-explicit-selection', async () => {
  const { p, ctx } = await page('#/export/sel/missing');
  try {
    for (const hash of ['#/export/sel/missing', '#/export/sel/p1,missing', '#/edit/missing', '#/export/sel/']) {
      await p.goto(base + hash);
      await p.getByTestId('missing-selection').waitFor({ timeout: 2500 });
      if (await p.getByTestId('export-start').count()) throw Error('Missing selection enabled export');
    }
    await p.goto(base + '#/export/sel/p3,p1,p3');
    await p.getByTestId('export-p3').waitFor();
    const ids = await p.locator('.export-tile').evaluateAll(nodes => nodes.map(n => n.dataset.testid));
    if (ids.join() !== 'export-p3,export-p1') throw Error('Wrong order: ' + ids);
    await p.goto(base + '#/export');
    await p.getByTestId('export-p0').waitFor();
  } finally { await ctx.close(); }
});
