// Screenshots of every screen (each is also a layout check).
import { filters, out, base, browser, errors, results, running, enqueue, page, shot, shoot, stars, check, settled } from './lib.mjs';
// Screens
// The desktop app's Mac chrome (overlay title bar, translucent sidebar), previewed in the browser.
await shot('00-mac-chrome-cull', '?chrome=mac#/cull', { act: (p) => p.waitForTimeout(600) });
await shot('00b-mac-chrome-edit', '?chrome=mac#/edit/p15', { act: (p) => p.waitForTimeout(600) });
await shot('01-import-dialog', '#/import');
await shot('02-import-started', '#/import', {
  act: async (p) => {
    await p.getByRole('button', { name: 'Import 112 photos' }).click();
    await p.waitForTimeout(1200);
  },
});
await shot('03-cull', '#/cull', { act: (p) => p.waitForTimeout(600) });
await shot('03b-cull-hover-flags', '#/cull', {
  act: async (p) => {
    await p.locator('.tile').nth(2).hover();
    await p.waitForTimeout(300);
  },
});
await shot('03c-cull-dense', '#/cull', {
  act: async (p) => {
    for (let i = 0; i < 3; i++) await p.keyboard.press('Minus');
    await p.waitForTimeout(600);
  },
});
await shot('03d-cull-context-menu', '#/cull', {
  act: async (p) => {
    await p.locator('.tile').nth(1).click({ button: 'right' });
    await p.waitForTimeout(300);
  },
});
await shot('03d2-shoot-context-menu', '#/cull', {
  act: async (p) => {
    await p.getByTestId('shoot-tahoe').click({ button: 'right' });
    await p.waitForTimeout(300);
  },
});
await shot('03d3-shoot-rename', '#/cull', {
  act: async (p) => {
    await p.getByTestId('shoot-tahoe').dblclick();
    await p.keyboard.type('Boat tour');
    await p.waitForTimeout(200);
  },
});
await shot('03d4-cull-pinched-large', '#/cull', {
  act: async (p) => {
    await p.mouse.move(700, 400);
    await p.keyboard.down('Control');
    for (let i = 0; i < 6; i++) await p.mouse.wheel(0, -40);
    await p.keyboard.up('Control');
    await p.waitForTimeout(600);
  },
});
await shot('03f-zoom-80', '#/cull', { zoom: 0.8 });
await shot('03g-zoom-125', '#/cull', { zoom: 1.25 });
await shot('03h-zoom-125-edit', '#/edit/p15', { zoom: 1.25 });
// ⌘E on a selection opens Export mode on those Photos (the Export dialog went, Greg 2026-11-29).
await shot('03e-export-selection', '#/cull', {
  act: async (p) => {
    await p.locator('.tile').nth(0).click();
    await p.locator('.tile').nth(2).click({ modifiers: ['Shift'] });
    await p.keyboard.press('Control+e');
    await p.getByTestId('export-screen').waitFor();
    await p.waitForTimeout(600);
  },
});
await shot('03f-export-running', '#/export', {
  act: async (p) => {
    await p.getByRole('button', { name: /^Web/ }).click();
    await p.getByTestId('export-start').click();
    await p.waitForTimeout(1200);
  },
});
await shot('04-loupe', '#/loupe/p5');
// C in the grid opens Cull's Survey: on the Stack under the cursor, or on a selection (Compare went, Greg 2026-11-29).
await shot('05-survey-stack', '#/cull', {
  act: async (p) => {
    await p.locator('.tile:has(.badge)').first().click();
    await p.keyboard.press('c');
    await p.getByTestId('bursts').waitFor();
    await p.waitForTimeout(900);
  },
});
await shot('05b-survey-selection', '#/moments/sel/p1,p2,p3');
await shot('05c-bursts', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('n');
    await p.waitForTimeout(900);
  },
});
await shot('05d-bursts-kept-two', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('n');
    await p.waitForTimeout(500);
    await p.keyboard.press('Enter');
    await p.waitForTimeout(400);
    await p.keyboard.press('p');
    await p.keyboard.press('ArrowRight');
    await p.keyboard.press('p');
    await p.waitForTimeout(600);
  },
});
// Modes (⌘1 Library, ⌘2 Cull, ⌘3 Edit, ⌘4 Export; mocked as MO-*).
await shot('05e-cull-together', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('n');
    await p.waitForTimeout(400);
    await p.keyboard.press('Shift+ArrowDown');
    await p.keyboard.press('Shift+ArrowDown');
    await p.waitForTimeout(700);
  },
});
await shot('05f-edit-mode', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('ControlOrMeta+2');
    await p.waitForTimeout(300);
    for (let i = 0; i < 4; i++) {
      await p.keyboard.press('Enter');
      await p.waitForTimeout(120);
    }
    await p.keyboard.press('ControlOrMeta+3');
    await p.waitForTimeout(1200);
  },
});
await shot('05g-export-mode', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('ControlOrMeta+2');
    await p.waitForTimeout(300);
    for (let i = 0; i < 4; i++) {
      await p.keyboard.press('Enter');
      await p.waitForTimeout(120);
    }
    await p.keyboard.press('ControlOrMeta+4');
    await p.waitForTimeout(900);
  },
});
await shot('08-edit', '#/edit/p15', {
  act: async (p) => {
    await p.keyboard.press('o');
    await p.waitForTimeout(300);
  },
});
await shot('08b-edit-suggestions', '#/edit/p15', {
  act: async (p) => {
    await p.keyboard.press('Tab');
    await p.keyboard.press('Tab');
    await p.waitForTimeout(300);
  },
});
await shot('09-palette', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+k');
    await p.keyboard.type('look');
    await p.waitForTimeout(300);
  },
});
await shot('10-settings-library', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-library').click();
    await p.getByTestId('library-settings').waitFor();
    await p.waitForTimeout(300);
  },
});
// AI and Compute, scrolled to the downloaded models (search by meaning, Deep mode's selection).
await shot('10-settings-ai', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-ai').click();
    await p.getByTestId('settings-deep-models').scrollIntoViewIfNeeded();
    await p.waitForTimeout(300);
  },
});
await shot('10-settings-storage', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-storage').click();
    await p.getByTestId('storage-settings').waitFor();
    await p.waitForTimeout(300);
  },
});
await shot('10-settings-backup-place', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-storage').click();
    await p.getByTestId('backup-place').first().click();
    await p.getByTestId('backup-detail').waitFor();
    await p.waitForTimeout(300);
  },
});
// Signed out of Google: the Drive place asks for a sign-in and says nothing was lost...
await shot('10-settings-drive-signed-out', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-storage').click();
    await p.getByTestId('backup-place').nth(1).click();
    await p.getByRole('button', { name: 'Sign out of Google' }).click();
    await p.getByTestId('drive-sign-in-again').waitFor();
    await p.waitForTimeout(300);
  },
});
// ...and Add a backup opens on Google Drive, before sign-in (ADR 0020)...
await shot('10-settings-add-backup', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-storage').click();
    await p.getByTestId('backup-place').nth(1).click();
    await p.getByRole('button', { name: 'Sign out of Google' }).click();
    await p.getByTestId('drive-sign-in-again').waitFor();
    await p.getByRole('button', { name: 'Back to Storage and backup' }).click();
    await p.getByTestId('add-backup').click();
    await p.getByTestId('drive-sign-in').waitFor();
    await p.waitForTimeout(300);
  },
});
// ...then signed in, with the first backup's size and upload time.
await shot('10-settings-add-backup-drive', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Control+Comma');
    await p.getByTestId('settings-storage').click();
    await p.getByTestId('add-backup').click();
    await p.getByTestId('backup-estimate').waitFor();
    await p.waitForTimeout(300);
  },
});
for (const id of ['general', 'import', 'export']) {
  await shot(`10-settings-${id}`, '#/cull', {
    act: async (p) => {
      await p.keyboard.press('Control+Comma');
      await p.getByTestId(`settings-${id}`).click();
      await p.getByTestId(`settings-${id}-page`).waitFor();
      await p.waitForTimeout(300);
    },
  });
}
await shot('12-best-photos', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('b');
    await p.getByTestId('best-photos').waitFor();
    await p.waitForTimeout(300);
  },
});
await shot('13-stars-filter', '#/cull', {
  act: async (p) => {
    await p.getByTestId('stars-filter').click();
    await p.waitForTimeout(300);
  },
});
await shot('13b-sort-menu', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Shift+S');
    await p.getByTestId('sort').click();
    await p.waitForTimeout(300);
  },
});
// Learn as you cull: after a few Picks and Rejects the AI's stars refresh (data/learn.ts).
{
  await shot('13c-learn-as-you-cull', '#/cull', {
    act: async (p) => {
      // Flag among the Unflagged, where every press is the person's own call.
      await p.getByTitle('Unflagged').click();
      for (let i = 0; i < 14; i++) {
        await p.keyboard.press(i % 2 ? 'x' : 'p');
        await p.waitForTimeout(60);
      }
      await p.getByTitle('All').click();
      await p.keyboard.press('Shift+S');
      await p.waitForTimeout(1500);
    },
  });
}
// Edit as you cull: Keepers first re-orders the frames ahead as you flag (data/keepers.ts), and a
// hand edit gets the Picks and likely keepers their Shoot match (data/preEdit.ts).
const flagSome = async (p, n = 12) => {
  for (let i = 0; i < n; i++) {
    await p.keyboard.press(i % 3 ? 'p' : 'x');
    await p.waitForTimeout(240);
  }
  await p.waitForTimeout(1600);
};
await shot('13d-keepers-first-loupe', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Shift+K');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(400);
    await flagSome(p);
  },
});
await shot('13e-keepers-first-menu', '#/cull', {
  act: async (p) => {
    await p.keyboard.press('Shift+K');
    await p.getByTestId('sort').click();
    await p.waitForTimeout(300);
  },
});
const handEdit = async (p) => {
  await p.goto(`${base}#/edit/p15`);
  await p.waitForTimeout(500);
  await p.getByRole('slider', { name: 'Temp' }).first().focus();
  for (let i = 0; i < 5; i++) await p.keyboard.press('ArrowRight');
  await p.waitForTimeout(300);
};
await shot('13f-apply-look', '#/cull', {
  act: async (p) => {
    await handEdit(p);
    await p.getByTestId('apply-look-offer-open').click();
    await p.waitForTimeout(600);
  },
});
await shot('14-cull-hover-stars', '#/cull', {
  act: async (p) => {
    await p.locator('.tile').nth(1).locator('.stars button').nth(3).hover();
    await p.waitForTimeout(300);
  },
});

// First launch in the app: no Library yet, so it asks where to make one (the engine is faked).
if (!filters.length || filters.some((f) => 'first-run'.includes(f))) enqueue(async () => {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  p.on('pageerror', (e) => errors.push(`first-run: ${e.message}`));
  await p.route('**/api/library', (r) => r.fulfill({ json: { current: null, exists: false, recent: [], suggested: '/Users/greg/Pictures/Argus/library' } }));
  await p.goto(`${base}?library=live`);
  await p.getByTestId('first-run').waitFor();
  await p.screenshot({ path: `${out}11-first-run.png` });
  results.push('11-first-run');
  await ctx.close();
});

// A person's page lists their Photos by Shoot (data/people.ts `personShoots`).
await check('smoke-person-page-lists-their-photos', async () => {
  const { p, ctx } = await page('#/people');
  await p.getByTestId('person-tile').first().click();
  await settled(p, 300, async () => {
    const n = await p.locator('.people-body .people-photo').count();
    if (n < 1) throw new Error(`the person's page shows ${n} Photos`);
    if (!/\d+ photos?/.test((await p.locator('.people-body .people-h').first().textContent()) ?? '')) throw new Error('the Shoot heading has no count');
  });
  await ctx.close();
});
