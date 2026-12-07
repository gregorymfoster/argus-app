// Throwaway folders for the check scripts, removed when the script ends, however it ends.
//
// Why: live.mjs never removed its Library copy or backup disk and mac-e2e only removed its work
// folder on the happy path, so every run (and every scripts/timeout SIGTERM) left its folders in
// the per-user temp folder. 0.1.28's eight release tries left about 28 GB there, which held Argo
// 1.0.6's release on Greg's Mac (2026-12-02). scratch.test.mjs fails if a script here calls
// mkdtempSync itself instead of scratchDir.
//
// ARGUS_KEEP_SCRATCH=1 keeps the folders (and prints where) for debugging a failed run.
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const dirs = [];
const keep = process.env.ARGUS_KEEP_SCRATCH === '1';

function removeAll() {
  if (keep) {
    if (dirs.length) console.error(`scratch: kept ${dirs.join(' ')}`);
    return;
  }
  // A child server (killed by a later 'exit' handler) may still be writing: retry, and never let
  // cleanup throw over the script's own exit code.
  for (const d of dirs.splice(0)) {
    try {
      rmSync(d, { recursive: true, force: true, maxRetries: 3 });
    } catch (e) {
      console.error(`scratch: could not remove ${d}: ${e.message}`);
    }
  }
}

let hooked = false;
function hook() {
  if (hooked) return;
  hooked = true;
  // 'exit' covers a normal end, process.exit and an uncaught error. Signals kill Node without
  // 'exit' unless handled, so turn each into an exit with the usual 128+n code.
  process.on('exit', removeAll);
  for (const [sig, n] of [['SIGINT', 2], ['SIGTERM', 15], ['SIGHUP', 1]]) {
    process.once(sig, () => process.exit(128 + n));
  }
}

/** A new empty folder `<tmp>/argus-<name>-XXXXXX`, removed when this process ends. */
export function scratchDir(name) {
  hook();
  const d = mkdtempSync(join(tmpdir(), `argus-${name}-`));
  dirs.push(d);
  return d;
}
