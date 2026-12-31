// Lightroom-style flags: a Pick flag and a Reject cross. Flags stick: Pick on a Picked Photo keeps
// it Picked (Greg, 2026-11-01); U or Unflagged clears.

import { useLayoutEffect, useRef, type ReactNode } from 'react';
import { CircleSlash, Flag, Trash2, X } from 'lucide-react';
import { calm } from './motion';
import type { Verdict } from '../domain/types';
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuSeparator, ContextMenuTrigger } from '@/components/ui/menu';
import { MenuKeys, Tip, VERDICT_LABEL } from './kit';

export function FlagButtons({ v, onSet, size = 'sm' }: { v: Verdict | null; onSet: (v: Verdict) => void; size?: 'sm' | 'lg' }) {
  const icon = size === 'lg' ? 16 : 13;
  return (
    <div className={`flags ${size}`} role="group" aria-label="Flag" onClick={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}>
      <Tip label="Pick" keys="Z">
        <button className={`flag pick ${v === 'pick' ? 'on' : ''}`} aria-pressed={v === 'pick'} aria-label="Pick" onClick={() => onSet('pick')}>
          <Flag size={icon} strokeWidth={2} fill={v === 'pick' ? 'currentColor' : 'none'} />
          {size === 'lg' && <span>Pick</span>}
        </button>
      </Tip>
      {size === 'lg' && (
        <Tip label="Unflag" keys="U">
          <button className={`flag unflagged ${v === 'unflagged' || !v ? 'on' : ''}`} aria-pressed={v === 'unflagged' || !v} aria-label="Unflagged" onClick={() => onSet('unflagged')}>
            <span>Unflagged</span>
          </button>
        </Tip>
      )}
      <Tip label="Reject" keys="X">
        <button className={`flag reject ${v === 'reject' ? 'on' : ''}`} aria-pressed={v === 'reject'} aria-label="Reject" onClick={() => onSet('reject')}>
          <X size={icon} strokeWidth={2.4} />
          {size === 'lg' && <span>Reject</span>}
        </button>
      </Tip>
    </div>
  );
}

/** Stamp only the mark left visible after auto-advance. A second React render
 * of the whole tile for each key would also rebuild its menus and tooltips. */
export function useTileStamp(v: Verdict | null, enabled: boolean) {
  const ref = useRef<HTMLElement>(null);
  const previous = useRef(v);
  useLayoutEffect(() => {
    const changed = previous.current !== v;
    previous.current = v;
    const tile = ref.current;
    if (!changed || !enabled || !tile || calm() || !v || v === 'unflagged') return;
    const mark = tile.querySelector(tile.matches('.cur, :hover') ? '.flag.on svg' : '.chip');
    if (!mark) return;
    const clear = () => mark.classList.remove('stamp');
    mark.classList.add('stamp');
    mark.addEventListener('animationend', clear, { once: true });
    return () => {
      mark.removeEventListener('animationend', clear);
      clear();
    };
  }, [v, enabled]);
  return ref;
}

export function VerdictChip({ v, you }: { v: Verdict | null; you?: boolean }) {
  if (v !== 'pick' && v !== 'reject') return null;
  return (
    <span className={`chip ${v}`}>
      {v === 'pick' ? <Flag size={10} strokeWidth={2.2} fill="currentColor" /> : <X size={10} strokeWidth={2.6} />}
      <span className="label">{VERDICT_LABEL[v]}</span>
      {you && <span className="you">· you</span>}
    </span>
  );
}

/** A Photo's right-click menu: Pick, Reject, Unflag and, when `onRemove` is given, Remove from
 * Library, with the same keys as everywhere else (Z, X, U). Edit's photo, filmstrip and Picks rail
 * use it, so a frame can be culled without leaving Edit (Greg, 2026-12-12). */
export function FlagMenu({ v, onSet, onRemove, children }: { v: Verdict | null; onSet: (v: Verdict) => void; onRemove?: () => void; children: ReactNode }) {
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
      <ContextMenuContent data-testid="flag-menu">
        <ContextMenuItem onSelect={() => onSet('pick')} disabled={v === 'pick'} data-testid="flag-menu-pick">
          <Flag size={13} /> Pick <MenuKeys keys={['Z']} />
        </ContextMenuItem>
        <ContextMenuItem onSelect={() => onSet('reject')} disabled={v === 'reject'} data-testid="flag-menu-reject">
          <X size={13} /> Reject <MenuKeys keys={['X']} />
        </ContextMenuItem>
        <ContextMenuItem onSelect={() => onSet('unflagged')} disabled={v !== 'pick' && v !== 'reject'} data-testid="flag-menu-unflag">
          <CircleSlash size={13} /> Unflag <MenuKeys keys={['U']} />
        </ContextMenuItem>
        {onRemove && (
          <>
            <ContextMenuSeparator />
            <ContextMenuItem onSelect={onRemove} data-testid="flag-menu-remove">
              <Trash2 size={13} /> Remove from Library…
            </ContextMenuItem>
          </>
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}
