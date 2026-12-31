// Capture order stays fixed while editing and matches the arrow keys.
import { useState } from 'react';
import { toast } from 'sonner';
import { representativePicks } from '../data/shootLook';
import { errorText } from '../data/errors';
import { go } from '../router';
import { exportDraft } from '../data/exportDraft';
import { useLibrary } from '../store/library';
import { isEdited, picksOf } from '../data/modes';
import type { Photo, Verdict } from '../domain/types';
import { FlagMenu } from './Flags';
import { PhotoView } from './PhotoView';
import { Button } from '@/components/ui/button';

// Scroll only the rail's own list: scrollIntoView would also scroll the stage's ancestors.
// Cull mode's moment rail uses it too. A stable function, so it runs when the row turns on, not every render.
export const keepInView = (el: HTMLElement | null) => {
  const list = el?.closest('.rail-list') as HTMLElement | null;
  if (!el || !list) return;
  if (list.scrollWidth > list.clientWidth) {
    const left = el.getBoundingClientRect().left - list.getBoundingClientRect().left;
    if (left < 4) list.scrollLeft += left - 4;
    else if (left + el.offsetWidth + 4 > list.clientWidth) list.scrollLeft += left + el.offsetWidth + 4 - list.clientWidth;
    return;
  }
  const top = el.offsetTop - list.offsetTop;
  if (top < list.scrollTop) list.scrollTop = top;
  else if (top + el.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = top + el.offsetHeight - list.clientHeight;
};

/** `onFlag` gives each Pick a right-click flag menu, so one can be Rejected from Edit. */
export function PicksRail({ open, onFlag, onRemove }: { open: string; onFlag?: (id: string, v: Verdict) => void; onRemove?: (id: string) => void }) {
  const { state } = useLibrary();
  const picks = picksOf(state);
  const [selection, setSelection] = useState<{ key: string; ids: string[] | null }>();
  const key = picks.map((p) => p.id).join(',');
  const chosen = selection?.key === key ? selection.ids : undefined;
  const suggest = async () => {
    if (chosen) return setSelection(undefined);
    setSelection({ key, ids: null });
    try {
      const ids = await representativePicks(picks.map((p) => p.id));
      setSelection(ids.length ? { key, ids } : undefined);
      if (!ids.length) toast('No more unedited RAW Picks to suggest');
    } catch (e) {
      setSelection(undefined);
      toast(errorText(e));
    }
  };
  const done = picks.filter((p) => isEdited(state, p));
  const personal = done.filter((p) => p.adjustedByYou || state.versions[p.id]?.some((v) => v.by === 'you'));
  const shown = chosen ? chosen.flatMap((id) => picks.filter((p) => p.id === id)) : picks;
  const row = (p: Photo, note: string) =>
    onFlag ? (
      <FlagMenu key={p.id} v="pick" onSet={(x) => onFlag(p.id, x)} onRemove={onRemove && (() => onRemove(p.id))}>
        {tile(p, note)}
      </FlagMenu>
    ) : (
      tile(p, note)
    );
  const tile = (p: Photo, note: string) => (
    <button key={p.id} className={`pick-row ${p.id === open ? 'on' : ''}`} tabIndex={p.id === (chosen && !chosen.includes(open) ? chosen[0] : open) ? 0 : -1}
      onKeyDown={(e) => {
        if (e.metaKey || e.altKey || e.ctrlKey || !['ArrowLeft', 'ArrowRight'].includes(e.key)) return;
        e.preventDefault();
        e.stopPropagation();
        const sibling = e.key === 'ArrowLeft' ? e.currentTarget.previousElementSibling : e.currentTarget.nextElementSibling;
        if (sibling instanceof HTMLButtonElement) sibling.focus();
      }} onClick={() => go({ name: 'edit', id: p.id })} ref={p.id === open ? keepInView : undefined} title={`${p.file} · ${note}`} aria-label={`${p.file}, ${note}`} aria-current={p.id === open} data-testid={`pick-row-${p.id}`}>
      <PhotoView photo={p} size="tile" edits recipe={state.recipes[p.id]} look={state.look} />
    </button>
  );
  return (
    <nav className="picks-rail" aria-label="Picks" data-testid="picks-rail">
      <div className="pick-summary">
        <span className="mono faint" title={`${personal.length} adjusted by you`}>{done.length} of {picks.length} edited</span>
      {picks.length >= 3 && (
        <Button size="sm" variant="ghost" disabled={chosen === null} onClick={() => void suggest()} data-testid="pick-references" title="Find up to three RAW Picks in different light. Edit these first, then use Apply Look.">
          {chosen === null ? 'Reading previews…' : chosen ? 'Show all Picks' : 'Suggest starting photos'}
        </Button>
      )}
      </div>
      <div className="rail-list">
        {chosen && <span className="rail-group">Edit these first, then Apply Look</span>}
        {shown.map((p) => row(p, isEdited(state, p) ? 'edited' : 'not edited'))}
        {!picks.length && <div className="faint rail-empty">No Picks yet. Keep some in Cull (⌘2).</div>}
      </div>
      {picks.length > 0 && (
        <div className="rail-foot">
          <Button variant="default" onClick={() => go({ name: 'export', ids: exportDraft()?.ids })}>
            Export
          </Button>
        </div>
      )}
    </nav>
  );
}
