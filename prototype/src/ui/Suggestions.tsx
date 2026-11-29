import { useEffect, useState, type ReactNode } from 'react';
import { Check, Sparkles, X } from 'lucide-react';
import type { Look, Photo, Recipe, Suggestion } from '../domain/types';
import { useSuggestionImage, type TakesJob } from '../data/suggestions';
import { PhotoView } from './PhotoView';
import { Kbd, Slider } from './kit';
import { etaLeft } from './Progress';
import { Button } from '@/components/ui/button';

function Tile({ photo, recipe, look, s, label, title, why, selected, onPick, onPeek }: { photo: Photo; recipe: Recipe; look: Look | null; s: Suggestion | null; label: string; title: string; why: string; selected: boolean; onPick: () => void; onPeek?: (on: boolean) => void }) {
  const url = useSuggestionImage(s, 320);
  return (
    <button className={`take ${selected ? 'sel' : ''}`} onClick={onPick} onMouseEnter={() => onPeek?.(true)} onMouseLeave={() => onPeek?.(false)} aria-pressed={selected} data-testid="take" title={`${title}: ${why}`}>
      <PhotoView photo={photo} size="thumb" recipe={recipe} look={look} rendered={url} />
      <span className="take-title">
        <span className="mono faint">{label}</span>
        <span className="take-name">{title}</span>
        {s?.referenceId && <Sparkles size={11} className="faint" aria-label="Matched to a Hero Photo" />}
        {s?.status === 'accepted' && <Check size={11} style={{ color: 'var(--done)' }} aria-label="Accepted" />}
      </span>
      <span className="take-why">{why}</span>
    </button>
  );
}

/** A take on its way: the photo, dimmed, developing under a shimmer, with its stage. */
function Pending({ photo, recipe, look, n, stage, delay }: { photo: Photo; recipe: Recipe; look: Look | null; n: number; stage: string; delay: number }) {
  return (
    <div className="take pending" data-testid="take-pending" style={{ animationDelay: `${delay}ms` }} aria-label={`Suggestion ${n}: ${stage}`}>
      <div className="take-dev">
        <PhotoView photo={photo} size="thumb" recipe={recipe} look={look} />
        <div className="shimmer" style={{ animationDelay: `${delay * 2}ms` }} />
      </div>
      <span className="take-title">
        <span className="mono faint">+</span>
        <span className="take-name faint">New {n}</span>
      </span>
      <span className="take-why">{stage}</span>
    </div>
  );
}

/** The job as of now: its bar and ETA move between the engine's reads. */
function useLive(job: TakesJob | null): { progress: number | null; eta: number | null; elapsed: number | null } {
  const [, tick] = useState(0);
  useEffect(() => {
    if (!job) return;
    const t = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, [job]);
  if (!job) return { progress: null, eta: null, elapsed: null };
  const since = (Date.now() - job.at) / 1000;
  const eta = job.eta_s == null ? null : Math.max(1, job.eta_s - since);
  if (job.status !== 'running') return { progress: null, eta, elapsed: null };
  const elapsed = (job.elapsed_s ?? 0) + since;
  // The engine's steps, or time against recent takes, whichever is further; never "done".
  const byTime = job.avg_s ? Math.min(0.95, elapsed / job.avg_s) : 0;
  return { progress: Math.max(job.progress ?? 0, byTime), eta, elapsed };
}

/** What the takes on their way are doing, in a few words. */
function jobLine(job: TakesJob, held: string | null): string {
  const what = `Making ${job.takes} ${job.matched ? 'matched Suggestions' : 'Suggestions'}`;
  if (held) return `${what} · ${held}`;
  if (job.status === 'running') return `${what} · ${job.stage}`;
  if (!job.ahead) return `${what} · up next`;
  return `${what} · waiting behind ${job.behind ?? 'other work'}${job.ahead > 1 ? ` and ${job.ahead - 1} more` : ''}`;
}

/** While takes are on their way: a progress bar with the stage, ETA and Cancel. */
function TakesProgress({ job, held, onCancel }: { job: TakesJob; held: string | null; onCancel: () => void }) {
  const { progress, eta, elapsed } = useLive(job);
  const running = job.status === 'running';
  const status = held ?? (running ? job.stage : job.ahead ? `Queued · ${job.ahead} ahead` : 'Starting');
  const time = eta != null ? etaLeft(eta) : elapsed != null ? `${Math.round(elapsed)} s so far` : 'no timing yet';
  return (
    <div className="takes-progress" data-testid="takes-progress" role="status" aria-live="polite">
      <div className="takes-progress-text">
        <span className="takes-progress-stage">{status}</span>
        <span className="mono faint">{time}</span>
      </div>
      <div className={`progress-track ${progress == null ? 'indeterminate' : ''} ${held ? 'held' : ''}`}>
        <div style={progress == null ? undefined : { width: `${Math.round(progress * 100)}%` }} />
      </div>
      <button className="takes-cancel" onClick={onCancel} title="Cancel these Suggestions" aria-label="Cancel these Suggestions" data-testid="cancel-takes">
        <X size={12} />
      </button>
    </div>
  );
}

/**
 * The AI takes, first in Edit's panel (Greg 2026-10-22: one place for the AI, the photo keeps
 * its height): your edit, then the AI's Suggestions, like Lightroom's preset previews. Picking
 * one previews it on the photo at its Amount; nothing is saved until it's accepted.
 */
// The "Hover or Tab" line teaches the takes once: it goes after the first take the person accepts
// (Greg, 2026-11-29: one row of takes, Light higher up).
const LEARNED = 'argus.takes.learned';
const learned = () => {
  try {
    return localStorage.getItem(LEARNED) === '1';
  } catch {
    return false;
  }
};
/** Call when a take is accepted. */
export const noteTakeAccepted = () => {
  try {
    localStorage.setItem(LEARNED, '1');
  } catch {
    // Private windows have no storage: the line just stays.
  }
};

export function TakesPanel({ photo, recipe, look, list, pick, onPick, onPeek, onAccept, amount, onAmount, onDismiss, onMore, onCancel, job, held, waiting, diff }: {
  photo: Photo;
  recipe: Recipe;
  look: Look | null;
  list: Suggestion[];
  /** -1 = your edit. */
  pick: number;
  onPick: (i: number) => void;
  /** Hovering a tile previews it on the photo (-1 = your edit); undefined when the mouse leaves. */
  onPeek?: (i: number | undefined) => void;
  onAccept: () => void;
  /** The picked take's Amount, 0..150 (100 = as proposed). */
  amount: number;
  onAmount: (n: number) => void;
  onDismiss: () => void;
  onMore: () => void;
  onCancel: () => void;
  /** New takes on their way, if any. */
  job: TakesJob | null;
  /** Why the queue isn't running them now ("Paused", "Waiting for the charger"). */
  held: string | null;
  /** Shown when there are no takes yet. */
  waiting: string | null;
  /** What the picked take changes against your edit. */
  diff?: ReactNode;
}) {
  const current = list[pick] ?? null;
  return (
    <section className="dev-block takes-panel" aria-label="Suggestions" data-testid="takes">
      <div className="dev-sub">
        <Sparkles size={12} className="acc" />
        <span style={{ marginLeft: 6, fontWeight: 500 }}>Suggestions</span>
        <span className="grow" />
        {!job && (
          <Button size="sm" variant="ghost" onClick={onMore} data-testid="new-takes">
            New Suggestions <Kbd quiet>R</Kbd>
          </Button>
        )}
      </div>
      {job && <TakesProgress job={job} held={held} onCancel={onCancel} />}
      <span className="dev-note" data-testid="takes-line" hidden={!!job || (!current && list.length > 0 && learned())} title={job ? jobLine(job, held) : undefined}>
        {job ? jobLine(job, held) : current ? current.why : list.length ? <>Hover or <Kbd quiet>Tab</Kbd> to preview a Suggestion. Nothing changes until you accept one.</> : waiting ?? 'None yet'}
      </span>
      {(list.length > 0 || job) && (
        <div className="takes-grid">
          {/* No "Your edit" tile (Greg, 2026-11-29): \ shows your edit, Esc or Dismiss leaves a take. */}
          {list.map((s, i) => (
            <Tile key={s.id} photo={photo} recipe={s.recipe} look={look} s={s} label={String(i + 1)} title={s.title} why={s.why} selected={pick === i} onPick={() => onPick(i)} onPeek={(on) => onPeek?.(on ? i : undefined)} />
          ))}
          {job && Array.from({ length: job.takes }, (_, i) => <Pending key={`${job.id}-${i}`} photo={photo} recipe={recipe} look={look} n={i + 1} stage={held ?? (job.status === 'running' ? job.stage : 'Queued')} delay={i * 90} />)}
        </div>
      )}
      {list.length > 0 && (
        <div className={current ? '' : 'dim'} data-testid="take-amount" title="How strong the Suggestion is: 0 is your edit, 100 the Suggestion. Double-click for 100.">
          <Slider label="Amount" name="Suggestion amount" min={0} max={150} step={5} def={100} value={amount} display={`${amount}%`} onChange={(v) => current && onAmount(Math.round(v))} />
        </div>
      )}
      {current && (
        <div className="row" style={{ gap: 6 }}>
          <Button size="sm" onClick={onAccept} data-testid="accept-take">
            Accept <Kbd>↵</Kbd>
          </Button>
          <Button size="sm" variant="ghost" onClick={onDismiss}>
            Dismiss <Kbd>⌫</Kbd>
          </Button>
        </div>
      )}
      {current && diff}
    </section>
  );
}
