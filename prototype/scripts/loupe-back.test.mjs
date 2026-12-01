// Esc's way back from the Loupe (src/domain/loupeBack.ts). Run: node --test scripts/loupe-back.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { loupeBack } from '../src/domain/loupeBack.ts';

const moment = { name: 'moments', id: 'run:8' };

test('Space in Cull mode then Esc returns to the moment, once', () => {
  const b = loupeBack();
  b.open(moment);
  b.moved('loupe');
  b.moved('edit');
  b.moved('loupe');
  assert.deepEqual(b.take(), moment);
  assert.equal(b.take(), null);
});

test('leaving the Loupe for the grid forgets the moment', () => {
  const b = loupeBack();
  b.open(moment);
  b.moved('loupe');
  b.moved('cull');
  b.moved('loupe');
  assert.equal(b.take(), null);
});
