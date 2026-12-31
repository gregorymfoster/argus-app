// How big a Drag preview is (src/domain/dragEdge.ts). Run: node --test scripts/drag-edge.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DRAG_PREVIEW_EDGE, VIEW_EDGE, dragPace } from '../src/domain/dragEdge.ts';

/** The edge after renders of [size, ms]. */
const after = (...renders) => {
  const pace = dragPace();
  for (const [size, ms] of renders) pace.took(size, ms);
  return pace.edge();
};

test('a drag starts small and goes sharp once a render shows this Mac keeps up', () => {
  assert.equal(after(), DRAG_PREVIEW_EDGE);
  assert.equal(after([VIEW_EDGE, 400], [DRAG_PREVIEW_EDGE, 7]), VIEW_EDGE);
  assert.equal(after([VIEW_EDGE, 400], [DRAG_PREVIEW_EDGE, 30]), DRAG_PREVIEW_EDGE);
  assert.equal(after([VIEW_EDGE, 25]), VIEW_EDGE);
});

test('one slow render does not make a sharp drag soft, three do', () => {
  const sharp = [VIEW_EDGE, 20];
  const slow = [VIEW_EDGE, 90];
  assert.equal(after(sharp, slow, slow), VIEW_EDGE);
  assert.equal(after(sharp, slow, slow, slow), DRAG_PREVIEW_EDGE);
});

test('a render near the limit does not flicker between the sizes', () => {
  const near = [VIEW_EDGE, 40];
  assert.equal(after([VIEW_EDGE, 30], near, near, near, near), VIEW_EDGE);
  assert.equal(after(near, near, near, near), DRAG_PREVIEW_EDGE);
});
