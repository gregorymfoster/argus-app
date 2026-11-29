// Settings › "When heavy AI runs" (src/settings/whenAi.ts): each answer, once set, reads back
// as itself from any starting settings, and leaves the Compute level alone.
// Run: node --test scripts/when-ai.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { setWhen, whenOf, WHEN } from '../src/settings/whenAi.ts';

const starts = [];
for (const compute of ['gentle', 'balanced', 'full'])
  for (const idle_only of [undefined, true, false])
    for (const idle_boost_min of [0, 3, 10])
      for (const overnight of [true, false]) starts.push({ compute, idle_only, idle_boost_min, overnight });

test('an answer reads back as itself from every starting point', () => {
  for (const q of starts)
    for (const w of ['work', 'away', 'overnight']) {
      const next = { ...q, ...setWhen(w, q) };
      assert.equal(whenOf(next), w, `${w} from ${JSON.stringify(q)}`);
      assert.equal(next.compute, q.compute);
    }
});

test('the engine default (idle only, idle boost on) is "When I step away"', () => {
  assert.equal(whenOf({ compute: 'gentle', idle_boost_min: 3, overnight: true }), 'away');
});

test('stepping away keeps the idle minutes already chosen, and both waiting answers turn overnight on', () => {
  assert.equal(setWhen('away', { compute: 'gentle', idle_only: false, idle_boost_min: 20, overnight: false }).idle_boost_min, 20);
  assert.equal(setWhen('away', { compute: 'gentle', idle_boost_min: 0, overnight: false }).idle_boost_min, 10);
  for (const w of ['away', 'overnight']) assert.equal(setWhen(w, { compute: 'gentle', idle_boost_min: 0, overnight: false }).overnight, true);
});

test('every note is a sentence with no em-dash and names the hours it waits for', () => {
  for (const w of WHEN) {
    const note = w.note({ compute: 'balanced', idle_boost_min: 10, overnight: true }, '1:00 to 7:00');
    assert.match(note, /\.$/);
    assert.doesNotMatch(note, /—/);
    if (w.id !== 'work') assert.match(note, /1:00 to 7:00/);
  }
});
