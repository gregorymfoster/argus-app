// Live editing: the engine renders the Photo from its original with the Recipe being
// edited (render_photo). Saving is the store's job: each change is an engine batch
// (saveRecipe in live.ts), so ⌘Z is `undo_batch`.

import { emptyRecipe } from '../domain/render';
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { call } from './backend';
import { photoFacts } from './facts';
import type { MaskRef, Recipe } from '../domain/types';

/** Long edge of edit renders; the engine caps it at 1536. */
const EDGE = 1536;

interface Rendered {
  images: string[];
  to_original?: number[];
}

// Update the base only when the caller adopts the corresponding Recipe.
export const savedRevisions = new Map<string, string>();
export const conflicts = new Set<string>();
export async function readSaved(photoId: string) {
  const r = await call<{ recipe: Recipe; revision: string } | null>('read_recipe', { photo_id: Number(photoId) });
  return { recipe: r?.recipe ? { ...emptyRecipe(), ...r.recipe } : null, revision: r?.revision ?? '0' };
}

export async function loadRecipe(photoId: string): Promise<Recipe | null> {
  const r = await readSaved(photoId);
  savedRevisions.set(photoId, r.revision);
  return r.recipe;
}

/** Where the engine would copy from for a Spot at x, y, r on `recipe` (`pick_spot_source`). */
export async function pickSpotSource(photoId: string, recipe: Recipe, x: number, y: number, r: number, avoid: { x: number; y: number }[] = []): Promise<{ x: number; y: number }> {
  const out = await call<{ from: { x: number; y: number } }>('pick_spot_source', { photo_id: Number(photoId), recipe, x, y, r, avoid });
  return out.from;
}

// What a render shows can change without the Recipe changing: AI Denoise's base lands
// minutes after the Amount was set. Bumping this stamp re-renders the open Photo.
let baseStamp = 0;
const baseListeners = new Set<() => void>();

/** A Photo's AI Denoise base just finished: render it again. */
export function baseChanged() {
  baseStamp++;
  for (const l of baseListeners) l();
}

function useBaseStamp() {
  return useSyncExternalStore(
    (l) => {
      baseListeners.add(l);
      return () => baseListeners.delete(l);
    },
    () => baseStamp,
  );
}

/**
 * Long edge of the Drag preview (GLOSSARY.md): while a slider (or anything else) keeps changing the
 * Recipe, the engine renders this small, about 4x cheaper than EDGE, and the full render
 * follows once the change rests (Lightroom's drag preview). Measured with
 * `just drag-latency` (docs/agents/performance.md).
 */
export const DRAG_PREVIEW_EDGE = 768;
/** How long the Recipe rests before the full-size render replaces the drag preview. */
export const SETTLE_MS = 120;

type Job = { photoId: string; recipe: Recipe; seq: number };

/**
 * Render `recipe` whenever it changes, latest wins. Two lanes, each running at most one
 * render with drags in between collapsing into the newest Recipe: every change goes out at
 * DRAG_PREVIEW_EDGE first, so the photo follows a drag, and SETTLE_MS after the last change the
 * full EDGE render replaces it. Opening a Photo (or its AI Denoise base landing) goes
 * straight to the full render. A render older than what is on screen is dropped. Returns the
 * newest render as a data URL (null until the first one lands) and whether a render is in
 * flight.
 */
export function useLiveRender(photoId: string, recipe: Recipe | null, enabled: boolean) {
  // Tagged with its Photo: a render still out when the person moves on is not shown on the next one.
  const [out, setOut] = useState<{ photoId: string; url: string | null; seq: number; matrix?: number[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const state = useRef({
    seq: 0,
    shown: 0,
    lanes: { draft: { running: false, next: null as Job | null }, full: { running: false, next: null as Job | null } },
    settle: 0,
    // A full render is waiting for the Recipe to rest: still busy, so checks don't take the Drag preview for the end state.
    waiting: false,
    last: null as { photoId: string; stamp: number } | null,
  });
  // Compared by content: the store hands out a fresh empty Recipe on every render.
  const json = recipe ? JSON.stringify(recipe) : null;
  const stamp = useBaseStamp();

  useEffect(() => {
    if (!enabled || !json) return;
    const s = state.current;
    const job: Job = { photoId, recipe: JSON.parse(json) as Recipe, seq: ++s.seq };
    const idle = () => !s.waiting && !s.lanes.draft.running && !s.lanes.full.running && !s.lanes.draft.next && !s.lanes.full.next;
    // Each run takes its job from the lane, never from this effect's closure.
    const pump = async (lane: 'draft' | 'full') => {
      const l = s.lanes[lane];
      if (l.running || !l.next) return;
      const j = l.next;
      l.next = null;
      l.running = true;
      setBusy(true);
      try {
        const r = await call<Rendered>('render_photo', { photo_id: Number(j.photoId), recipe: j.recipe, long_edge: lane === 'draft' ? DRAG_PREVIEW_EDGE : EDGE });
        // A draft never replaces the full render of the same Recipe or anything newer.
        const seq = lane === 'full' ? j.seq + 0.5 : j.seq;
        if (seq > s.shown) {
          s.shown = seq;
          setOut({ photoId: j.photoId, url: r.images[0] ?? null, matrix: r.to_original, seq });
        }
      } catch (e) {
        console.error('render failed', e);
      } finally {
        l.running = false;
        void pump(lane);
        setBusy(!idle());
      }
    };
    clearTimeout(s.settle);
    s.waiting = false;
    // A new Photo, or its Denoise base, renders full at once; an edit drafts first.
    const fresh = !s.last || s.last.photoId !== photoId || s.last.stamp !== stamp;
    s.last = { photoId, stamp };
    if (fresh) {
      s.lanes.draft.next = null;
      s.lanes.full.next = job;
      void pump('full');
      return;
    }
    s.lanes.draft.next = job;
    s.waiting = true;
    void pump('draft');
    s.settle = window.setTimeout(() => {
      s.waiting = false;
      s.lanes.full.next = job;
      void pump('full');
    }, SETTLE_MS);
  }, [photoId, json, enabled, stamp]);
  useEffect(() => () => clearTimeout(state.current.settle), []);

  return { url: out?.photoId === photoId ? out.url : null, matrix: out?.photoId === photoId ? out.matrix : undefined, busy };
}

/** Long edge of the Mask images the overlay tints; masks are soft, so this is plenty. */
const MASK_EDGE = 768;

/** A greyscale JPEG (white = in the Mask) as a white PNG whose alpha is the Mask. */
async function toAlpha(jpeg: string): Promise<string> {
  const img = new Image();
  img.src = jpeg;
  await img.decode();
  const c = document.createElement('canvas');
  c.width = img.naturalWidth;
  c.height = img.naturalHeight;
  const g = c.getContext('2d')!;
  g.drawImage(img, 0, 0);
  const d = g.getImageData(0, 0, c.width, c.height);
  for (let i = 0; i < d.data.length; i += 4) {
    d.data[i + 3] = d.data[i];
    d.data[i] = d.data[i + 1] = d.data[i + 2] = 255;
  }
  g.putImageData(d, 0, 0);
  return c.toDataURL('image/png');
}

const maskCache = new Map<string, Promise<string>>();

/** The engine's own Mask (view_mask weights) for one Photo, cached by its description. */
function engineMask(photoId: string, mask: MaskRef, recipe: string, stamp: number): Promise<string> {
  const key = `${photoId}:${stamp}:${recipe}:${JSON.stringify(mask)}`;
  let p = maskCache.get(key);
  if (!p) {
    p = call<Rendered>('view_mask', { photo_id: Number(photoId), mask, long_edge: MASK_EDGE, as: 'weights', recipe: JSON.parse(recipe) }).then((r) => toAlpha(r.images[0]));
    p.catch(() => maskCache.delete(key));
    maskCache.set(key, p);
    while (maskCache.size > 48) maskCache.delete(maskCache.keys().next().value!);
  }
  return p;
}

/**
 * The real Masks of `locals`, as alpha images keyed by local id, for tinting over the
 * engine's render. Only fetched while `enabled` (Masks shown); a Mask that fails is left out.
 */
export function useEngineMasks(photoId: string, draft: Recipe, enabled: boolean) {
  const [out, setOut] = useState<{ key: string; masks: Record<string, string> }>();
  const stamp = useBaseStamp();
  // Range masks see the toned image before local adjustments. Geometry and
  // tone must both come from the displayed draft, even before a save lands.
  const recipe = JSON.stringify({ ...draft, local: [] });
  const json = JSON.stringify(draft.local.map(l => [l.id, l.mask]));
  const key = JSON.stringify([photoId, stamp, recipe, json]);
  useEffect(() => {
    if (!enabled) return;
    let on = true;
    const list = JSON.parse(json) as [string, MaskRef][];
    const timer = window.setTimeout(() => {
      void Promise.all(list.map(([id, m]) => engineMask(photoId, m, recipe, stamp).then(url => [id, url] as const, () => null))).then(got => {
        if (on) setOut({ key, masks: Object.fromEntries(got.filter(g => g !== null)) });
      });
    }, 60);
    return () => { on = false; clearTimeout(timer); };
  }, [photoId, recipe, stamp, json, key, enabled]);
  return out?.key === key ? out.masks : undefined;
}

export interface FoundFace {
  /** Box as fractions of the image: left, top, width, height. */
  x: number;
  y: number;
  w: number;
  h: number;
}

/** The faces the engine's local models find in a Photo, left to right (`analyze_photo`, cached). */
export function findFaces(photoId: string): Promise<FoundFace[]> {
  return photoFacts(photoId).then((r) => r.faces);
}

/** Sizes a zoomed view asks for, so panning and small zoom changes reuse one render. */
const DETAIL_EDGES = [3072, 6144];
const detailCache = new Map<string, Promise<string>>();

/**
 * The sharp render for a zoomed Loupe or Edit view: once the view needs more pixels than
 * `have` (the long edge of what's on screen), render the Photo at that size, up to the
 * original's full size (`render_detail`), after the zoom settles. `recipe` null renders the
 * saved Recipe. Null while not needed, or while the render for the current Recipe is out.
 */
export function useDetailRender(photoId: string, recipe: Recipe | null, need: number, have: number, natural: number, enabled: boolean) {
  const [out, setOut] = useState<{ key: string; photoId: string; json: string; url: string } | null>(null);
  const json = recipe ? JSON.stringify(recipe) : '';
  const stamp = useBaseStamp();
  const edge = need > have * 1.05 ? Math.min(natural, DETAIL_EDGES.find((e) => e >= need) ?? natural) : 0;
  const key = edge > have ? `${photoId}|${edge}|${stamp}|${json}` : '';
  useEffect(() => {
    if (!enabled || !key) return;
    let live = true;
    const t = setTimeout(() => {
      let p = detailCache.get(key);
      if (!p) {
        const args: Record<string, unknown> = { photo_id: Number(photoId), long_edge: edge };
        if (recipe) args.recipe = JSON.parse(json);
        p = call<Rendered>('render_detail', args).then((r) => r.images[0]);
        p.catch(() => detailCache.delete(key));
        detailCache.set(key, p);
        // Full-size JPEGs are big: keep the last few.
        while (detailCache.size > 4) detailCache.delete(detailCache.keys().next().value!);
      }
      p.then((url) => live && setOut({ key, photoId, json, url })).catch((e) => console.error('render_detail failed', e));
    }, 220);
    return () => {
      live = false;
      clearTimeout(t);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, enabled]);
  // A bigger render than needed is still sharp; one for an older Recipe is not shown.
  const ok = out && key && out.json === json && out.photoId === photoId;
  return { url: ok ? out!.url : null, loading: Boolean(enabled && key && out?.key !== key) };
}
