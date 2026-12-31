import { Clock, Download, Flag, FolderOpen, ImagePlus, Images, Plus, Search, Users } from 'lucide-react';
import { OTHER_SHOOTS, PHOTOS, SHOOT } from '../data/shoot';
import { useRef, useState, type MouseEvent } from 'react';
import { LIVE, inCollection, openShoot, openShootToExport } from '../data/live';
import { openPhotos } from '../data/openPhotos';
import { ShootItem } from './ShootItem';
import { useLibrary, verdictOf } from '../store/library';
import { go, type Route } from '../router';
import { AlbumList } from './Search';
import { useNamedCount } from '../data/people';
import { Tick } from './motion';
import { askMerge } from './Merge';
import { newestShootFirst } from '../domain/shootOrder';

/**
 * The Library sidebar (Design pass v2): search, the Library's views, every Shoot newest
 * first with the open one marked. Background work, the AI meter and updates live in the Status bar. Import sits at the top,
 * where modern Lightroom keeps its + (Design v3, 2026-10-20).
 * Views of one Shoot (grid, loupe, compare, edit) live in the Cull header instead.
 * ⌘-click and ⇧-click select several Shoots, as in Lightroom's Folders, to combine them.
 */
export function Sidebar({ route, onPalette, onExport, onAuto, onCull }: { route: Route; onPalette: () => void; onExport: () => void; onAuto: () => void; onCull: () => void }) {
  const { state, dispatch } = useLibrary();
  const named = useNamedCount();
  const picks = PHOTOS.slice(0, state.imported).filter((p) => verdictOf(state, p.id) === 'pick').length;
  // A rename changes SHOOT / OTHER_SHOOTS in place; the toast re-renders every screen
  // that shows the name (the Cull header too).
  const [, setRenames] = useState(0);
  const renamed = (name: string) => {
    setRenames((n) => n + 1);
    dispatch({ type: 'toast', text: `Renamed to ${name}` });
  };
  // The prototype's dummy data is one Shoot; the real Library opens these views.
  const later = () => dispatch({ type: 'toast', text: 'Library-wide views need a real Library' });
  const collection = inCollection();
  const view = (id: 'all' | 'picks') => (SHOOT.id === id ? go({ name: 'cull' }) : LIVE ? openShoot(id) : later());
  const current = { ...SHOOT, count: state.imported };
  const shoots = (SHOOT.id === 'none' || collection ? OTHER_SHOOTS : [current, ...OTHER_SHOOTS]).slice().sort(newestShootFirst);
  const total = shoots.reduce((n, s) => n + s.count, 0);
  // The newest Import: live Shoot ids grow with each one; dummy Shoots go by name.
  const newest = LIVE ? shoots.reduce<(typeof shoots)[number] | undefined>((a, s) => (!a || Number(s.id) > Number(a.id) ? s : a), undefined) : shoots[0];
  // While an Import fills the open Shoot, its row shows how far along it is.
  // Shoots ⌘- or ⇧-clicked together (ids); a plain click clears it and opens the Shoot.
  const [selection, setSelection] = useState<string[]>([]);
  const anchor = useRef<string>(SHOOT.id);
  const pick = (id: string) => (e: MouseEvent) => {
    const base = selection.length ? selection : shoots.some((s) => s.id === SHOOT.id) ? [SHOOT.id] : [];
    if (e.metaKey || e.ctrlKey) {
      setSelection(base.includes(id) ? base.filter((x) => x !== id) : [...base, id]);
      anchor.current = id;
      return true;
    }
    if (e.shiftKey) {
      const order = shoots.map((s) => s.id);
      const [a, b] = [order.indexOf(anchor.current), order.indexOf(id)];
      setSelection(a < 0 ? [id] : order.slice(Math.min(a, b), Math.max(a, b) + 1));
      return true;
    }
    setSelection([]);
    anchor.current = id;
    return false;
  };
  const chosen = shoots.filter((s) => selection.includes(s.id));
  const combine = (id: string) =>
    chosen.length > 1 && selection.includes(id)
      ? { count: chosen.length, run: () => (askMerge(chosen), setSelection([])) }
      : undefined;
  const importPct = state.importing && state.importTotal ? Math.round((100 * (state.importDone ?? 0)) / state.importTotal) : null;
  return (
    <nav className="sidebar" aria-label="Library">
      <div className="sidebar-top" aria-hidden="true" />
      <button className="search" onClick={onPalette}>
        <Search size={13} />
        Search or jump
        <span className="grow" />
        <span className="hint">⌘K</span>
      </button>
      <button className={`nav-item nav-import ${route.name === 'import' ? 'active' : ''}`} onClick={() => go({ name: 'import' })} data-testid="nav-import">
        <Download size={14} />
        Import
        <span className="hint">⇧⌘I</span>
      </button>
      <button className="nav-item" onClick={() => void openPhotos('files')} data-testid="nav-open-photos" title="Edit photos in place or drop them from Finder">
        <ImagePlus size={14} /> Open photos… <span className="hint">⌘O</span>
      </button>
      <button className="nav-item" onClick={() => void openPhotos('folder')} data-testid="nav-open-folder" title="Edit the photos in this folder without its subfolders">
        <FolderOpen size={14} /> Open folder… <span className="hint">⇧⌘O</span>
      </button>
      <div className="nav-label">Library</div>
      <button className={`nav-item ${SHOOT.id === 'all' && route.name === 'cull' ? 'active' : ''}`} onClick={() => view('all')} aria-current={SHOOT.id === 'all' || undefined} data-testid="nav-all">
        <Images size={14} />
        All photos
        <span className="count">{total.toLocaleString()}</span>
      </button>
      <button className={`nav-item ${SHOOT.id === 'picks' && route.name === 'cull' ? 'active' : ''}`} onClick={() => view('picks')} aria-current={SHOOT.id === 'picks' || undefined} data-testid="nav-picks">
        <Flag size={14} />
        Picks
        <span className="count"><Tick value={SHOOT.id === 'picks' ? state.imported : collection ? '' : picks || ''} /></span>
      </button>
      <button className="nav-item" onClick={() => newest && (newest.id === SHOOT.id ? go({ name: 'cull' }) : LIVE ? openShoot(newest.id) : later())} disabled={!newest}>
        <Clock size={14} />
        Last import
        <span className="count">{newest?.count ?? ''}</span>
      </button>
      <button className={`nav-item ${route.name === 'people' ? 'active' : ''}`} onClick={() => go({ name: 'people' })} aria-current={route.name === 'people' || undefined} data-testid="nav-people">
        <Users size={14} />
        People
        <span className="count">{named ?? ''}</span>
      </button>
      <AlbumList />
      <div className="nav-label row">
        Shoots
        <span className="grow" />
        <button className="nav-add" title="Import a Shoot" aria-label="Import a Shoot" onClick={() => go({ name: 'import' })}>
          <Plus size={13} />
        </button>
      </div>
      <div className="shoot-list">
        {shoots.map((s) =>
          s.id === SHOOT.id ? (
            <ShootItem key={s.id} shoot={s} current active={route.name === 'cull'} progress={importPct} onOpen={() => go({ name: 'cull' })} onExport={onExport} onRenamed={renamed} onAuto={onAuto} onCull={onCull} selected={selection.includes(s.id)} onPick={pick(s.id)} combine={combine(s.id)} />
          ) : (
            <ShootItem
              key={s.id}
              shoot={s}
              onOpen={() => (LIVE ? openShoot(s.id) : dispatch({ type: 'toast', text: 'The prototype has one Shoot' }))}
              onExport={() => (LIVE ? openShootToExport(s.id) : dispatch({ type: 'toast', text: 'The prototype has one Shoot' }))}
              onRenamed={renamed}
              selected={selection.includes(s.id)}
              onPick={pick(s.id)}
              combine={combine(s.id)}
            />
          ),
        )}
      </div>
    </nav>
  );
}
