// Cloud originals (ADR 0022): originals kept only in a Google Drive place to free the Mac's
// disk, and the space limit that decides which stay (engine library/places/cloud.rs, the
// tools cloud_originals, set_keep_originals, free_up_space, download_originals,
// touch_original). In the dummy prototype these return sample numbers.

import { useEffect, useMemo, useState } from 'react';
import { call } from './backend';
import { LIVE } from './live';
import { refreshPolls, usePoll } from './poll';
import { useQueued } from './jobs';
import { errorText } from './errors';
import { PHOTOS } from './shoot';
import { STRESS } from './demo';

export type Keep = { keep: 'all' } | { keep: 'limit' | 'working'; limit_bytes: number } | { keep: 'previews' };

export interface Cloud {
  /** Originals only in Drive now, and the disk they freed. */
  photos: number;
  bytes: number;
  /** Originals on this Mac that a Drive place holds, which could leave now. */
  can_free: number;
  can_free_bytes: number;
  photo_ids: number[];
  keep: Keep;
  /** How many the setting frees next (the Queue does it in the background). */
  to_free: number;
}

const GB = 1e9;
let demo: Cloud = { photos: 531, bytes: 53.4 * GB, can_free: 191, can_free_bytes: 20 * GB, photo_ids: [], keep: { keep: 'limit', limit_bytes: 20 * GB }, to_free: 0 };
// `?stress=1` marks every fourth Photo In Drive, so the badge shows in the layout check.
const DEMO_IN_DRIVE = LIVE || !STRESS ? [] : PHOTOS.filter((_, i) => i % 4 === 1).map((p) => p.id);


export function setKeepOriginals(k: Keep) {
  if (LIVE) return call<{ keep: Keep; queued: number }>('set_keep_originals', k);
  demo = { ...demo, keep: k };
  return Promise.resolve({ keep: k, queued: 0 });
}

type Which = { photo_ids?: number[]; shoot_id?: number };
export const freeUpSpace = (w: Which = {}) => (LIVE ? call<{ job_id: number; queued: boolean }>('free_up_space', w) : Promise.resolve({ job_id: 0, queued: true }));
export const downloadOriginals = (w: Which = {}) => (LIVE ? call<{ job_id: number; queued: boolean }>('download_originals', w) : Promise.resolve({ job_id: 0, queued: true }));
/** Opened in Edit: the space limit keeps this original on the Mac a while. */
export const touchOriginal = (photo_id: number) => (LIVE ? call('touch_original', { photo_id }).catch(() => null) : Promise.resolve(null));

/** The limit slider's stops, in GB. */
export const LIMITS = [5, 10, 20, 50, 100, 200, 500];

const useCloudPoll = (ms: number) => usePoll<Cloud>(LIVE ? 'cloud_originals' : null, {}, ms);
const useCloud = () => useCloudPoll(30000);

/** Settings' summary: polled every 5 s live, the sample numbers in the demo. `changed`
 *  re-reads it after the setting moves. */
export function useCloudSummary(): { cloud: Cloud | undefined; changed: () => void } {
  const polled = useCloudPoll(5000);
  const [shown, setShown] = useState<Cloud | undefined>(LIVE ? undefined : demo);
  return {
    cloud: LIVE ? polled : shown,
    changed: () => (LIVE ? refreshPolls('cloud_originals') : setShown({ ...demo })),
  };
}

/** A Google Drive place holds originals, so Shoots offer Free up space and Download. */
export function useDriveHolds(): boolean {
  const c = useCloud();
  return LIVE ? !!c && c.photos + c.can_free > 0 : true;
}

/** Cloud originals by Photo id, for the grid's In Drive badge. Shares Settings' poll. */
export function useInDrive(): (id: string) => boolean {
  const c = useCloud();
  const ids = useMemo(() => new Set(LIVE ? (c?.photo_ids ?? []).map(String) : DEMO_IN_DRIVE), [c]);
  return (id: string) => ids.has(id);
}

export const IN_DRIVE_TITLE = 'Original in Google Drive · downloads when you edit or export';

/** Edit's download of one cloud original. */
export interface Download {
  /** The original is only in Drive, so renders wait for it. */
  waiting: boolean;
  /** downloading: `done`/`total` MB, `left` seconds. stopped: the person stopped it. */
  state: 'none' | 'downloading' | 'stopped' | 'failed';
  done?: number;
  total?: number;
  left?: number | null;
  error?: string;
  stop: () => void;
  start: () => void;
}

interface DownloadJob {
  id: number;
  status: string;
  done: number;
  total: number;
  started_at?: string | null;
  error?: string | null;
}

/** Opening `photoId` in Edit: counts as using its original (the space limit keeps it), and
 *  a cloud original downloads ahead of other work. `?stress=1` shows one part way. */
export function useDownload(photoId: string): Download {
  const inDrive = useInDrive()(photoId);
  const [job, setJob] = useState<number | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [stopped, setStopped] = useState(false);
  useEffect(() => {
    void touchOriginal(Number(photoId));
    setJob(null);
    setFailed(null);
    setStopped(false);
  }, [photoId]);
  const start = () => {
    setJob(null);
    setFailed(null);
    setStopped(false);
    downloadOriginals({ photo_ids: [Number(photoId)] }).then((r) => setJob(r.job_id), (e) => setFailed(errorText(e)));
  };
  useEffect(() => {
    if (LIVE && inDrive && job == null && !failed && !stopped) start();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [photoId, inDrive, job, failed, stopped]);
  // Progress inside the job (MB) leaves jobs_rev alone, so it is asked every second.
  const jobs = useQueued<DownloadJob[]>('list_jobs', LIVE && job != null && inDrive, { kind: 'download_originals', limit: 20 }, 1000);
  const j = jobs?.find((x) => x.id === job);
  useEffect(() => {
    if (j?.status === 'done') refreshPolls('cloud_originals');
    else if (j?.status === 'failed') setFailed(j.error ?? 'The download failed; the original is still safe in Drive.');
  }, [j?.status, j?.error]);
  const stop = () => {
    if (job != null && !failed) void call('cancel_job', { job_id: job }).catch(() => null);
    setJob(null);
    setFailed(null);
    setStopped(true);
  };
  if (!LIVE) return inDrive ? { waiting: false, state: 'downloading', done: 61, total: 129, left: 11, stop: () => undefined, start } : { waiting: false, state: 'none', stop, start };
  if (!inDrive) return { waiting: false, state: 'none', stop, start };
  if (failed) return { waiting: true, state: 'failed', error: failed, stop, start };
  if (stopped) return { waiting: true, state: 'stopped', stop, start };
  const secs = j?.started_at ? (Date.now() - Date.parse(j.started_at)) / 1000 : 0;
  const left = j && j.done > 0 && secs > 0 ? (secs * (j.total - j.done)) / j.done : null;
  return { waiting: true, state: 'downloading', done: j?.done, total: j?.total || undefined, left, stop, start };
}
