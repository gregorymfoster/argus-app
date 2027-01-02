// An AI app working in Argus: Hand to AI, what it asks (choose a style, check the first
// three), its line in the Status bar and Settings › AI apps. `?ai=` picks the demo's state
// (src/data/aiWorkDemo.ts).
import { check, page, settled, shot } from './lib.mjs';

const DEMO = '?demo=culled';
const open = (id) => async (p) => {
  await p.getByTestId(id).click();
  await p.waitForTimeout(400);
};
await shot('ai-hand', `${DEMO}#/cull`, { act: open('hand-to-ai') });
await shot('ai-hand-connect', `${DEMO}&apps=none#/cull`, { act: open('hand-to-ai') });
await shot('ai-choose', `${DEMO}&ai=choose#/ask`, { act: (p) => p.waitForTimeout(600) });
await shot('ai-choose-full', `${DEMO}&ai=choose#/ask`, {
  act: async (p) => {
    await p.keyboard.press('c');
    await p.keyboard.press('Space');
    await p.waitForTimeout(500);
  },
});
await shot('ai-check', `${DEMO}&ai=check#/ask`, {
  act: async (p) => {
    await p.getByRole('button', { name: 'Needs a fix' }).nth(2).click();
    await p.keyboard.type('Skin is a bit too warm here');
    await p.waitForTimeout(400);
  },
});
await shot('ai-working', `${DEMO}&ai=working#/cull`, { act: open('status-ai') });
await shot('ai-done', `${DEMO}&ai=done#/cull`, { act: open('status-ai') });
await shot('ai-settings-connect', `${DEMO}&apps=none#/cull`, {
  act: async (p) => {
    await p.keyboard.press('ControlOrMeta+,');
    await p.getByRole('button', { name: 'AI apps' }).click();
    await p.getByTestId('ai-app-connect-chatgpt').click();
    await p.waitForTimeout(400);
  },
});
await shot('ai-settings', `${DEMO}#/cull`, {
  act: async (p) => {
    await p.keyboard.press('ControlOrMeta+,');
    await p.getByRole('button', { name: 'AI apps' }).click();
    await p.waitForTimeout(400);
  },
});


// Choosing a style takes one letter and Return; the pictures and their words come from the Ask.
await check('smoke-ai-choose-by-key', async () => {
  const { p, ctx } = await page(`${DEMO}&ai=choose#/ask`);
  const on = () => p.locator('.ask-style.on').getAttribute('aria-label');
  // What the app suggests starts chosen.
  if ((await on()) !== 'Harbor editorial') throw new Error(`${await on()} starts chosen`);
  await p.keyboard.press('c');
  await settled(p, 50, async () => {
    if ((await on()) !== 'Faded afternoon') throw new Error(`C chose ${await on()}`);
  });
  await p.keyboard.press('Space');
  await p.locator('.ask-full').waitFor();
  await p.keyboard.press('a');
  await p.keyboard.press('Escape');
  await p.getByTestId('ask-choose').locator('.ask-board').waitFor();
  if ((await on()) !== 'Natural light') throw new Error(`back from full size on ${await on()}`);
  // Letters typed in the note are words, not choices.
  await p.getByTestId('ask-note').click();
  await p.keyboard.type('cab');
  if ((await on()) !== 'Natural light') throw new Error('typing a note changed the choice');
  await p.keyboard.press('Enter');
  await p.waitForURL(/#\/cull/);
  await p.getByTestId('status-ai').click();
  await p.getByTestId('ai-work-log').getByText('You chose Natural light').waitFor();
  await ctx.close();
});

// A fix is asked for with its Photo; the button says what happens next.
await check('smoke-ai-check-asks-for-a-fix', async () => {
  const { p, ctx } = await page(`${DEMO}&ai=check#/ask`);
  await p.getByTestId('ask-finish').getByText('Finish the other 40').waitFor();
  await p.getByRole('button', { name: 'Needs a fix' }).nth(1).click();
  await p.keyboard.type('Less warm');
  await p.getByTestId('ask-finish').getByText('Fix 1, then finish the other 40').waitFor();
  await p.keyboard.press('Enter');
  await p.waitForURL(/#\/cull/);
  await p.getByTestId('status-ai').click();
  await p.getByTestId('ai-work-log').getByText('You asked for 1 fix').waitFor();
  await ctx.close();
});

// Busy in Argus when a question arrives: a toast that opens it, never a jump.
await check('smoke-ai-ask-toast', async () => {
  const { p, ctx } = await page(`${DEMO}&ai=choose#/cull`);
  await p.getByText('Claude has 3 styles to show you').waitFor();
  if (!p.url().endsWith('#/cull')) throw new Error(`jumped to ${p.url()}`);
  await p.getByRole('button', { name: 'Look' }).click();
  await p.getByTestId('ask-choose').waitFor();
  await ctx.close();
});

// The job goes on the Picks unless told otherwise, and one written by hand needs its words.
await check('smoke-ai-hand', async () => {
  const { p, ctx } = await page(`${DEMO}#/cull`);
  await p.getByTestId('hand-to-ai').click();
  const start = p.getByTestId('hand-start');
  // The whole flow is the default job, and it says where the files go (Greg, 2027-01-01).
  const whole = p.getByTestId('hand-job-whole');
  if ((await whole.getAttribute('aria-checked')) !== 'true') throw new Error('the whole flow isn’t the default job');
  await whole.getByText('Apple Photos').waitFor();
  await p.getByTestId('hand-to-ai-panel').screenshot({ path: 'out/shots/smoke-ai-hand-whole.png' });
  await p.getByTestId('hand-job-custom').click();
  if (await start.isEnabled()) throw new Error('an empty job can start');
  await p.getByTestId('hand-note').fill('Remove the sign on the dock');
  if (!(await start.isEnabled())) throw new Error('a written job can’t start');
  await p.keyboard.press('Enter');
  await p.getByText('Press Return in Claude to start').waitFor();
  await p.getByTestId('hand-to-ai').click();
  await p.getByRole('radio', { name: 'ChatGPT' }).click();
  await start.getByText('Connect ChatGPT').click();
  // ChatGPT finds Argus only once it has started again, so the panel keeps saying so.
  await start.getByText('Open ChatGPT').waitFor();
  await p.getByTestId('hand-next').getByText('Quit ChatGPT and open it again').waitFor();
  await ctx.close();
});

// Pause and Undo all are one click from the Status bar.
await check('smoke-ai-pause-undo', async () => {
  const { p, ctx } = await page(`${DEMO}&ai=working#/cull`);
  await p.getByTestId('status-ai').click();
  await p.getByTestId('ai-work-pause').click();
  await p.getByTestId('status-ai').getByText('Claude is paused').waitFor();
  await p.getByTestId('ai-work-undo').click();
  await p.getByTestId('status-ai').waitFor({ state: 'detached' });
  await ctx.close();
});
