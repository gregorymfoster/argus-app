import { useEffect, useState } from 'react';
import { routeSwap } from './ui/motion';
import { loupeBack } from './domain/loupeBack';

export type Route =
  | { name: 'import' }
  | { name: 'cull' }
  | { name: 'loupe'; id: string }
  // Cull mode (⌘2): the Shoot moment by moment. `id` opens on that Stack or Photo.
  // `pass` 2 and on is a Round over the Picks (#/round/2, #/round/2/<id>).
  // `ids` is a selection to go through side by side instead (C in the grid: #/moments/sel/<ids>).
  | { name: 'moments'; id?: string; pass?: number; ids?: string[] }
  // Export mode (⌘4): the Shoot's Picks, or `ids`, a selection (#/export/sel/<ids>).
  | { name: 'export'; ids?: string[] }
  // Work mode (⌘5): Prepare, Run it all and the Queue in full.
  | { name: 'work' }
  | { name: 'edit'; id: string }
  | { name: 'people'; id?: string }
  // What the AI app is asking (screens/Ask.tsx).
  | { name: 'ask' };

function parse(hash: string): Route {
  const [, name, arg, more] = hash.replace(/^#/, '').split('/');
  if (name === 'round' && Number(arg) > 1) return more ? { name: 'moments', pass: Number(arg), id: more } : { name: 'moments', pass: Number(arg) };
  if ((name === 'loupe' || name === 'edit') && arg) return { name, id: arg };
  // Compare was folded into Cull's Survey (Greg, 2026-11-29); an old #/compare link opens it there.
  if ((name === 'compare' && arg) || (name === 'moments' && arg === 'sel')) return { name: 'moments', ids: [...new Set((name === 'compare' ? arg : more ?? '').split(','))] };
  // `cull` is the Library's grid (⌘1), named before the modes; `library` is its alias, and
  // `bursts` the old name of Cull mode.
  if (name === 'moments' || name === 'bursts') return arg ? { name: 'moments', id: arg } : { name: 'moments' };
  if (name === 'people') return arg ? { name, id: arg } : { name };
  // The Look screen was retired (Greg, 2026-11-29: Apply look is the one way); an old link opens the grid.
  if (name === 'library' || name === 'look') return { name: 'cull' };
  if (name === 'export' && arg === 'sel') return { name, ids: (more ?? '').split(',') };
  if (name === 'cull' || name === 'import' || name === 'export' || name === 'work' || name === 'ask') return { name };
  return { name: 'import' };
}

function href(r: Route) {
  if (r.name === 'export' && r.ids) return `#/export/sel/${r.ids.join(',')}`;
  if (r.name === 'moments' && r.ids) return `#/moments/sel/${r.ids.join(',')}`;
  if (r.name === 'moments' && r.pass && r.pass > 1) return `#/round/${r.pass}${r.id ? `/${r.id}` : ''}`;
  return 'id' in r && r.id ? `#/${r.name}/${r.id}` : `#/${r.name}`;
}

// Where Esc in the Loupe returns to when a mode opened it (Cull mode's Space), instead of the grid.
const back = loupeBack<Route>();
if (typeof window !== 'undefined') window.addEventListener('hashchange', () => back.moved(parse(location.hash).name));
export const openFrom = (from: Route, to: Route) => (back.open(from), go(to));
/** The Route to return to, once; null means the grid. */
export const takeBack = (): Route | null => back.take();

/**
 * Where the person is this instant. The screen catches up a frame or a transition later, so a
 * key pressed right after another (⌘→ then ⇧⌘V) reads this, not the last render's Route.
 */
export const routeNow = (): Route => parse(location.hash);

export function go(r: Route) {
  location.hash = href(r);
}

export function useRoute(): Route {
  const [route, setRoute] = useState(() => parse(location.hash));
  useEffect(() => {
    // Screen to screen goes through routeSwap, so the photo can fly between grid and Loupe.
    let cur = parse(location.hash);
    const on = () => {
      const next = parse(location.hash);
      const from = cur;
      cur = next;
      routeSwap(from, next, () => setRoute(next));
    };
    window.addEventListener('hashchange', on);
    return () => window.removeEventListener('hashchange', on);
  }, []);
  return route;
}
