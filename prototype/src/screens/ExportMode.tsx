// Export mode (⌘4, its own mode: Greg 2026-11-01; the one Export since 2026-11-29, when the
// ⌘E dialog went): presets and settings around every Photo that will go out, so you see what
// leaves before it does. Picks of the open Shoot by default, or the selection ⌘E was pressed
// on (`only`); ⌫ leaves one out. A line flags Picks that aren't
// finished (a Shoot match waiting, or no edit) with a one-click fix.

import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import { exportDraft, rememberExport, forgetExport } from '../data/exportDraft';
import { useHotkeys } from '@/ui/hotkeys';
import { AlertCircle, Check, Upload, Flag, Undo2 } from 'lucide-react';
import { PHOTO_BY_ID, SHOOT } from '../data/shoot';
import { useLibrary } from '../store/library';
import { isEdited, picksOf } from '../data/modes';
import { go } from '../router';
import { PhotoView } from '../ui/PhotoView';
import { ExportModeBody } from '../ui/Export';
import { HeadLead, Hints, ModeSwitch } from '../ui/ViewBar';
import { Kbd, ESC_OUTSIDE_DIALOGS } from '../ui/kit';
import { EmptyState } from '../ui/Empty';
import { Button } from '@/components/ui/button';
import { StatusFoot } from '../ui/StatusBar';
import { FinishShoot } from '../ui/Finish';
import { LIVE } from '../data/live';

export function ExportScreen({ only }: { only?: string[] }) {
  const { state } = useLibrary();
  const chosen = only && [...new Set(only)].map(id => PHOTO_BY_ID[id]);
  const picks = chosen ?? picksOf(state);
  const what = chosen?.length ? 'selected' : 'Picks';
  const [saved] = useState(() => exportDraft(only ?? picks.map(p => p.id)));
  const [out, setOut] = useState<Set<string>>(() => saved?.out ?? new Set());
  const [focus, setFocus] = useState<string | null>(saved?.focus ?? null);
  const grid = useRef<HTMLDivElement>(null);
  const order = useMemo(() => picks.map(p => p.id), [picks]);
  const top = useRef(saved?.top ?? 0);
  useLayoutEffect(() => {
    if (grid.current) grid.current.scrollTop = top.current;
  }, []);
  useLayoutEffect(() => {
    rememberExport(order, out, focus, top.current);
  });
  const open = (id: string) => {
    rememberExport(order, out, id, grid.current?.scrollTop ?? 0);
    go({ name: 'edit', id });
  };
  const photos = picks.filter((p) => !out.has(p.id));
  const bare = photos.filter((p) => !isEdited(state, p));
  const toggleOut = (id: string) => setOut((o) => (o.has(id) ? new Set([...o].filter((x) => x !== id)) : new Set([...o, id])));

  const allPicks = () => {
    forgetExport();
    setOut(new Set());
    setFocus(null);
    go({ name: 'export' });
  };
  useHotkeys('mod+shift+e', allPicks, { preventDefault: true });
  useHotkeys(['backspace', 'delete'], () => focus && toggleOut(focus), { preventDefault: true }, [focus]);
  useHotkeys(['escape', 'g'], () => go({ name: 'cull' }), ESC_OUTSIDE_DIALOGS);

  const middle = (changes?: Set<string>) => (
    <div className="export-photos" data-testid="export-photos">
      {bare.length > 0 && (
        <div className="export-warn" data-testid="export-warn">
          <AlertCircle size={12} />
          <span className="trunc">
            {bare.length} not edited
          </span>
          <span className="grow" />
          <Button variant="ghost" size="sm" onClick={() => open(bare[0].id)}>
            Open in Edit <Kbd quiet>⌘3</Kbd>
          </Button>
        </div>
      )}
      {picks.length ? (
        <div className="export-grid" ref={grid} onScroll={(e) => {
          top.current = e.currentTarget.scrollTop;
          rememberExport(order, out, focus, top.current);
        }}>
          {picks.map((p) => {
            const left = out.has(p.id);
            // "not edited" only stands out once some Picks are: on a fresh Shoot it would be on every tile.
            const note = left ? 'left out' : changes?.has(p.id) ? 'to export' : bare.length < photos.length && !isEdited(state, p) ? 'not edited' : null;
            return (
              <figure key={p.id} className={`export-tile ${left ? 'left-out' : ''} ${focus === p.id ? 'focus' : ''}`} onClick={() => setFocus(p.id)} tabIndex={0} role="button" aria-pressed={!left} aria-label={p.file + (left ? ', left out' : ', included')} onFocus={() => setFocus(p.id)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') open(p.id);
                  if (e.key === ' ') { e.preventDefault(); e.stopPropagation(); toggleOut(p.id); }
                }} onDoubleClick={() => open(p.id)} data-testid={`export-${p.id}`}>
                <PhotoView photo={p} size="tile" edits recipe={state.recipes[p.id]} look={state.look} />
                <span className="corner">{left ? <Undo2 size={10} /> : chosen ? <Check size={10} strokeWidth={2.2} /> : <Flag size={10} strokeWidth={2.2} />}</span>
                {note && <span className={`export-note ${left ? '' : 'warn'}`}>{note}</span>}
                <figcaption className="mono trunc">{p.file}</figcaption>
              </figure>
            );
          })}
        </div>
      ) : (
        <EmptyState art="tray" title="No Picks to export yet" testId="export-empty">
          Keep the best of each moment in Cull first.
          <Button size="sm" onClick={() => go({ name: 'moments' })}>
            Cull <Kbd>⌘2</Kbd>
          </Button>
        </EmptyState>
      )}
    </div>
  );

  return (
    <div className="panel main view" style={{ flexDirection: 'column', borderRadius: 0, border: 'none', background: 'var(--bg)' }} data-testid="export-screen">
      <ExportModeBody
        mode={{
          photos,
          scope: chosen ? 'selected' : photos.length === picks.length ? 'allPicks' : 'somePicks',
          middle,
          head: ({ n, facts, start, running }) => (
            <header className="panel-head view-head">
              <HeadLead>
                <span className="view-file">{n === picks.length ? `${n} ${what}` : `${n} of ${picks.length} ${what}`}</span>
                <span className="mono faint view-meta trunc">{SHOOT.name}</span>
              </HeadLead>
              <ModeSwitch mode="export" />
              <span className="grow" />
              <span className="faint view-meta wide-only export-facts">{facts}</span>
              <FinishShoot shootId={LIVE ? Number(SHOOT.id) || null : 1} shootName={SHOOT.name} />
              <Button size="sm" variant="default" onClick={start} disabled={!n || running} data-testid="export-start">
                <Upload size={12} /> Export {n} <Kbd>⌘↵</Kbd>
              </Button>
            </header>
          ),
        }}
      />
      <StatusFoot className="view-foot">
        <span aria-live="polite">{photos.length} included{out.size ? ` · ${out.size} left out` : ''}</span>
        {(chosen || out.size > 0) && (
          <Button size="sm" variant="ghost" data-testid="export-all-picks" onClick={allPicks}>All Picks</Button>
        )}
        <span className="grow" />
        <Hints items={[['⌫', 'Leave out'], ['⌘↵', 'Export'], ['⌘3', 'Edit'], ['Esc', 'Library']]} />
      </StatusFoot>
    </div>
  );
}
