// Guards for scratch.mjs: its folders go away however a script ends, and no check script makes
// temp folders behind its back (the 2026-12-02 leak, see scratch.mjs).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, readdirSync, readFileSync } from 'node:fs';

const here = new URL('.', import.meta.url).pathname;
const scratch = new URL('./scratch.mjs', import.meta.url).href;

// Runs a child that makes a scratch folder, prints it, waits for our go on stdin, then does
// `tail`. Returns the folder. The wait matters: a child that ends at once can remove the folder
// before we look, which failed 'removed on a normal end' about one run in three (2026-12-04).
async function run(tail, { signal, env } = {}) {
  const code = `import { scratchDir } from ${JSON.stringify(scratch)};
    const d = scratchDir('scratch-test'); console.log(d);
    process.stdin.once('data', () => { process.stdin.destroy(); ${tail} });`;
  const child = spawn(process.execPath, ['--input-type=module', '-e', code], {
    env: { ...process.env, ARGUS_KEEP_SCRATCH: '', ...env },
    stdio: ['pipe', 'pipe', 'pipe'],
  });
  const [line] = await once(child.stdout, 'data');
  const dir = String(line).trim();
  assert.ok(existsSync(dir), `child made ${dir}`);
  if (signal) child.kill(signal);
  else child.stdin.end('go\n');
  await once(child, 'exit');
  return dir;
}

test('removed on a normal end', async () => {
  assert.equal(existsSync(await run('')), false);
});

test('removed on process.exit(1)', async () => {
  assert.equal(existsSync(await run('process.exit(1);')), false);
});

test('removed on an uncaught error', async () => {
  assert.equal(existsSync(await run('throw new Error("boom");')), false);
});

for (const sig of ['SIGTERM', 'SIGINT']) {
  test(`removed when ${sig} stops it (scripts/timeout sends SIGTERM)`, async () => {
    assert.equal(existsSync(await run('setInterval(() => {}, 1000);', { signal: sig })), false);
  });
}

test('ARGUS_KEEP_SCRATCH=1 keeps it', async () => {
  const dir = await run('', { env: { ARGUS_KEEP_SCRATCH: '1' } });
  assert.ok(existsSync(dir));
  (await import('node:fs')).rmSync(dir, { recursive: true, force: true });
});

test('no check script calls mkdtemp itself', () => {
  const offenders = readdirSync(here)
    .filter((f) => f.endsWith('.mjs') && f !== 'scratch.mjs' && f !== 'scratch.test.mjs')
    .filter((f) => /\bmkdtemp(Sync)?\s*\(/.test(readFileSync(here + f, 'utf8')));
  assert.deepEqual(offenders, [], 'use scratchDir from scratch.mjs so the folder is removed at exit');
});
