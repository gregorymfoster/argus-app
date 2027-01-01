// The AI cull of the open Shoot, run from the toolbar's AI cull button, the Shoot's menu or
// ⌘K. Progress shows in a toast (and in Background work, ⌘5); the result says what changed,
// with Undo. It used to report into the Agent chat, removed on 2026-11-28.

import { toast } from 'sonner';
import { aiError, liveCull, openShoot, type CullReport } from '../data/live';
import { call } from '../data/backend';
import { PHOTOS, SHOOT } from '../data/shoot';
import type { Verdict } from '../domain/types';
import type { Action, State } from '../store/library';
import { TaskProgress, wasStopped } from './Progress';

const ID = 'cull';
// The result is a new toast: Sonner can't turn a toast drawn from JSX into a plain one in place.
const DONE = 'cull-done';
const LABEL = 'Looking at the whole Shoot';

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

/** What the cull changed, in one line. */
function cullSummary(r: Omit<CullReport, 'summary' | 'rated' | 'stars' | 'batch_id'>): string {
  const parts = [r.picks ? plural(r.picks, 'Pick') : null, plural(r.rejects, 'Reject'), `${r.unflagged} left unflagged`, r.stacks ? plural(r.stacks, 'Stack') : null, r.best?.length ? plural(r.best.length, 'Best Photo') : null];
  const kept = [r.kept_person_verdicts || r.kept_person_ratings ? 'Your own' : null, r.kept_app_verdicts || r.kept_app_ratings ? "your AI app's" : null].filter(Boolean).join(' and ');
  return `${parts.filter(Boolean).join(', ')}.${kept && ` ${kept[0].toUpperCase()}${kept.slice(1)} flags and stars stayed.`}`;
}

let running = false;

/** Live: the engine culls the Shoot, then the grid reloads from the Library. A second ask while one runs does nothing. */
export async function runLiveCull() {
  if (running) return;
  running = true;
  toast.dismiss(DONE);
  toast(<TaskProgress kind="cull" label={LABEL} testId="cull-progress" cancel />, { id: ID, duration: Infinity });
  const t0 = performance.now();
  try {
    const r = await liveCull();
    const secs = ((performance.now() - t0) / 1000).toFixed(0);
    // Reload the grid from the Library first: the redraw remounts the app, toasts included.
    await openShoot(SHOOT.id, location.hash);
    toast.dismiss(ID);
    toast(`Culled the Shoot in ${secs} s`, {
      id: DONE,
      description: cullSummary(r),
      duration: 12000,
      action: {
        label: 'Undo',
        // The cull writes one AI batch. Undo names it: with no id undo_batch reverts the newest AI
        // batch, which is an Auto or Queue job's if one landed after the cull.
        onClick: () => void call('undo_batch', r.batch_id != null ? { batch_id: r.batch_id } : {}).then(() => openShoot(SHOOT.id, location.hash)),
      },
    });
  } catch (e) {
    // Stopped: the cull writes only once it has seen the whole Shoot, so nothing changed.
    toast.dismiss(ID);
    if (wasStopped(e)) toast('Cull stopped', { id: DONE, description: 'Nothing changed: the cull writes Verdicts, stars and Stacks only once it has seen the whole Shoot.', duration: 8000 });
    else toast("Couldn't cull the Shoot", { id: DONE, description: aiError(e), duration: 12000 });
  } finally {
    running = false;
  }
}

/** The demo: the dummy Shoot's own Verdicts and stars, written as one undoable batch. */
export function runDemoCull(state: State, dispatch: React.Dispatch<Action>) {
  const verdicts: Record<string, Verdict> = {};
  const stars: Record<string, number> = {};
  PHOTOS.slice(0, state.imported).forEach((p) => {
    verdicts[p.id] = p.aiVerdict;
    if (p.aiStars) stars[p.id] = p.aiStars;
  });
  const count = (v: Verdict) => Object.values(verdicts).filter((x) => x === v).length;
  const stacks = new Set(PHOTOS.filter((p) => p.stackId).map((p) => p.stackId)).size;
  dispatch({ type: 'cull/start' });
  toast(<TaskProgress kind="cull" label={LABEL} testId="cull-progress" />, { id: ID, duration: Infinity });
  setTimeout(() => {
    dispatch({ type: 'batch', label: 'AI cull', quiet: true, actions: [{ type: 'cull/write', verdicts, stars }] });
    toast.dismiss(ID);
    toast('Culled the Shoot in 2 s', {
      id: DONE,
      description: cullSummary({ picks: count('pick'), rejects: count('reject'), unflagged: count('unflagged'), stacks, best: [], kept_person_verdicts: 0, kept_person_ratings: 0, kept_app_verdicts: 0, kept_app_ratings: 0 }),
      duration: 12000,
      action: { label: 'Undo', onClick: () => dispatch({ type: 'undo' }) },
    });
  }, 1900);
}
