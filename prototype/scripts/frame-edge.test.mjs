// How big a render the Edit stage asks for (src/domain/frameEdge.ts). Run: node --test scripts/frame-edge.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { FIT_EDGE, frameEdge } from '../src/domain/frameEdge.ts';

const fit = { covers: 2668, zoomed: false, aspect: 1.5, viewBaseOnly: false };
const half = { angle: 0, x: 0, y: 0, w: 0.5, h: 0.5 };

test('at Fit a Retina screen gets what it can show', () => {
  assert.equal(frameEdge(fit), 2668);
  assert.equal(frameEdge({ ...fit, covers: 1334 }), 1334);
});

test('Fit stops at one size up from the view render, however big the display', () => {
  assert.equal(frameEdge({ ...fit, covers: 4300 }), FIT_EDGE);
  assert.equal(frameEdge({ ...fit, crop: half }), FIT_EDGE);
});

test('Fit never starts Denoise work: with only the view-size base it keeps the view render', () => {
  assert.equal(frameEdge({ ...fit, viewBaseOnly: true }), 0);
  assert.equal(frameEdge({ ...fit, zoomed: true, viewBaseOnly: true }), 2668);
});

test('a crop needs a bigger frame, since the engine crops after it renders', () => {
  assert.equal(frameEdge({ ...fit, covers: 1000, crop: half }), 2000);
  assert.equal(frameEdge({ ...fit, covers: 4000, zoomed: true, crop: half }), 8000);
  // A tall cut from a wide frame: its long edge is the frame's height.
  assert.equal(frameEdge({ ...fit, covers: 1000, crop: { ...half, w: 0.2, h: 1 } }), 1500);
  // Turned on its side first, the same frame is tall.
  assert.equal(frameEdge({ ...fit, covers: 1000, crop: { ...half, turns: 1, w: 1, h: 0.2 } }), 1500);
});
