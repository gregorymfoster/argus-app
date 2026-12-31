// The Queue as the screens read and change it (`list_jobs`, `list_runs`, `set_queue`), live
// or demo in one place, so Work mode and the Background work panel don't each branch on LIVE.

import { useEffect, useState } from 'react';
import { call } from './backend';
import { LIVE } from './live';
import { whileShown } from './poll';
import { useJobs } from './jobs';
import { toastFailure } from '@/lib/utils';

/** A job as `list_jobs` returns it. */
export interface Job {
  id: number;
  kind: string;
  label: string;
  priority: number;
  done: number;
  total: number;
  started_at?: string | null;
  finished_at?: string | null;
  /** Queued again part way: `asleep` or `quit`. It carries on from where it got to. */
  interrupted?: string | null;
}

/** An Export or Import not finished (engine `list_runs`): paused ones wait to carry on. */
export interface Run {
  id: number;
  kind: string;
  label: string;
  status: string;
  note: string | null;
  done: number;
  total: number;
}

/** Change the Queue's settings (pause, Compute, Run it all); a failure says so in a toast. */
export function setQueue(args: Record<string, unknown>): Promise<void> {
  return LIVE ? call('set_queue', args).then(() => undefined, toastFailure('Couldn’t change Background work')) : Promise.resolve();
}

/** The Background work panel's demo: running, waiting and done today. */
const DEMO_JOBS: Record<string, Job[]> = {
  queued: [
    { id: 3, kind: 'cull_shoot', label: 'AI cull · 2026-10-05_Birthday-Dinner', priority: 50, done: 0, total: 0, started_at: null, finished_at: null },
    { id: 4, kind: 'render_previews', label: 'Previews · 2026-09-20_Lisbon', priority: 60, done: 0, total: 0, started_at: null, finished_at: null },
    { id: 5, kind: 'analyze', label: 'Analysing photos · 2026-09-20_Lisbon', priority: 55, done: 0, total: 0, started_at: null, finished_at: null },
  ],
  done: [
    { id: 1, kind: 'import', label: 'Import · 112 photos', priority: 0, done: 0, total: 0, started_at: '2026-10-18T09:00:00Z', finished_at: '2026-10-18T09:03:48Z' },
    { id: 0, kind: 'cull_shoot', label: 'AI cull · 2026-10-12_Tahoe', priority: 0, done: 0, total: 0, started_at: '2026-10-18T09:04:00Z', finished_at: '2026-10-18T09:10:12Z' },
  ],
};

/** The open Photo's work runs first whatever the order (engine/src/jobs.rs `PRIORITY_FOCUS`). */
export const PRIORITY_FOCUS = 100;

/** Jobs waiting or done, newest first; a failed read is an empty list. */
export const listJobs = (status: 'queued' | 'done', limit: number): Promise<Job[]> =>
  LIVE ? call<Job[]>('list_jobs', { status, limit }).catch(() => []) : Promise.resolve(DEMO_JOBS[status]);

/** Cancel a job; a failure says so in a toast. */
export const cancelJob = (id: number): Promise<void> =>
  LIVE ? call('cancel_job', { job_id: id }).then(() => undefined, toastFailure('Couldn’t cancel')) : Promise.resolve();

/** Run the waiting jobs in this order (the open Photo's work stays first). */
export function reorderJobs(ids: number[]): Promise<void> {
  if (LIVE) return call('reorder_jobs', { job_ids: ids }).then(() => undefined, () => undefined);
  // Demo: keep the new order, as the engine would.
  ids.forEach((id, i) => DEMO_JOBS.queued.forEach((j) => j.id === id && j.priority < PRIORITY_FOCUS && (j.priority = 90 - i)));
  return Promise.resolve();
}

/** Queue the failed jobs again; a failure says so in a toast. */
export const retryFailed = (): Promise<void> =>
  LIVE ? call('retry_failed').then(() => undefined, toastFailure('Couldn’t retry')) : Promise.resolve();

/** Work mode's demo: one job paused while asleep, 63 Suggestions and 37 Denoise waiting. */
const DEMO_QUEUED: Job[] = [
  { id: 99, kind: 'suggest', label: 'Suggestions for DSC08005', priority: 10, done: 0, total: 0, interrupted: 'asleep' },
  ...Array.from({ length: 63 }, (_, i) => ({ id: 100 + i, kind: 'suggest', label: '', priority: 10, done: 0, total: 0 })),
  ...Array.from({ length: 37 }, (_, i) => ({ id: 200 + i, kind: 'denoise', label: '', priority: 2, done: 0, total: 0 })),
];

/** Every queued job, loaded when shown and again whenever the queue changes. */
export function useQueuedJobs(): Job[] {
  const live = useJobs<Job[]>(LIVE, { status: 'queued', limit: 1000 });
  return LIVE ? (live ?? []) : DEMO_QUEUED;
}

/** Exports and Imports not finished (none in the demo). */
export function useRuns(): Run[] {
  const [runs, setRuns] = useState<Run[]>([]);
  useEffect(() => {
    if (!LIVE) return;
    const load = () => void call<Run[]>('list_runs').then(setRuns, () => {});
    load();
    return whileShown(load, 5000);
  }, []);
  return runs;
}
