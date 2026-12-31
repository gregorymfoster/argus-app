// Both the foreground window and crash recovery use the same engine loop.
import { useEffect, useRef, useState } from 'react';
import { toast } from 'sonner';
import { call } from './backend';
import { LIVE, liveShootId, isOpenedSet } from './live';
import { review } from './review';
import { exportArgs, learn, shootFolder, type Settings } from './export';
import type { Photo } from '../domain/types';
import { useJobs } from './jobs';
import { refreshPolls } from './poll';
import { errorText } from './errors';

export type ExportScope = 'selected' | 'allPicks' | 'somePicks';
export type ExportReview = {
  expected: Record<string, string>;
  selection: string;
  picks_of?: number;
  allow_rejected?: boolean;
};

async function reviewExport(ids: string[], scope: ExportScope, shoot: number): Promise<ExportReview> {
  const { selection, revisions } = await review(ids);
  // Only a deliberate selection can include Rejects. The engine checks the
  // selection again inside start_run, even when the Export writes just changes.
  return { expected: revisions, selection, allow_rejected: scope === 'selected',
    picks_of: scope === 'allPicks' && shoot ? shoot : undefined };
}
type FileResult = { path: string; bytes?: number; width?: number; height?: number };
export type Outcome = {
  files: FileResult[];
  failed: { photo_id: number; error: string; disk_full?: boolean }[];
  stopped: boolean;
  sending: { to: string; job_id: number }[];
};

export function useExportReview(photos: Photo[], scope: ExportScope) {
  const shoot = liveShootId();
  const ids = photos.map((p) => p.id).join(',');
  const key = ids && [shoot, scope, ids].join('/');
  const [saved, setSaved] = useState<{ key: string; review: ExportReview }>();
  useEffect(() => {
    if (!LIVE || !key) return;
    let active = true;
    void reviewExport(ids.split(','), scope, shoot).then(
      (result) => { if (active) setSaved({ key, review: result }); },
      (e) => { if (active) toast.error(errorText(e)); },
    );
    return () => { active = false; };
  }, [key, ids, scope, shoot]);
  return LIVE ? (saved?.key === key ? saved.review : null) : { expected: {}, selection: '' };
}

type Plan = { destination_free?: number | null; recorded: number; denoise: number; verified: boolean; changes: number[] };

function outputSettings(s: Settings, count: number) {
  const { photo_ids: _, sequence_start: __, ...settings } = exportArgs(s, 0, 1, count);
  return settings;
}

// Reading all the JPEGs is opt-in. Invalidate even an in-flight check when the
// selection, settings or screen changes, including when a full Export starts.
export function useExportPlan(photos: Photo[], s: Settings, expected: ExportReview | null, running: boolean) {
  const key = LIVE && expected && photos.length && !running
    ? JSON.stringify({ photo_ids: photos.map(p => Number(p.id)), ...expected, export: outputSettings(s, photos.length) })
    : '';
  const [state, setState] = useState<{ key: string; plan: Plan; checking?: boolean }>();
  const generation = useRef(0);
  useEffect(() => {
    setState(undefined);
    if (!key) return;
    const current = ++generation.current;
    const timer = setTimeout(() => {
      void call<Plan>('export_plan', JSON.parse(key)).then(plan => {
        if (generation.current === current) setState({ key, plan });
      }, () => {}); // An optional estimate must never block a normal Export.
    }, 180);
    return () => { clearTimeout(timer); generation.current++; };
  }, [key, s.addToPhotos, s.toGoogle]);
  const plan = key === state?.key ? state.plan : undefined;
  async function verify() {
    if (!plan || state?.checking) return;
    const current = generation.current;
    setState({ key, plan, checking: true });
    try {
      const checked = await call<Plan>('export_plan', { ...JSON.parse(key), verify: true });
      if (current !== generation.current) return;
      setState({ key, plan: checked });
      return checked.changes;
    } catch (e) {
      if (current === generation.current) {
        setState({ key, plan: { ...plan, verified: false } });
        toast.error(errorText(e));
      }
    }
  }
  const available = plan && plan.recorded > 0 && !s.addToPhotos && !s.toGoogle;
  return { free: LIVE ? plan?.destination_free ?? null : 106.7e9, denoise: plan?.denoise, available, checking: state?.checking,
    changes: available && plan.verified ? plan.changes : undefined, verify };
}

export const deliveryApp = (to: string) => to === 'apple_photos' ? 'Apple Photos' : 'Google Photos';
type Delivery = { id: number; status: string; args: { to: string }; error?: string; result?: { sent?: number } };
export type PendingDelivery = Delivery & { args: { album?: string; uncertain: string[]; remaining: string[] } };
export function usePendingDeliveries() {
  const jobs = useJobs<Delivery[]>(LIVE, { kind: 'send_photos', status: 'failed', limit: 1000 });
  return (jobs ?? []).filter((job): job is PendingDelivery =>
    'uncertain' in job.args && Array.isArray(job.args.uncertain) && job.args.uncertain.length > 0);
}

export async function reconcileDelivery(job: PendingDelivery, accepted: string[]) {
  try {
    await call('reconcile_delivery', { job_id: job.id, uncertain: job.args.uncertain, accepted });
    toast('Delivery updated');
  } catch (e) {
    toast.error(errorText(e));
  } finally {
    refreshPolls('list_jobs');
  }
}

// Share the jobs_rev subscription with the local result. As a job finishes the
// queued line disappears and its own delivery notification takes over.
const useDeliveryJobs = () => useJobs<Delivery[]>(LIVE, { kind: 'send_photos', limit: 20 });

export function useSending(sending: Outcome['sending']) {
  const jobs = useDeliveryJobs();
  return sending.flatMap(({ to, job_id }) => {
    const status = jobs?.find((job) => job.id === job_id)?.status;
    if (status && status !== 'queued' && status !== 'running') return [];
    return [`${status === 'running' ? 'Sending to' : 'Queued for'} ${deliveryApp(to)}`];
  });
}

export function useDeliveries() {
  const deliveries = useDeliveryJobs();
  const previous = useRef<Map<number, string> | undefined>(undefined);
  useEffect(() => {
    if (!deliveries) return;
    const previousJobs = previous.current;
    previous.current = new Map(deliveries.map((job) => [job.id, job.status]));
    // A small send can finish between polls. Ignore history on mount only.
    if (!previousJobs) return;
    for (const job of deliveries) {
      if (previousJobs.get(job.id) === job.status) continue;
      if (job.status === 'done') toast.success('Added ' + job.result?.sent + ' to ' + deliveryApp(job.args.to), { id: 'send-' + job.id });
      if (job.status === 'failed') toast.error(deliveryApp(job.args.to) + ' delivery incomplete', { id: 'send-' + job.id, description: job.error, duration: Infinity, closeButton: true });
    }
  }, [deliveries]);
}

export async function writeExport(photos: Photo[], s: Settings, expected: ExportReview | undefined,
  progress: (done: number) => void, stopping: () => boolean, sequenceIds?: number[]): Promise<Outcome> {
  if (!LIVE) {
    const files: FileResult[] = [];
    for (let i = 0; i < photos.length && !stopping(); i += 2) {
      await new Promise((res) => setTimeout(res, (window as { __argusExportDelay?: number }).__argusExportDelay ?? 90));
      files.push(...photos.slice(i, i + 2).map((p) => ({ path: p.file })));
      progress(files.length);
    }
    return { files, failed: [], stopped: stopping(), sending: [] };
  }
  const ids = photos.map((p) => p.id);
  const approved = expected ?? await reviewExport(ids, isOpenedSet() ? 'selected' : 'allPicks', liveShootId());
  const settings = outputSettings(s, ids.length);
  const send = s.format === 'original' ? [] : [...(s.addToPhotos ? ['apple_photos'] : []), ...(s.toGoogle ? ['google_photos'] : [])];
  const { run_id } = await call<{ run_id: number }>('start_run', {
    kind: 'export', label: 'Exporting ' + ids.length,
    args: { photo_ids: ids.map(Number), sequence_ids: sequenceIds, ...approved, export: settings, send, album: shootFolder() },
  });
  let polling = false;
  let finished = false;
  const tick = async () => {
    if (polling) return;
    polling = true;
    try {
      const { done } = await call<{ done?: number }>('run_export', { run_id, action: stopping() ? 'stop' : 'status' });
      if (!finished && done != null) progress(done);
    } catch (e) {
      if (stopping()) toast.error(errorText(e), { id: 'export-stop' });
    } finally { polling = false; }
  };
  if (stopping()) await tick();
  const timer = setInterval(() => void tick(), 250);
  try {
    const out = await call<Outcome>('run_export', { run_id });
    for (const x of out.files) if (x.bytes && x.width && x.height) learn(s, x.bytes, x.width * x.height);
    if (out.sending.length) refreshPolls('list_jobs');
    return out;
  } finally {
    finished = true;
    clearInterval(timer);
  }
}
