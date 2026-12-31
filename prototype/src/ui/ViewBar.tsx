// The pieces of the v2 one-line header (Design pass v2): the icon view switch, Lightroom's
// G / E / C / D. the Loupe and any screen share
// them.

import type { ReactNode } from 'react';
import { Columns2, LayoutGrid, SlidersHorizontal, Square } from 'lucide-react';
import { go, routeNow } from '../router';
import { isOpenedSet } from '../data/live';
import { exportDraft } from '../data/exportDraft';
import { useLibrary } from '../store/library';
import { cullProgress, currentPass, editTarget, isEdited, editPhotos, type Mode } from '../data/modes';
import { SHOOT } from '../data/shoot';
import { Kbd, Tip } from './kit';

export type View = 'grid' | 'loupe' | 'compare' | 'edit';

/** Grid, Loupe, Side by side and Edit for `id`; Side by side needs `compareIds` (a Stack or a selection). */
export function ViewSwitch({ view, id, compareIds }: { view: View; id?: string; compareIds?: string[] }) {
  const items: { v: View; label: string; key: string; icon: ReactNode; to?: () => void }[] = [
    { v: 'grid', label: 'Grid', key: 'G', icon: <LayoutGrid size={12} />, to: () => go({ name: 'cull' }) },
    { v: 'loupe', label: 'Loupe', key: 'E', icon: <Square size={12} />, to: id ? () => go({ name: 'loupe', id }) : undefined },
    { v: 'compare', label: 'Side by side', key: 'C', icon: <Columns2 size={12} />, to: compareIds && compareIds.length > 1 ? () => go(id && compareIds.includes(id) ? { name: 'moments', id } : { name: 'moments', ids: compareIds }) : undefined },
    { v: 'edit', label: 'Edit', key: 'D', icon: <SlidersHorizontal size={12} />, to: id ? () => go({ name: 'edit', id }) : undefined },
  ];
  return (
    <span className="view-switch" role="group" aria-label="View">
      {items.map((i) => (
        <Tip key={i.v} label={i.label} keys={i.key}>
          <button className={i.v === view ? 'on' : ''} aria-label={`${i.label} (${i.key})`} aria-pressed={i.v === view} disabled={!i.to && i.v !== view} onClick={() => i.v !== view && i.to?.()}>
            {i.icon}
          </button>
        </Tip>
      ))}
    </span>
  );
}

/** Go to a mode, as ⌘1 to ⌘5 and the mode switch do. `current` is the Photo in hand. */
export function goMode(mode: Mode, state: ReturnType<typeof useLibrary>['state'], dispatch: ReturnType<typeof useLibrary>['dispatch'], current?: string) {
  if (mode === 'library') return go({ name: 'cull' });
  if (mode === 'cull') {
    const pass = currentPass();
    return go({ name: 'moments', ...(current ? { id: current } : {}), ...(pass > 1 ? { pass } : {}) });
  }
  if (mode === 'export') {
    if (routeNow().name === 'export') return;
    const review = routeNow().name === 'edit' ? exportDraft() : undefined;
    return go({ name: 'export', ids: review?.ids });
  }
  if (mode === 'edit' && routeNow().name === 'export') {
    const draft = exportDraft();
    const id = draft?.focus ?? draft?.ids.find(i => !draft.out.has(i));
    if (id) return go({ name: 'edit', id });
  }
  if (mode === 'work') return go({ name: 'work' });
  const id = editTarget(state, current);
  if (id) return go({ name: 'edit', id });
  dispatch({ type: 'toast', text: 'No Picks yet: keep some in Cull (⌘2) first' });
}

/** Library ⌘1 · Cull ⌘2 · Edit ⌘3 · Export ⌘4, as words with Cull's and Edit's progress: where every header starts
 *  (as Lightroom Classic's Library and Develop). `current` is the Photo in hand, if any. */
export function ModeSwitch({ mode, current }: { mode: Mode; current?: string }) {
  const { state, dispatch } = useLibrary();
  const cull = cullProgress(state);
  const picks = editPhotos(state);
  const edited = picks.filter((p) => isEdited(state, p)).length;
  // Four steps, as words at every width (Greg, 2026-11-29). Work is not a step of the flow: it
  // opens from the Status bar and ⌘5, and its own header shows the switch with nothing on.
  const review = mode === 'edit' ? exportDraft() : undefined;
  const items: { m: Mode; label: string; keys: string; count?: string; tip: string }[] = [
    { m: 'library', label: 'Library', keys: '⌘1', tip: 'Browse the Shoot: grid and Loupe' },
    { m: 'cull', label: 'Cull', keys: '⌘2', count: cull.total ? `${cull.done}/${cull.total}` : undefined, tip: 'Keep the best of each moment, side by side' },
    { m: 'edit', label: 'Edit', keys: '⌘3', count: picks.length ? `${edited}/${picks.length}` : undefined, tip: isOpenedSet() ? 'Edit opened photos' : 'Edit the Picks' },
    { m: 'export', label: 'Export', keys: '⌘4', tip: review ? `Return to Export · ${review.ids.length - review.out.size}` : isOpenedSet() ? 'Export opened photos' : 'Export the Picks' },
  ];
  return (
    <span className="mode-switch" role="group" aria-label="Mode" data-testid="mode-switch">
      {items.map((i) => (
        <Tip key={i.m} label={i.tip} keys={i.keys}>
          <button className={i.m === mode ? 'on' : ''} aria-pressed={i.m === mode} aria-label={i.label} onClick={() => i.m !== mode && goMode(i.m, state, dispatch, current)} data-testid={`mode-${i.m}`}>
            <span className="mode-label">{i.label}</span>
            {/* As wide as it will ever get (26/26), so a count ticking from 9 to 10 moves nothing after it. */}
            {i.count && <span className="mono count" style={{ minWidth: `${i.count.split('/')[1].length * 2 + 1}ch` }}>{i.count}</span>}
          </button>
        </Tip>
      ))}
    </span>
  );
}

/** The head of the left column for a screen that has none (Export, Work, Loupe,
 *  Edit in a narrow window): `--rail-w` wide, so the mode switch after it sits where it does over
 *  the sidebar or a rail, and never moves between modes (Greg, 2026-11-02). */
export function HeadLead({ children, className = '' }: { children?: ReactNode; className?: string }) {
  return <span className={`head-lead ${className}`}>{children}</span>;
}

/** The mode switch (in the Library), then a hairline: where the Loupe's header
 *  starts. G still goes back to the grid. */
export function BackToGrid({ current }: { current?: string }) {
  return (
    <>
      <HeadLead>
        <span className="view-file trunc">{SHOOT.name}</span>
      </HeadLead>
      <ModeSwitch mode="library" current={current} />
      <span className="vsep" />
    </>
  );
}

/** A row of key hints: ["Space", "100%"], ["← →", "Move"]… */
export function Hints({ items }: { items: [keys: string, label: string][] }) {
  return (
    <span className="hints">
      {items.map(([keys, label], i) => (
        <span key={label} className="hint">
          {i > 0 && <span className="dot">·</span>}
          {keys.split(' ').map((k) => (
            <Kbd key={k} quiet>{k}</Kbd>
          ))}
          <span>{label}</span>
        </span>
      ))}
    </span>
  );
}
