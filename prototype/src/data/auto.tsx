// Lightroom's Auto: exposure, tone, white balance and vibrance worked out from each Photo's
// own light. Live, the engine's `auto_edit` tool measures the real render; in the demo a
// stand-in derived from the Photo keeps the screens clickable.

import type { Adjust, Recipe } from '../domain/types';
import { toast } from 'sonner';
import type { Action } from '../store/library';
import { TaskProgress } from '../ui/Progress';
import { LIVE, asPerson } from './live';
import { FIXES } from '../domain/presets';
import { errorText } from './errors';

/** A plausible Auto for a demo Photo, stable per id. */
function demoAuto(id: string): Adjust {
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  const r = (n: number) => ((h >>> n) % 21) - 10; // -10..10
  return { exposure: Math.round(r(0) * 4) / 100 + 0.15, contrast: 8 + r(3), highlights: -25 + r(6), shadows: 22 + r(9), whites: 12 + r(12), blacks: -8 + r(15) / 2, temp: r(18), tint: Math.round(r(21) / 3), vibrance: 12 };
}

/** The demo's Auto on a Photo whose Recipe is `r`. */
export const demoAutoRecipe = (id: string, r: Recipe): Recipe => ({ ...r, global: { ...r.global, ...demoAuto(id) } });

/** Quick fixes Auto added (engine quick_fixes), by name with how many Photos got each. */
export type FixesAdded = { name: string; photos: number }[];
function fixesAdded(photos: { fixes?: { id: string }[] }[]): FixesAdded {
  return FIXES.map((f) => ({ name: f.name, photos: photos.filter((p) => p.fixes?.some((x) => x.id === f.id)).length })).filter((f) => f.photos);
}
/** "Brighten faces on 3, Lift shadows on 1", or "Brighten faces" for one Photo. */
export function fixesLine(fixes: FixesAdded, one = false): string {
  return fixes.map((f) => (one ? f.name : `${f.name} on ${f.photos}`)).join(', ');
}

/** Auto on these Photos as one undoable step. */
export function autoAction(ids: string[], recipeOf: (id: string) => Recipe, onDone?: (applied: number, fixes: FixesAdded) => void): Action {
  const label = ids.length === 1 ? 'Auto' : `Auto on ${ids.length} Photos`;
  if (LIVE) {
    const batch = asPerson('auto_edit', { photo_ids: ids.map(Number) }, label, (r) => {
      const photos = (r.photos as Record<string, { fixes?: { id: string }[] }>) ?? {};
      const done = Object.keys(photos).map(Number);
      onDone?.(done.length, fixesAdded(Object.values(photos)));
      return done;
    });
    return { type: 'engine/saved', label, batch };
  }
  return {
    type: 'batch',
    label,
    actions: ids.map((id) => {
      return { type: 'recipe/set', id, recipe: demoAutoRecipe(id, recipeOf(id)), label: 'Auto', by: 'you' };
    }),
  };
}

/**
 * Auto from a screen (Auto all, ⇧A, the Shoot menu, ⌘K): one undoable step. The engine's
 * progress row shows in a toast while it measures each Photo, then the toast says what it did,
 * with Undo.
 */
const PROGRESS = 'auto-progress';
const DONE = 'auto-done';
/** Sonner sends a dismissal on the next animation frame and applies it a frame later: run `f` after both. */
const afterDismiss = (f: () => void) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(f)));

export function runAuto(ids: string[], recipeOf: (id: string) => Recipe, dispatch: (a: Action) => void) {
  if (!ids.length) return;
  let applied = ids.length;
  let fixes: FixesAdded = [];
  const action = autoAction(ids, recipeOf, (n, f) => {
    applied = n;
    fixes = f;
  });
  // The result toast below says what Auto did, with Undo: no generic one from the store.
  dispatch(action.type === 'batch' ? { ...action, quiet: true } : action);
  const what = (n: number) => `${n} Photo${n === 1 ? '' : 's'}`;
  const t0 = performance.now();
  if (action.type === 'engine/saved') toast(<TaskProgress kind="auto" label={`Auto on ${what(ids.length)}`} testId="auto-progress" cancel />, { id: PROGRESS, duration: Infinity });
  const finish = () => {
    // Sonner can't turn a toast drawn from JSX into a plain one in place: a new toast replaces it.
    toast.dismiss(PROGRESS);
    const secs = ((performance.now() - t0) / 1000).toFixed(1);
    // Cancel stops between Photos; the ones done keep their Auto, undoable as one step.
    const stopped = applied < ids.length;
    const title = stopped ? `Auto stopped after ${what(applied)} of ${ids.length}` : `Auto applied to ${what(ids.length)} in ${secs} s`;
    const description = stopped ? 'Auto applied to those; the rest are as they were.' : `Exposure, tone and white balance from each one's own light${fixes.length ? `, plus gentle Quick fixes where they fit (${fixesLine(fixes)})` : ''}.`;
    // Its own id: under the shared 'argus' one, the next store toast (a flag, a background job's
    // note) replaced it in place, taking its Undo with it (Mac release run, 2026-11-30). And only
    // once the dismissal has landed: Auto on one Photo can finish in the tick its progress toast
    // mounts, and in WebKit the result shown that same tick never appeared (Mac, 2026-12-01).
    afterDismiss(() => toast(title, { id: DONE, duration: 12000, description, action: applied ? { label: 'Undo', onClick: () => dispatch({ type: 'undo' }) } : undefined }));
  };
  if (action.type !== 'engine/saved') return finish();
  action.batch.then(
    () => finish(),
    (e) => (toast.dismiss(PROGRESS), afterDismiss(() => toast.error('Auto failed', { id: DONE, description: errorText(e) }))),
  );
}
