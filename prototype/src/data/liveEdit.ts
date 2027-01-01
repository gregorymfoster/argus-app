// Live editing: the engine renders the Photo from its original with the Recipe being
// edited (render_photo). Saving is the store's job: each change is an engine batch
// (saveRecipe in live.ts), so ⌘Z is `undo_batch`.

import { VIEW_EDGE, dragPace } from "../domain/dragEdge";
import { emptyRecipe } from "../domain/render";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { call } from "./backend";
import { LIVE } from "./live";
import { photoFacts } from "./facts";
import { usePoll } from "./poll";
import type { MaskRef, Photo, Recipe } from "../domain/types";

interface Rendered {
  images: string[];
  to_original?: number[];
  denoise?: { state: string };
  tile?: Omit<DetailTile, "url">;
}

// Update the base only when the caller adopts the corresponding Recipe.
export const savedRevisions = new Map<string, string>();
export const conflicts = new Set<string>();
export async function readSaved(photoId: string) {
  const r = await call<{ recipe: Recipe; revision: string } | null>(
    "read_recipe",
    { photo_id: Number(photoId) },
  );
  return {
    recipe: r?.recipe ? { ...emptyRecipe(), ...r.recipe } : null,
    revision: r?.revision ?? "0",
  };
}

export async function loadRecipe(photoId: string): Promise<Recipe | null> {
  const r = await readSaved(photoId);
  savedRevisions.set(photoId, r.revision);
  return r.recipe;
}

/** Where the engine would copy from for a Spot at x, y, r on `recipe` (`pick_spot_source`). */
export async function pickSpotSource(
  photoId: string,
  recipe: Recipe,
  x: number,
  y: number,
  r: number,
  avoid: { x: number; y: number }[] = [],
): Promise<{ x: number; y: number }> {
  const out = await call<{ from: { x: number; y: number } }>(
    "pick_spot_source",
    { photo_id: Number(photoId), recipe, x, y, r, avoid },
  );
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

/** How long the Recipe rests before the full-size render replaces a small Drag preview. */
const SETTLE_MS = 120;
/** What renders cost on this Mac lately, whichever Photo is open. */
const pace = dragPace();

type Job = { photoId: string; recipe: Recipe; seq: number };

/**
 * Render `recipe` whenever it changes, latest wins. Two lanes, each running at most one
 * render with drags in between collapsing into the newest Recipe: every change goes out as a
 * Drag preview first (GLOSSARY.md), so the photo follows a drag, and SETTLE_MS after the last
 * change the full VIEW_EDGE render replaces it, unless the preview was that size already
 * (domain/dragEdge.ts). Opening a Photo (or its AI Denoise base landing) goes straight to the
 * full render. A render older than what is on screen is dropped. Returns the
 * newest render as a data URL (null until the first one lands) and whether a render is in
 * flight.
 */
export function useLiveRender(
  photoId: string,
  recipe: Recipe | null,
  enabled: boolean,
) {
  // Tagged with its Photo: a render still out when the person moves on is not shown on the next one.
  const [out, setOut] = useState<{
    photoId: string;
    url: string | null;
    seq: number;
    matrix?: number[];
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const state = useRef({
    seq: 0,
    shown: 0,
    lanes: {
      draft: { running: false, next: null as Job | null },
      full: { running: false, next: null as Job | null },
    },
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
    const job: Job = {
      photoId,
      recipe: JSON.parse(json) as Recipe,
      seq: ++s.seq,
    };
    const idle = () =>
      !s.waiting &&
      !s.lanes.draft.running &&
      !s.lanes.full.running &&
      !s.lanes.draft.next &&
      !s.lanes.full.next;
    // Each run takes its job from the lane, never from this effect's closure.
    const pump = async (lane: "draft" | "full") => {
      const l = s.lanes[lane];
      if (l.running || !l.next) return;
      const j = l.next;
      l.next = null;
      l.running = true;
      setBusy(true);
      const edge = lane === "draft" ? pace.edge() : VIEW_EDGE;
      const sent = performance.now();
      try {
        const r = await call<Rendered>("render_photo", {
          photo_id: Number(j.photoId),
          recipe: j.recipe,
          long_edge: edge,
        });
        pace.took(edge, performance.now() - sent);
        const full = edge === VIEW_EDGE;
        if (full && s.waiting && j.seq === s.seq) {
          clearTimeout(s.settle);
          s.waiting = false;
        }
        // A small one never replaces the full render of the same Recipe or anything newer.
        const seq = full ? j.seq + 0.5 : j.seq;
        if (seq > s.shown) {
          s.shown = seq;
          setOut({
            photoId: j.photoId,
            url: r.images[0] ?? null,
            matrix: r.to_original,
            seq,
          });
        }
      } catch (e) {
        console.error("render failed", e);
      } finally {
        l.running = false;
        void pump(lane);
        setBusy(!idle());
      }
    };
    clearTimeout(s.settle);
    s.waiting = false;
    // A new Photo, or its Denoise base, renders full at once; an edit drafts first.
    const fresh =
      !s.last || s.last.photoId !== photoId || s.last.stamp !== stamp;
    s.last = { photoId, stamp };
    if (fresh) {
      s.lanes.draft.next = null;
      s.lanes.full.next = job;
      void pump("full");
      return;
    }
    s.lanes.draft.next = job;
    s.waiting = true;
    void pump("draft");
    s.settle = window.setTimeout(() => {
      s.waiting = false;
      s.lanes.full.next = job;
      void pump("full");
    }, SETTLE_MS);
  }, [photoId, json, enabled, stamp]);
  useEffect(() => () => clearTimeout(state.current.settle), []);

  return {
    url: out?.photoId === photoId ? out.url : null,
    matrix: out?.photoId === photoId ? out.matrix : undefined,
    busy,
  };
}

/** Long edge of the Mask images the overlay tints; masks are soft, so this is plenty. */
const MASK_EDGE = 768;

/** A greyscale JPEG (white = in the Mask) as a white PNG whose alpha is the Mask. */
async function toAlpha(jpeg: string): Promise<string> {
  const img = new Image();
  img.src = jpeg;
  await img.decode();
  const c = document.createElement("canvas");
  c.width = img.naturalWidth;
  c.height = img.naturalHeight;
  const g = c.getContext("2d")!;
  g.drawImage(img, 0, 0);
  const d = g.getImageData(0, 0, c.width, c.height);
  for (let i = 0; i < d.data.length; i += 4) {
    d.data[i + 3] = d.data[i];
    d.data[i] = d.data[i + 1] = d.data[i + 2] = 255;
  }
  g.putImageData(d, 0, 0);
  return c.toDataURL("image/png");
}

const maskCache = new Map<string, Promise<string>>();

/**
 * Throws a sentence when `text` names nothing Argus can select on this Photo: the engine's
 * (which words work without Deep mode's models), or, with them, that it found none here.
 * Demo Photos take any words.
 */
export async function checkWords(photoId: string, text: string): Promise<void> {
  if (!LIVE) return;
  const r = await call<Rendered & { coverage?: number }>("view_mask", {
    photo_id: Number(photoId),
    mask: { kind: "words", text },
    long_edge: MASK_EDGE,
    as: "weights",
  });
  if ((r.coverage ?? 1) < 0.0005)
    throw new Error(
      `Found no ${text.replace(/^(the|a|an) /i, "")} in this photo.`,
    );
}

/** The engine's own Mask (view_mask weights) for one Photo, cached by its description. */
function engineMask(
  photoId: string,
  mask: MaskRef,
  recipe: string,
  stamp: number,
): Promise<string> {
  const key = `${photoId}:${stamp}:${recipe}:${JSON.stringify(mask)}`;
  let p = maskCache.get(key);
  if (!p) {
    p = call<Rendered>("view_mask", {
      photo_id: Number(photoId),
      mask,
      long_edge: MASK_EDGE,
      as: "weights",
      recipe: JSON.parse(recipe),
    }).then((r) => toAlpha(r.images[0]));
    p.catch(() => maskCache.delete(key));
    maskCache.set(key, p);
    while (maskCache.size > 48)
      maskCache.delete(maskCache.keys().next().value!);
  }
  return p;
}

/**
 * The real Masks of `locals`, as alpha images keyed by local id, for tinting over the
 * engine's render. Only fetched while `enabled` (Masks shown); a Mask that fails is left out.
 */
export function useEngineMasks(
  photoId: string,
  draft: Recipe,
  enabled: boolean,
) {
  const [out, setOut] = useState<{
    key: string;
    masks: Record<string, string>;
  }>();
  const stamp = useBaseStamp();
  // Range masks see the toned image before local adjustments. Geometry and
  // tone must both come from the displayed draft, even before a save lands.
  const recipe = JSON.stringify({ ...draft, local: [] });
  const json = JSON.stringify(
    draft.local
      .filter((l) => l.mask.kind !== "radial" || l.mask.components?.length)
      .map((l) => [l.id, l.mask]),
  );
  const key = JSON.stringify([photoId, stamp, recipe, json]);
  useEffect(() => {
    if (!enabled) return;
    let on = true;
    const list = JSON.parse(json) as [string, MaskRef][];
    if (!list.length) return;
    const timer = window.setTimeout(() => {
      void Promise.all(
        list.map(([id, m]) =>
          engineMask(photoId, m, recipe, stamp).then(
            (url) => [id, url] as const,
            () => null,
          ),
        ),
      ).then((got) => {
        if (on)
          setOut({
            key,
            masks: Object.fromEntries(got.filter((g) => g !== null)),
          });
      });
    }, 60);
    return () => {
      on = false;
      clearTimeout(timer);
    };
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
/** The demo Photo's people as face boxes. */
export const dummyPeople = (p: Photo): FoundFace[] =>
  p.faces.map((f) => ({
    x: f.x - f.r,
    y: f.y - f.r * 1.4,
    w: f.r * 2,
    h: f.r * 2.8,
  }));

/** Who is in the Photo, left to right: the engine's faces live, the demo's otherwise. */
export const peopleOf = (p: Photo): Promise<FoundFace[]> =>
  LIVE ? findFaces(p.id) : Promise.resolve(dummyPeople(p));

export function findFaces(photoId: string): Promise<FoundFace[]> {
  return photoFacts(photoId).then((r) => r.faces);
}

/** Sizes a zoomed view asks for, so panning and small zoom changes reuse one render. */
const DETAIL_EDGES = [3072, 6144];
export interface DetailTile {
  url: string;
  left: number;
  top: number;
  width: number;
  height: number;
  frame_width: number;
  frame_height: number;
}

interface Detail {
  url: string;
  state?: string;
}
const detailCache = new Map<string, Promise<Detail>>();

async function decoded(r: Rendered): Promise<Detail> {
  const img = new Image();
  img.src = r.images[0];
  await img.decode();
  return { url: r.images[0], state: r.denoise?.state };
}

/** Ask for a small, native-pixel patch at the zoom anchor first. The settled
 * frame always runs, including for Recipes that require the entire image. */
export function useDetailRender(
  photoId: string,
  recipe: Recipe | null,
  need: number,
  have: number,
  natural: number,
  enabled: boolean,
  zoom?: { focus: { x: number; y: number } },
) {
  const [out, setOut] = useState<(Detail & { key: string }) | null>(null);
  const [patch, setPatch] = useState<(DetailTile & { key: string }) | null>(
    null,
  );
  const [error, setError] = useState("");
  const json = recipe ? JSON.stringify(recipe) : "";
  const stamp = useBaseStamp();
  const edge =
    need > have * 1.05
      ? Math.min(natural, DETAIL_EDGES.find((e) => e >= need) ?? natural)
      : 0;
  const key =
    enabled && edge > have ? `${photoId}|${edge}|${stamp}|${json}` : "";
  useEffect(() => {
    if (!key) return;
    let live = true;
    let retry: ReturnType<typeof setTimeout>;
    setError("");
    const args = {
      photo_id: Number(photoId),
      long_edge: edge,
      ...(json && { recipe: JSON.parse(json) }),
    };
    const tile = setTimeout(() => {
      if (!zoom || edge < natural || detailCache.has(key)) return;
      void call<Rendered>("render_detail", { ...args, focus: zoom.focus })
        .then(async (r) => {
          if (!live || !r.tile) return;
          const { url } = await decoded(r);
          if (live) setPatch({ key, ...r.tile, url });
        })
        .catch(() => {}); // The full frame can still succeed.
    }, 65);
    const settle = (attempt: number) => {
      let p = detailCache.get(key);
      if (!p) {
        p = call<Rendered>("render_detail", args).then(decoded);
        const entry = p;
        p.catch(() => {
          if (detailCache.get(key) === entry) detailCache.delete(key);
        });
        detailCache.set(key, p);
        while (detailCache.size > 4)
          detailCache.delete(detailCache.keys().next().value!);
      }
      p.then((result) => {
        if (live) setOut({ key, ...result });
      }).catch(() => {
        if (!live) return;
        if (!attempt) retry = setTimeout(() => settle(1), 700);
        else setError(key);
      });
    };
    const timer = setTimeout(() => settle(0), detailCache.has(key) ? 0 : 220);
    return () => {
      live = false;
      clearTimeout(tile);
      clearTimeout(timer);
      clearTimeout(retry);
    };
  }, [key, edge, json, natural, photoId, zoom]);
  const shown = key && out?.key === key ? out : null;
  const failed = !!key && error === key && !shown;
  const state = shown?.state;
  // Loupe reads the saved Recipe and has no Edit panel polling Denoise.
  const waiting =
    !recipe &&
    (state === "view" ||
      state === "pending" ||
      (state === "half" && need > natural / 2));
  const available = usePoll<{ ready: boolean; half: boolean; full: boolean }>(
    waiting ? "denoise_status" : null,
    { photo_id: Number(photoId) },
    1000,
  );
  useEffect(() => {
    if (!waiting || !available) return;
    if (
      available.full ||
      (available.half && state !== "half") ||
      (available.ready && state === "pending")
    )
      baseChanged();
  }, [waiting, available, state]);
  return {
    url: shown?.url ?? null,
    state,
    failed,
    loading: !!key && !shown && !failed,
    draft:
      !!key &&
      (!shown ||
        state === "pending" ||
        state === "view" ||
        (state === "half" && need > natural / 2)),
    tile: !shown && key && patch?.key === key ? patch : null,
  };
}

/** What Match layer did on one Photo: its new Recipe, and whether the Mask found nothing there. */
export interface Matched {
  recipe: Recipe;
  missed: boolean;
  /** Too unlike the source to match: the sliders that would have gone far keep the source's. */
  unlike: boolean;
}

/**
 * One Photo of Match layer (`match_layer`, dry run): the Layer copied from `fromId` onto
 * `toId` with its Exposure and Temp solved so it lands the same. The demo copies it as is.
 */
export async function matchLayer(
  fromId: string,
  from: Recipe,
  localId: string,
  toId: string,
  to: Recipe,
): Promise<Matched> {
  if (!LIVE) {
    const layer = from.local.find((l) => l.id === localId);
    if (!layer) throw new Error("That Layer is gone.");
    return {
      recipe: {
        ...to,
        local: [...to.local.filter((l) => l.id !== localId), layer],
      },
      missed: false,
      unlike: false,
    };
  }
  const out = await call<{
    recipes: Record<string, Recipe>;
    photos: Record<string, { missed?: boolean; unlike?: boolean }>;
  }>("match_layer", {
    from_photo: Number(fromId),
    recipe: from,
    local_id: localId,
    photo_ids: [Number(toId)],
    dry_run: true,
  });
  return {
    recipe: { ...emptyRecipe(), ...out.recipes[toId] },
    missed: Boolean(out.photos[toId]?.missed),
    unlike: Boolean(out.photos[toId]?.unlike),
  };
}
