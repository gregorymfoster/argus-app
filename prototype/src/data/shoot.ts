// The open Shoot: the Photos and Stacks the grid, Loupe, Edit and Cull show, the Shoot (or
// Library-wide view) they belong to, and the other Shoots in the sidebar. Screens read these
// values; only the functions here change them, so every way the open Shoot changes (opening
// another, Photos landing during an Import, Remove and its Undo) goes through one place.
//
// The demo Shoot (data/demo.ts) seeds them. Live, data/live.ts asks the engine and hands the
// answer to `showShoot` and `refreshPhotos`.

import type { Photo, Shoot, Stack } from '../domain/types';
import { DEMO_OTHER_SHOOTS, DEMO_PHOTOS, DEMO_SHOOT, DEMO_STACKS } from './demo';

export const SHOOT: Shoot = { ...DEMO_SHOOT };
export const OTHER_SHOOTS: Shoot[] = DEMO_OTHER_SHOOTS.map((s) => ({ ...s }));
export const PHOTOS: Photo[] = DEMO_PHOTOS;
export const STACKS: Stack[] = DEMO_STACKS;
export const PHOTO_BY_ID: Record<string, Photo> = Object.fromEntries(PHOTOS.map((p) => [p.id, p]));
export const STACK_BY_ID: Record<string, Stack> = Object.fromEntries(STACKS.map((s) => [s.id, s]));

/** A Photo's Stack, best frame first (just the Photo when it isn't in one). */
export function stackOf(p: Photo): Photo[] {
  if (!p.stackId) return [p];
  return STACK_BY_ID[p.stackId].photoIds.map((id) => PHOTO_BY_ID[id]).sort((a, b) => (a.stackRank ?? 0) - (b.stackRank ?? 0));
}

function indexPhotos() {
  for (const k of Object.keys(PHOTO_BY_ID)) delete PHOTO_BY_ID[k];
  for (const p of PHOTOS) PHOTO_BY_ID[p.id] = p;
}

/** STACKS and STACK_BY_ID from the Photos' own stackId, best frame first. */
function restack() {
  const stacks = new Map<string, Photo[]>();
  for (const p of PHOTOS) if (p.stackId) stacks.set(p.stackId, [...(stacks.get(p.stackId) ?? []), p]);
  const list = [...stacks].map(([id, ps]) => ({ id, photoIds: ps.sort((a, b) => (a.stackRank ?? 99) - (b.stackRank ?? 99)).map((p) => p.id) }));
  STACKS.splice(0, STACKS.length, ...list);
  for (const k of Object.keys(STACK_BY_ID)) delete STACK_BY_ID[k];
  for (const st of STACKS) STACK_BY_ID[st.id] = st;
}

/** Open `shoot` with these Photos, `others` in the sidebar. */
export function showShoot(shoot: Shoot, photos: Photo[], others: Shoot[]) {
  PHOTOS.splice(0, PHOTOS.length, ...photos);
  indexPhotos();
  restack();
  Object.assign(SHOOT, { ...shoot, count: photos.length });
  OTHER_SHOOTS.splice(0, OTHER_SHOOTS.length, ...others);
}

/** Nothing open: the Library has no Shoots yet. */
export function showNoShoot() {
  showShoot({ id: 'none', name: 'No Shoots yet', count: 0, live: true }, [], []);
}

/** The open Shoot's Photos as they are now (more landed during an Import, or Stacks
 * arrived): in this order, the ones already shown keeping their objects. */
export function refreshPhotos(photos: Photo[]) {
  const next = photos.map((p) => {
    const had = PHOTO_BY_ID[p.id];
    if (!had) return (PHOTO_BY_ID[p.id] = p);
    had.index = p.index;
    had.stackId = p.stackId;
    had.stackRank = p.stackRank;
    return had;
  });
  PHOTOS.splice(0, PHOTOS.length, ...next);
  SHOOT.count = PHOTOS.length;
  restack();
}

/** Take Photos out of the open Shoot, returning how to put them back exactly. */
export function dropPhotos(ids: Set<string>): () => void {
  const gone: [number, Photo][] = PHOTOS.map((p, i) => [i, p] as [number, Photo]).filter(([, p]) => ids.has(p.id));
  const stacks = STACKS.map((s) => ({ s, ids: [...s.photoIds] }));
  for (let i = PHOTOS.length - 1; i >= 0; i--) if (ids.has(PHOTOS[i].id)) PHOTOS.splice(i, 1);
  for (const id of ids) delete PHOTO_BY_ID[id];
  for (const s of STACKS) s.photoIds = s.photoIds.filter((id) => !ids.has(id));
  SHOOT.count = PHOTOS.length;
  return () => {
    for (const [i, p] of gone) {
      PHOTOS.splice(i, 0, p);
      PHOTO_BY_ID[p.id] = p;
    }
    for (const { s, ids: before } of stacks) {
      s.photoIds = before;
      STACK_BY_ID[s.id] = s;
    }
    SHOOT.count = PHOTOS.length;
  };
}

/** Take a Shoot out of the sidebar, returning how to put it back where it was. */
export function dropOtherShoot(id: string): { shoot: Shoot; putBack: () => void } | null {
  const i = OTHER_SHOOTS.findIndex((s) => s.id === id);
  if (i < 0) return null;
  const [shoot] = OTHER_SHOOTS.splice(i, 1);
  return { shoot, putBack: () => void OTHER_SHOOTS.splice(i, 0, shoot) };
}
