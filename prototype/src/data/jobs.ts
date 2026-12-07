// Answers that follow the queue (`list_jobs`, `prepare_status`) change only when a job is
// queued, starts, ends, is cancelled or retried. The progress poll the app runs anyway
// carries `jobs_rev`, which moves exactly then, so these load on that move instead of on a
// timer (docs/agents/performance.md: they made 52 of an idle app's 80 engine calls a minute).

import { onAnswer, refreshPolls, usePoll } from './poll';

/** Commands whose answers follow the queue: asked again when `jobs_rev` moves. */
const FOLLOW = ['list_jobs', 'prepare_status'] as const;
type Follows = (typeof FOLLOW)[number];

let rev: string | undefined;

onAnswer('progress', (v) => {
  const next = (v as { jobs_rev?: string } | null)?.jobs_rev;
  if (next === undefined || next === rev) return;
  const first = rev === undefined;
  rev = next;
  // The first answer is the starting point: every poll loaded on its own when shown.
  if (first) return;
  FOLLOW.forEach(refreshPolls);
});

/** How often the progress call (and so `jobs_rev`) is asked while a queue answer is shown. */
const WATCH_MS = 5000;

/**
 * `command` with `args`, loaded when shown and again whenever the queue changes; also every
 * `ms` when given (progress within a running job, which leaves `jobs_rev` alone).
 */
export function useQueued<T>(command: Follows, on: boolean, args: Record<string, unknown>, ms = Infinity): T | undefined {
  usePoll(on ? 'progress' : null, {}, WATCH_MS);
  return usePoll<T>(on ? command : null, args, ms);
}

/** `list_jobs` with `args`, loaded when shown and again whenever the queue changes. */
export const useJobs = <T>(on: boolean, args: Record<string, unknown>) => useQueued<T>('list_jobs', on, args);
