// Moments are named by capture time (src/data/momentTime.ts). Run: node --test scripts/moment-time.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { clockOf, demoCaptured } from '../src/data/momentTime.ts';

test('the camera clock reads as a 12-hour time', () => {
  assert.equal(clockOf('2026-10-12 14:14:05'), '2:14 PM');
  assert.equal(clockOf('2026-10-12T00:05:00'), '12:05 AM');
  assert.equal(clockOf('2026-10-12 12:00:00'), '12:00 PM');
  assert.equal(clockOf('2026-10-12 09:07:59'), '9:07 AM');
  assert.equal(clockOf('2026-10-12 23:59:59'), '11:59 PM');
});

test('no time, no name: the caller falls back to the moment number', () => {
  for (const bad of [null, undefined, '', '2026-10-12', 'Sony A7R V', '2026-10-12 25:00:00', '2026-10-12 10:75:00']) assert.equal(clockOf(bad), null, String(bad));
});

test('every hour and minute round-trips through the demo clock', () => {
  for (let i = 0; i < 2000; i++) {
    const c = clockOf(demoCaptured(i));
    assert.match(c, /^(1[0-2]|[1-9]):[0-5]\d (AM|PM)$/, `${i}: ${c}`);
  }
  assert.equal(clockOf(demoCaptured(0)), '2:14 PM');
});
