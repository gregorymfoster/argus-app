// Shoot list order (src/domain/shootOrder.ts). Run: node --test scripts/shoot-order.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { earliestShoot, newestShootFirst } from '../src/domain/shootOrder.ts';

const shoot = (id, name, count = 1) => ({ id, name, count });
// Greg's sidebar on 2026-11-30: two Imports both named 2026-11-27_Afternoon (4 and 73 Photos).
const small = shoot('12', '2026-11-27_Afternoon', 4);
const big = shoot('11', '2026-11-27_Afternoon', 73);
const others = [shoot('14', '2026-11-28_Afternoon', 49), shoot('13', '2026-11-27_Evening', 18), shoot('10', '2026-11-27_Afternoon-2', 7), shoot('3', '2026-10-10_halloween', 280)];

test('same-named Shoots keep their places whichever one is open', () => {
  // The sidebar puts the open Shoot first, then sorts; the order used to follow the input.
  const openSmall = [small, ...others, big].sort(newestShootFirst).map((s) => s.id);
  const openBig = [big, ...others, small].sort(newestShootFirst).map((s) => s.id);
  const neither = [...others, small, big].sort(newestShootFirst).map((s) => s.id);
  assert.deepEqual(openSmall, openBig);
  assert.deepEqual(openSmall, neither);
  assert.deepEqual(openSmall, ['14', '13', '10', '12', '11', '3']);
});

test('every input order of the list gives one order', () => {
  const all = [small, big, ...others];
  const want = all.slice().sort(newestShootFirst).map((s) => s.id).join();
  for (let i = 0; i < 200; i++) {
    const shuffled = all.map((s) => [Math.sin(i * 97 + Number(s.id)), s]).sort((a, b) => a[0] - b[0]).map(([, s]) => s);
    assert.equal(shuffled.sort(newestShootFirst).map((s) => s.id).join(), want);
  }
});

test('numeric ids compare as numbers, so Import 10 is newer than Import 9', () => {
  assert.deepEqual([shoot('9', 'A'), shoot('10', 'A')].sort(newestShootFirst).map((s) => s.id), ['10', '9']);
});

test('Combine keeps the earliest name, then the biggest, then the oldest Import', () => {
  assert.equal(earliestShoot([small, big, others[1]]).id, '11');
  const twins = [shoot('8', 'X', 5), shoot('7', 'X', 5)];
  assert.equal(earliestShoot(twins).id, '7');
  assert.equal(earliestShoot(twins.slice().reverse()).id, '7');
});

test('Shoots list by when their Photos were taken, not by name (Greg, 2026-12-30)', () => {
  // Same day: the later afternoon Shoot comes first, whatever its name says.
  const cafe = { id: '20', name: '2026-12-12_Cafe-Hugs', taken: '2026-12-12T16:05:00' };
  const dog = { id: '21', name: '2026-12-12_The-Dog-Park', taken: '2026-12-12T09:30:00' };
  // A name whose date is off: its Photos were taken the day before.
  const odd = { id: '22', name: '2026-12-13_Coffee', taken: '2026-12-11T18:00:00' };
  const old = { id: '3', name: '2026-10-10_halloween', taken: '2026-10-10T20:00:00' };
  assert.deepEqual([dog, old, odd, cafe].sort(newestShootFirst).map((s) => s.id), ['20', '21', '22', '3']);
});

test('a Shoot with no capture time (empty, or the demo) sorts by its name', () => {
  const empty = { id: '30', name: '2026-12-01_Empty', taken: null };
  const full = { id: '31', name: '2026-11-01_Full', taken: '2026-11-01T10:00:00' };
  assert.deepEqual([full, empty].sort(newestShootFirst).map((s) => s.id), ['30', '31']);
  // Numeric ids from the engine compare as numbers too.
  assert.deepEqual([{ id: 9, name: 'A' }, { id: 10, name: 'A' }].sort(newestShootFirst).map((s) => s.id), [10, 9]);
});
