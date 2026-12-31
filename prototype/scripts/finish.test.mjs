import { test } from 'node:test';
import assert from 'node:assert/strict';
import { finishIds, moments } from '../src/domain/moments.ts';

test('finish keeps the last choice, in capture order, across different moments', () => {
  const frames = Array.from({ length: 80 }, (_, i) => ({ id: String(i), stackId: String(i >> 3), stackRank: 80 - i }));
  const list = moments(frames);
  const result = finishIds(list, frames, '36');
  assert.equal(result.length, 5);
  assert.ok(result.includes('36'));
  assert.equal(new Set(result.map(id => Number(id) >> 3)).size, 5);
  assert.deepEqual(result, [...result].sort((a, b) => Number(a) - Number(b)));
});

test('finish can fill from one moment, never from a cut or an earlier round', () => {
  const frames = Array.from({ length: 9 }, (_, i) => ({ id: String(i), stackId: 'same' }));
  const list = moments(frames);
  assert.deepEqual(finishIds(list, [], '3'), []);
  assert.deepEqual(finishIds(list, frames.slice(0, 3), '5'), ['0','1','2']);
  const ids = finishIds(list, frames, '4');
  assert.ok(ids.includes('4'));
  assert.equal(new Set(ids).size, 5);
});
