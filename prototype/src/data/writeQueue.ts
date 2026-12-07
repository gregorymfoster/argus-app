// The one queue every Library write, Undo and Redo runs through, in the order the person made
// them, so an Undo never overtakes the flag it undoes (data/live.ts builds the writes).
//
// A write that never finishes holds up every save after it while the screen shows them as
// done. That must never be silent (Greg, 2026-11-02): the engine calls inside a write have
// their own budgets (data/backend.ts), but a write can also wait on something that is not a
// call, like an Undo waiting for its step's batch. So the queue watches the write it is
// running: past `slow` it says "Still working: saving your changes", past `stall` it also
// logs a console error, which fails every scripted check. (2026-12-01: once in a loaded fuzz
// run the queue sat for 5 minutes with no call open and nothing said.)

export interface QueueBudget {
  slow: number;
  stall: number;
}

/** What the queue reports about the write it is running: like backend.ts's SlowCall. */
export interface QueueWait {
  /** Which write: one per write, counting up. */
  id: number;
  /** What the write is (`flag`, `undo`, `edit`...). */
  what: string;
  ms: number;
  stalled: boolean;
  done: boolean;
}

export interface WriteQueue {
  /** Run `job` after every write queued before it. */
  run<T>(what: string, job: () => Promise<T>): Promise<T>;
  /** Writes queued or running. Checks wait for 0 before reading the Library. */
  queued(): number;
}

export function writeQueue(tell: (w: QueueWait) => void, budget: QueueBudget = { slow: 20_000, stall: 90_000 }, now: () => number = () => performance.now()): WriteQueue {
  let tail: Promise<unknown> = Promise.resolve();
  let queued = 0;
  let ids = 0;
  const watched = <T>(what: string, job: () => Promise<T>) => async (): Promise<T> => {
    const id = ++ids;
    const start = now();
    let said = false;
    let stalled = false;
    const tick = setInterval(() => {
      const ms = now() - start;
      if (ms < budget.slow) return;
      if (ms >= budget.stall && !stalled) {
        stalled = true;
        console.error(`[stall] a Library write (${what}) has waited ${Math.round(ms / 1000)} s; every save after it is held up`);
      }
      said = true;
      tell({ id, what, ms, stalled, done: false });
    }, Math.min(1000, budget.slow));
    try {
      return await job();
    } finally {
      clearInterval(tick);
      if (said) tell({ id, what, ms: now() - start, stalled, done: true });
    }
  };
  return {
    run(what, job) {
      queued++;
      const p = tail.then(watched(what, job)).finally(() => queued--);
      tail = p.catch(() => {});
      return p;
    },
    queued: () => queued,
  };
}
