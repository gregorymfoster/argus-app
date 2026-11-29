// The Status bar's one number: the busier of the processor share and the graphics share.
import test from 'node:test';
import assert from 'node:assert/strict';
import { shareOfMac } from '../src/data/meterShare.ts';

test('processor use is a share of every core, not of one', () => {
  assert.equal(shareOfMac(400, null, 16), 25);
  assert.equal(shareOfMac(118, 0, 16), 7);
});
test('a full graphics chip reads as most of the Mac', () => {
  assert.equal(shareOfMac(118, 84, 16), 84);
});
test('never under 0 or over 100', () => {
  assert.equal(shareOfMac(4000, 130, 8), 100);
  assert.equal(shareOfMac(0, null, 0), 0);
});
