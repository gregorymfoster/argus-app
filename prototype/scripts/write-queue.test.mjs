// The Library write queue (src/data/writeQueue.ts). Run: node --test scripts/write-queue.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { writeQueue } from '../src/data/writeQueue.ts';

const wait = (ms) => new Promise((r) => setTimeout(r, ms));

test('writes run one at a time, in the order queued', async () => {
  const q = writeQueue(() => {});
  const order = [];
  const slow = q.run('a', async () => (await wait(30), order.push('a')));
  const fast = q.run('b', async () => order.push('b'));
  assert.equal(q.queued(), 2);
  await Promise.all([slow, fast]);
  assert.deepEqual(order, ['a', 'b']);
  assert.equal(q.queued(), 0);
});

test('a failed write does not stop the ones after it', async () => {
  const q = writeQueue(() => {});
  await assert.rejects(q.run('a', async () => Promise.reject(new Error('no'))));
  assert.equal(await q.run('b', async () => 'ok'), 'ok');
  assert.equal(q.queued(), 0);
});

// 2026-12-01: once in a loaded fuzz run the queue sat for 5 minutes with no engine call open,
// and nothing said so: a write waiting on something that never comes holds up every save after
// it while the screen shows them done.
test('a write that never finishes says so, then stalls loudly', async (t) => {
  const told = [];
  const errors = [];
  t.mock.method(console, 'error', (m) => errors.push(m));
  const q = writeQueue((w) => told.push(w), { slow: 20, stall: 60 });
  let finish;
  const stuck = q.run('Undo', () => new Promise((r) => (finish = r)));
  const after = q.run('flags and stars', async () => 'saved');
  await wait(150);
  assert.ok(told.some((w) => w.what === 'Undo' && !w.done), 'says it is still working');
  assert.ok(told.some((w) => w.stalled), 'turns to a stall');
  assert.equal(errors.length, 1, 'logs one console error, which fails every scripted check');
  assert.match(errors[0], /Library write \(Undo\).*held up/);
  assert.equal(q.queued(), 2);
  finish('late');
  assert.equal(await stuck, 'late');
  assert.equal(await after, 'saved');
  assert.ok(told.at(-1).done, 'clears the warning once it finishes');
});

test('a quick write says nothing', async () => {
  const told = [];
  const q = writeQueue((w) => told.push(w), { slow: 50, stall: 100 });
  await q.run('flags and stars', async () => wait(5));
  await wait(80);
  assert.deepEqual(told, []);
});
