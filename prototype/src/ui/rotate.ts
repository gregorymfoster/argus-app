// Lightroom's Rotate Left / Right (⌘[ ⌘], also Photo › Rotate in the app menu): turn Photos a
// quarter at a time, non-destructively (`crop.turns` in the Recipe, engine geometry.rs), as one
// ⌘Z step however many are selected. The crop turns with the picture, as the engine does.

import { routeNow } from '../router';
import { changePhotos } from '../store/changePhotos';
import { recipeOf, useLibrary, type Action, type State } from '../store/library';
import type { Crop, Recipe } from '../domain/types';
import { useHotkeys } from './hotkeys';
import { useRef } from 'react';

const round = (v: number) => Math.round(v * 1e6) / 1e6;

/** `c` turned `by` quarter turns (positive clockwise); undefined when that leaves no crop. */
export function rotateCrop(c: Crop | undefined, by: number): Crop | undefined {
  let n: Crop = c ?? { angle: 0, x: 0, y: 0, w: 1, h: 1 };
  for (let i = 0; i < (((by % 4) + 4) % 4); i++) {
    // Clockwise: a point (u, v) moves to (1 - v, u).
    n = { turns: ((n.turns ?? 0) + 1) % 4, angle: n.angle, x: round(1 - (n.y + n.h)), y: round(n.x), w: n.h, h: n.w };
  }
  const { turns, ...rest } = n;
  const upright = !turns;
  if (upright && rest.angle === 0 && rest.x === 0 && rest.y === 0 && rest.w === 1 && rest.h === 1) return undefined;
  return upright ? rest : n;
}

/** Whether a Recipe turns its Photo a quarter (or three): its frame is then the other way round. */
export const sideways = (r: Pick<Recipe, 'crop'> | undefined) => (r?.crop?.turns ?? 0) % 2 === 1;

/** Rotate `ids` by `by` quarter turns, as one undoable change. */
export function rotatePhotos(state: State, dispatch: (a: Action) => void, ids: string[], by: number) {
  if (!ids.length) return;
  const label = `${by < 0 ? 'Rotate left' : 'Rotate right'}${ids.length > 1 ? `, ${ids.length} Photos` : ''}`;
  void changePhotos(dispatch, {
    label,
    tool: 'rotate_photos',
    args: { photo_ids: ids.map(Number), by },
    written: () => ids.map(Number),
    local: () =>
      ids.map((id) => {
        const r = recipeOf(state, id);
        const crop = rotateCrop(r.crop, by);
        const { crop: _old, ...rest } = r;
        return { id, recipe: crop ? { ...rest, crop } : rest };
      }),
    by: 'you',
  }).catch(() => {});
}

/**
 * ⌘[ and ⌘] on a screen: `current` is the Photo in front of the person, `targets` the
 * selection (the grid's), which a rotate turns instead when there is one.
 */
export function useRotateKeys(current: string | null, targets: string[]) {
  const { state, dispatch } = useLibrary();
  // Read when the key is pressed: Edit and the Loupe move the URL before the screen.
  const at = useRef({ current, targets, state });
  at.current = { current, targets, state };
  const turn = (by: number) => {
    const r = routeNow();
    const { current, targets, state } = at.current;
    const here = (r.name === 'edit' || r.name === 'loupe') && !targets.length ? r.id : current;
    const ids = targets.length ? targets : here ? [here] : [];
    rotatePhotos(state, dispatch, ids, by);
  };
  useHotkeys('mod+bracketleft', () => turn(-1), { preventDefault: true });
  useHotkeys('mod+bracketright', () => turn(1), { preventDefault: true });
}
