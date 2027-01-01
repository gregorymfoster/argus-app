import { useEffect, useRef, useState, useMemo } from 'react';
import { useHotkeys } from '@/ui/hotkeys';
import { Bandage, Copy, Crop as CropIcon, History, Layers, Layers2, SlidersHorizontal, SquareDashedMousePointer } from 'lucide-react';
import { PHOTOS, PHOTO_BY_ID } from '../data/shoot';
import type { Crop, LocalAdjust, NumKey, Recipe, Spot, Verdict, Version } from '../domain/types';
import { emptyRecipe } from '../domain/render';
import { isSaving, fmt, recipeOf, useLibrary, verdictOf } from '../store/library';
import { go, routeNow } from '../router';
import { SidePanel } from '../ui/SidePanel';
import { LIVE, focusPhoto, isOpenedSet } from '../data/live';
import { usePhotoFacts } from '../data/facts';
import { useDenoiseStatus } from '../ui/EditSections';
import { baseChanged, conflicts, readSaved, savedRevisions, pickSpotSource, useDetailRender, useEngineMasks, useLiveRender } from '../data/liveEdit';
import { listVersions } from '../data/batches';
import { PhotoView } from '../ui/PhotoView';
import { TakesPanel, noteTakeAccepted } from '../ui/Suggestions';
import { Filmstrip } from '../ui/Filmstrip';
import { PicksRail } from '../ui/PicksRail';
import { HeadLead, ModeSwitch } from '../ui/ViewBar';
import { picksOf } from '../data/modes';
import { ApplyLook, ApplyLookOffer, useOfferCount } from '../ui/ApplyLook';
import { Framing } from '../ui/Framing';
import { cancelTakes, dismissSuggestion, requestSuggestions, useQueue, useSuggestionImage, useSuggestions, useTakesProgress } from '../data/suggestions';
import { Kbd, Tip, ESC_OUTSIDE_DIALOGS, VERDICT_HOTKEYS, VERDICT_KEYS } from '../ui/kit';
import { FlagMenu } from '../ui/Flags';
import { askRemove } from '../ui/Remove';
import { ToolStrip } from '../ui/Develop';
import { autoAction, fixesLine } from '../data/auto';
import { PresetsPanel } from '../ui/Presets';
import { EditPanel, GLOBAL, LIGHT, PRESENCE, WB } from '../ui/EditPanel';
import { MaskingPanel, maskPart, withPart } from '../ui/MaskingPanel';
import { LayersPanel } from '../ui/LayersPanel';
import { MaskHandles, toFrame } from '../ui/MaskHandles';
import { COLOR_NOISE, DEFRINGE, DENOISE, EFFECTS, FILM, FACE_LIGHT, GRAIN, LENS, NOISE, PickOverlay, SHARPEN, VIGNETTE, type Picked } from '../ui/EditSections';
import { CropOverlay, CropPanel, FULL, rulerOut, setRuler } from '../ui/CropPanel';
import { HEAL_BRUSH, HealOverlay, HealPanel, SPOT_R, newSpotId, spotsOf, type HealBrush } from '../ui/HealPanel';
import { Button } from '@/components/ui/button';
import { longEdge, useCovers, useZoomPan, useZoomed } from '../ui/zoomPan';
import { frameEdge } from '../domain/frameEdge';
import { Navigator, ZoomReadout } from '../ui/Navigator';
import { useSettingsKeys } from '../ui/PasteSettings';
import { sideways, useRotateKeys } from '../ui/rotate';
import { useCreatePresetKey } from '../ui/CreatePreset';
import { brushRadius, useDepth, type Refine } from '../ui/LensBlur';
import { errorText } from '../data/errors';
import { DriveDownloadBar } from '../ui/DriveDownload';
import { useDownload } from '../data/cloud';

// Every slider's panel name, so a take's diff says "Clarity" and "Vignette midpoint", not the Recipe key.
const SLIDERS = [...GLOBAL, ...EFFECTS, ...FACE_LIGHT, ...VIGNETTE, ...FILM, ...GRAIN, ...DENOISE, ...SHARPEN, ...NOISE, ...COLOR_NOISE, ...DEFRINGE, ...LENS];
const labelOf = (k: string) => {
  const d = SLIDERS.find((d) => d.key === k);
  return d ? (d.name ?? d.label) : k;
};

/** What a take changes against the current Recipe, for the panel: [label, was, now]. */
function takeDiff(cur: Recipe, take: Recipe): [string, string, string][] {
  const rows: [string, string, string][] = [];
  const keys = new Set([...Object.keys(cur.global), ...Object.keys(take.global)].filter((k) => k !== 'hsl' && k !== 'process') as NumKey[]);
  for (const k of keys) {
    const a = cur.global[k] as unknown;
    const b = take.global[k] as unknown;
    if (typeof (b ?? a) === 'object') {
      // Curve and grading: say they changed rather than list every point.
      if (JSON.stringify(a ?? {}) !== JSON.stringify(b ?? {})) rows.push([(k as string) === 'grading' ? 'Color grading' : (k as string) === 'curve' ? 'Tone curve' : String(k), a ? 'set' : 'none', b ? 'changed' : 'none']);
      continue;
    }
    const [x, y] = [(a as number | undefined) ?? 0, (b as number | undefined) ?? 0];
    if (Math.abs(x - y) > 1e-6) rows.push([labelOf(k), fmt(k, x), fmt(k, y)]);
  }
  // The take's own Masks (sky held, subject lifted): one row each, with what they do.
  for (const l of take.local) {
    if (cur.local.some((c) => c.id === l.id && JSON.stringify(c.adjust) === JSON.stringify(l.adjust))) continue;
    const what = Object.entries(l.adjust)
      .filter(([, v]) => typeof v === 'number' && v !== 0)
      .map(([k, v]) => `${labelOf(k)} ${fmt(k as NumKey, v as number)}`)
      .join(', ');
    rows.push([l.name || `${l.mask.kind} Mask`, cur.local.some((c) => c.id === l.id) ? 'changed' : 'none', what || 'set']);
  }
  const ca = cur.correction?.exposure ?? 0;
  const cb = take.correction?.exposure ?? 0;
  if (Math.abs(ca - cb) > 1e-6) rows.push(['Correction', fmt('exposure', ca), fmt('exposure', cb)]);
  if (take.look && take.look !== cur.look) rows.push(['Look', cur.look ?? 'none', take.look]);
  const crop = (r: Recipe) => (r.crop && (r.crop.w < 1 || r.crop.h < 1) ? `${Math.round(r.crop.w * 100)}×${Math.round(r.crop.h * 100)}%` : 'none');
  const angle = (r: Recipe) => `${(r.crop?.angle ?? 0).toFixed(1)}°`;
  if (crop(cur) !== crop(take)) rows.push(['Crop', crop(cur), crop(take)]);
  if (angle(cur) !== angle(take)) rows.push(['Straighten', angle(cur), angle(take)]);
  return rows;
}

let seq = 0;

/**
 * The History list. Live: the Library's Versions (the AI's included), reloaded when the
 * tab opens and whenever the AI or an undo changes this Photo.
 */
function useVersions(photoId: string, tab: string, local: Version[]): Version[] {
  const [live, setLive] = useState<Version[]>([]);
  useEffect(() => {
    if (!LIVE) return;
    let on = true;
    const load = () =>
      listVersions(photoId)
        .then((vs) => on && setLive(vs.map((v) => ({ n: v.version, label: v.label ?? (v.author === 'ai' ? 'AI edit' : 'Your edit'), by: v.author === 'ai' ? 'ai' : 'you', at: Date.parse(v.at), recipe: { ...emptyRecipe(), ...v.recipe } }))))
        .catch((e) => console.error('list_versions failed', e));
    void load();
    const onChange = (e: Event) => (e as CustomEvent).detail === photoId && void load();
    window.addEventListener('argus:versions', onChange);
    return () => {
      on = false;
      window.removeEventListener('argus:versions', onChange);
    };
  }, [photoId, tab]);
  return LIVE ? live : local;
}

let deepStays = false;

export function EditScreen({ id }: { id: string }) {
  const { state, dispatch } = useLibrary();
  const p = PHOTO_BY_ID[id];
  // Edit mode works on the Picks (Greg, 2026-11-01): on a Pick, ⌘← ⌘→ and the filmstrip
  // follow the Picks and the rail lists them; any other Photo edits as before, in Shoot order.
  const picks = picksOf(state).map((x) => x.id);
  const onPick = !isOpenedSet() && picks.includes(p.id);
  const order = onPick ? picks : PHOTOS.slice(0, state.imported).map((x) => x.id);
  const pos = order.indexOf(p.id);
  const nextKey = order.slice(pos + 1, pos + 4).join(',');
  useEffect(() => focusPhoto(p.id, nextKey ? nextKey.split(',') : []), [p.id, nextKey]);
  // ← → move through the Photos as in Lightroom's Develop (Greg, 2026-11-01: "its not letting me
  // arrow key through the photos"), and ⌘← ⌘→ always do. Plain arrows stay with a focused slider,
  // text field or other arrow-key widget.
  const step = (d: number) => {
    // From the Photo in the URL, which a quick second ⌘→ has already moved past this render.
    const r = routeNow();
    const from = r.name === 'edit' && order.includes(r.id) ? order.indexOf(r.id) : pos;
    const id = order[from + d];
    if (id) go({ name: 'edit', id });
  };
  const arrowsTaken = (e: KeyboardEvent) => {
    const t = (e.target instanceof Element ? e.target : document.activeElement) as HTMLElement | null;
    if (t?.closest('input, textarea, select, [contenteditable="true"], [role="textbox"], [role="combobox"], [role="menu"], [role="listbox"], [role="slider"]')) return true;
    // A button group clicked with the mouse keeps focus without showing it: let the arrows through.
    const w = t?.closest('[role="radiogroup"], [role="tablist"], [role="group"]');
    if (!w) return false;
    if (t!.matches(':focus-visible')) return true;
    t!.blur();
    return false;
  };
  // Cull from Edit, as in Lightroom's Develop (Greg, 2026-12-12: "I'm unable to cull from the edit
  // window"): Z or P Picks, X Rejects, U clears, and a right-click on the photo, filmstrip or Picks
  // rail does the same. A Pick that stops being one drops out of the Picks, so Edit moves on to the
  // next Pick rather than falling back to the whole Shoot.
  const leavePicks = (id: string) => {
    if (!onPick || id !== p.id) return;
    const next = picks[pos + 1] ?? picks[pos - 1];
    if (next) go({ name: 'edit', id: next });
  };
  const flag = (id: string, v: Verdict) => {
    if (verdictOf(state, id) === v || (v === 'unflagged' && !verdictOf(state, id))) return;
    dispatch({ type: 'verdict/set', id, verdict: v, by: 'you' });
    const file = PHOTO_BY_ID[id]?.file ?? 'the Photo';
    dispatch({ type: 'toast', text: `${v === 'pick' ? 'Picked' : v === 'reject' ? 'Rejected' : 'Unflagged'} ${file}. ⌘Z undoes it.` });
    if (v !== 'pick') leavePicks(id);
  };
  const remove = (id: string) => {
    const next = id !== p.id ? null : order[pos + 1] ?? order[pos - 1];
    askRemove({ photos: [id], after: () => id === p.id && go(next ? { name: 'edit', id: next } : { name: 'cull' }) });
  };
  useHotkeys(VERDICT_HOTKEYS, (e) => flag(p.id, VERDICT_KEYS[e.key.toLowerCase()]), [p.id, pos, onPick, state]);
  useHotkeys('mod+right', () => step(1), { preventDefault: true }, [pos, onPick, order.length]);
  useHotkeys('mod+left', () => step(-1), { preventDefault: true }, [pos, onPick, order.length]);
  useHotkeys('right', (e) => !arrowsTaken(e) && (e.preventDefault(), step(1)), [pos, onPick, order.length]);
  useHotkeys('left', (e) => !arrowsTaken(e) && (e.preventDefault(), step(-1)), [pos, onPick, order.length]);
  const recipe = recipeOf(state, p.id);
  // A cloud original downloads from Google Drive first; renders wait for it.
  const dl = useDownload(p.id);
  const [source, setSource] = useState<'Preview' | 'Original' | null>(null);
  useEffect(() => {
    if (dl.state !== 'none') setSource('Preview');
  }, [dl.state]);
  // Which tool the strip has open: Edit, Crop, Masking, Presets, History (design pass v2).
  // Deep mode: the Layers panel takes the filmstrip's place (D again from Edit, Esc leaves).
  // It stays on while moving between Photos, which remounts this screen.
  const [deep, setDeepNow] = useState(deepStays);
  const setDeep = (on: boolean) => setDeepNow((deepStays = on));
  const [tab, setTab] = useState(deepStays ? 'masking' : 'edit');
  // Deep mode's Select tool (W, as Photoshop's Object Selection): click on a thing, Alt-click
  // to leave something out, drag a box around it.
  const [picker, setPicker] = useState(false);
  const versions = useVersions(p.id, tab, state.versions[p.id] ?? []);
  const [selected, setSelected] = useState<Version | null>(null);
  const [ownCrop, setOwnCrop] = useState(false);
  const [expanded, setExpanded] = useState(false);
  useEffect(() => { setSelected(null); setExpanded(false); }, [p.id, tab]);
  const preview = tab === 'history' ? selected : null;
  const [masks, setMasks] = useState(false);
  const [before, setBefore] = useState(false);
  /** A click on the photo the Edit panel asked for (eyedropper, Point Color). */
  const [selPart, setSelPart] = useState<number | null>(null);
  const [picking, setPicking] = useState<{ label: string; then: (p: Picked) => void } | null>(null);
  const [brush, setBrush] = useState(false);
  const [stroke, setStroke] = useState<{ x: number; y: number; r: number }[] | null>(null);
  const [selMask, setSelMask] = useState<string | null>(null);
  // Live: start from the Library's saved Recipe, then let the engine render every change.
  const [loadedId, setLoadedId] = useState('');
  const loaded = !LIVE || loadedId === p.id;
  const [conflict, setConflict] = useState<Awaited<ReturnType<typeof readSaved>> | null>(null);
  const [compareSaved, setCompareSaved] = useState(false);
  useEffect(() => {
    if (!LIVE) return;
    let on = true;
    let seq = 0;
    setConflict(null);
    setCompareSaved(false);
    const refresh = async (initial = false) => {
      if (isSaving(p.id) && !conflicts.has(p.id)) {
        if (initial) setLoadedId(p.id);
        return;
      }
      const base = savedRevisions.get(p.id);
      const ticket = ++seq;
      try {
        const saved = await readSaved(p.id);
        if (!on || ticket !== seq || (isSaving(p.id) && !conflicts.has(p.id)) || savedRevisions.get(p.id) !== base) return;
        if (conflicts.has(p.id)) setConflict(saved);
        else if (initial || saved.revision !== base) {
          savedRevisions.set(p.id, saved.revision);
          if (saved.recipe) dispatch({ type: 'recipe/load', id: p.id, recipe: saved.recipe });
          if (!initial) window.dispatchEvent(new CustomEvent('argus:versions', { detail: p.id }));
        }
        setLoadedId(p.id);
      } catch (e) {
        if (initial && on) dispatch({ type: 'toast', text: errorText(e) });
      }
    };
    void refresh(true);
    const poll = () => { if (!document.hidden) void refresh(); };
    const timer = setInterval(poll, 3500);
    window.addEventListener('focus', poll);
    window.addEventListener('argus:conflict', poll);
    return () => {
      on = false;
      clearInterval(timer);
      window.removeEventListener('focus', poll);
      window.removeEventListener('argus:conflict', poll);
    };
  }, [p.id, dispatch]);
  const resolveConflict = (useDraft: boolean) => {
    if (!conflict) return;
    savedRevisions.set(p.id, conflict.revision);
    conflicts.delete(p.id);
    if (useDraft) dispatch({ type: 'recipe/set', id: p.id, recipe, label: 'Saved draft', by: 'you' });
    else dispatch({ type: 'recipe/load', id: p.id, recipe: conflict.recipe ?? emptyRecipe() });
    setConflict(null);
    setCompareSaved(false);
    window.dispatchEvent(new CustomEvent('argus:versions', { detail: p.id }));
  };
  // Hovering a preset previews it on the photo, through the engine when live.
  const [hover, setHover] = useState<Recipe | null>(null);
  useEffect(() => setHover(null), [p.id, tab]);

  // Suggestions: previewing one shows it on the photo; accepting saves it as a Version.
  const takes = useSuggestions(p.id);
  const queue = useQueue();
  const coming = useTakesProgress(p.id);
  const [pick, setPick] = useState(-1);
  const [helpers, setHelpers] = useState<boolean | null>(null);
  useEffect(() => setHelpers(null), [p.id]);
  useEffect(() => setPick(-1), [p.id]);
  useEffect(() => {
    if (pick >= takes.list.length) setPick(takes.list.length - 1);
  }, [pick, takes.list.length]);
  const take = pick >= 0 ? takes.list[pick] ?? null : null;
  // The take's Amount, like a Lightroom preset's: 0 = your edit, 100 = the take, up to 150.
  const [amount, setAmount] = useState(100);
  useEffect(() => setAmount(100), [p.id, take?.id]);
  // Hovering a take previews it on the photo like picking it, until the mouse leaves (Greg,
  // 2026-11-01). undefined: no hover; -1: your edit.
  const [peek, setPeek] = useState<number | undefined>(undefined);
  useEffect(() => setPeek(undefined), [p.id]);
  const view = preview || conflict ? null : peek === undefined ? take : peek >= 0 ? takes.list[peek] ?? null : null;
  const viewUrl = useSuggestionImage(view, 1600, view === take ? amount / 100 : 1);
  const cycle = (d: number) => {
    const n = takes.list.length + 1;
    if (n <= 1) return;
    // The takes live in the Edit tab's panel, so Tab brings it up.
    setTab('edit');
    setPick((i) => ((((i + 1 + d) % n) + n) % n) - 1);
  };

  const back = () => go({ name: 'cull' });
  useEffect(() => {
    const release = () => setBefore(false);
    window.addEventListener('blur', release);
    return () => window.removeEventListener('blur', release);
  }, []);
  useHotkeys('backslash', (e) => setBefore(e.type === 'keydown'), { keydown: true, keyup: true });
  useHotkeys('o', () => setMasks((m) => !m));
  // Lightroom desktop's keys: E the Edit panel, M Masking, ⇧A Auto, V black and white.
  useHotkeys('e', () => setTab('edit'));
  useHotkeys('m', () => setTab((t) => (t === 'masking' ? 'edit' : 'masking')));
  useHotkeys('c', () => setTab((t) => (t === 'crop' ? 'edit' : 'crop')));
  useHotkeys('h', () => setTab((t) => (t === 'heal' ? 'edit' : 'heal')));
  useHotkeys('shift+p', () => setTab((t) => (t === 'presets' ? 'edit' : 'presets')));
  useHotkeys('b', () => setBrush((b) => !b));
  const toggleDeep = () => {
    if (!deep) setTab('masking');
    setDeep(!deep);
  };
  useHotkeys('d', toggleDeep, [deep]);
  useHotkeys('w', () => deep && (setPicker((v) => !v), setBrush(false)), [deep]);
  // Heal (H): the next Spot's settings, the selected Spot, and the newest Recipe for picks
  // that finish after it changed.
  const [healBrush, setHealBrush] = useState<HealBrush>(HEAL_BRUSH);
  // Lens Blur: the depth view and the Refine brush (LensBlur.tsx), both on the stage.
  const [depthView, setDepthView] = useState(false);
  const [refine, setRefine] = useState<Refine>('off');
  const [refineSize, setRefineSize] = useState(30);
  const [refineStroke, setRefineStroke] = useState<{ mode: 'focus' | 'blur'; dots: { x: number; y: number; r: number }[] } | null>(null);
  const [refineAt, setRefineAt] = useState<{ x: number; y: number } | null>(null);
  useEffect(() => (setDepthView(false), setRefine('off')), [p.id]);
  const [selSpot, setSelSpot] = useState<string | null>(null);
  useEffect(() => setSelSpot(null), [p.id]);
  const latest = useRef(recipe);
  latest.current = recipe;
  const saveSpots = (spots: Spot[], label: string, key?: string) => dispatch({ type: 'recipe/set', id: p.id, recipe: { ...latest.current, spots }, label, by: 'you', key });
  /** Where a Spot should copy from: the engine's pick when live, else beside it. */
  // Sources each Spot has had, so / keeps finding new ones as Lightroom's does.
  const tried = useRef(new Map<string, { x: number; y: number }[]>());
  const pickFrom = async (x: number, y: number, r: number, without?: Spot) => {
    const base = { ...latest.current, spots: spotsOf(latest.current).filter((s) => s.id !== without?.id) };
    const avoid = without ? [...(tried.current.get(without.id) ?? []), without.from] : [];
    if (without) tried.current.set(without.id, avoid);
    if (LIVE) return pickSpotSource(p.id, base, x, y, r, avoid);
    const side = without ? -1 : 1;
    return { x: Math.min(1, Math.max(0, x + side * 3 * r)), y };
  };
  const addSpot = async (x: number, y: number) => {
    const { mode, r, feather, opacity } = healBrush;
    try {
      const from = await pickFrom(x, y, r);
      const spot: Spot = { id: newSpotId(latest.current), mode, x, y, r, from, feather, opacity, source: 'you' };
      saveSpots([...spotsOf(latest.current), spot], mode === 'heal' ? 'Healed a spot' : 'Cloned a spot');
      setSelSpot(spot.id);
    } catch (e) {
      dispatch({ type: 'toast', text: `Couldn't heal there: ${errorText(e)}` });
    }
  };
  const repick = async (id: string) => {
    const s = spotsOf(latest.current).find((x) => x.id === id);
    if (!s) return;
    const from = await pickFrom(s.x, s.y, s.r, s);
    saveSpots(spotsOf(latest.current).map((x) => (x.id === id ? { ...x, from } : x)), 'New source');
  };
  const sizeBy = (k: number) => {
    const r = Math.min(SPOT_R.max, Math.max(SPOT_R.min, Math.round(healBrush.r * k * 1e4) / 1e4));
    setHealBrush({ ...healBrush, r });
    if (selSpot) saveSpots(spotsOf(recipe).map((x) => (x.id === selSpot ? { ...x, r } : x)), 'Spot size', `spot:${selSpot}:r`);
  };
  // Lightroom's keys: [ and ] size the brush, / picks a new source, Delete removes the Spot.
  const refineBy = (d: number) => setRefineSize((v) => Math.min(100, Math.max(0, v + d)));
  useHotkeys('bracketleft', () => (refine !== 'off' ? refineBy(-8) : tab === 'heal' && sizeBy(1 / 1.15)), [tab, healBrush, selSpot, recipe, refine]);
  useHotkeys('bracketright', () => (refine !== 'off' ? refineBy(8) : tab === 'heal' && sizeBy(1.15)), [tab, healBrush, selSpot, recipe, refine]);
  useHotkeys('slash', () => tab === 'heal' && selSpot && void repick(selSpot), [tab, selSpot]);
  useHotkeys('delete', () => {
    if (tab !== 'heal' || !selSpot) return;
    saveSpots(spotsOf(recipe).filter((x) => x.id !== selSpot), 'Removed a Spot');
    setSelSpot(null);
  }, [tab, selSpot, recipe]);
  // G goes back to the grid as in every other view (Lightroom's Library key).
  // Apply look to Shoot (ui/ApplyLook.tsx): the popover, and its quiet offer after a hand edit.
  // The offer is keyed by this Photo's Version count, so Not now or Apply hides it until the next edit.
  const [applyOpen, setApplyOpen] = useState(false);
  useEffect(() => setApplyOpen(false), [p.id]);
  const handVersions = state.versions[p.id] ?? [];
  const offerKey = `${p.id}:${handVersions.length}`;
  const [offerGone, setOfferGone] = useState<string | null>(null);
  const offerCount = useOfferCount(p);
  const offer = !/\.jpe?g$/i.test(p.file) && handVersions.at(-1)?.by === 'you' && offerGone !== offerKey && offerCount > 0 && !applyOpen;
  useHotkeys('mod+shift+a', (e) => (e.preventDefault(), setApplyOpen(true)), [p.id]);
  // Crop & straighten (ui/Framing.tsx): the AI's crops and straightens for the Shoot, ⌥⌘R (R is Crop).
  const [framingOpen, setFramingOpen] = useState(false);
  useEffect(() => setFramingOpen(false), [p.id]);
  useHotkeys('mod+alt+r', (e) => (e.preventDefault(), setFramingOpen(true)), [p.id]);
  useHotkeys('g', back);
  useHotkeys('escape', () => (dl.waiting && dl.state === 'downloading' ? dl.stop() : rulerOut() ? setRuler(false) : picker ? setPicker(false) : brush ? setBrush(false) : refine !== 'off' ? setRefine('off') : depthView ? setDepthView(false) : tab === 'heal' && selSpot ? setSelSpot(null) : deep ? setDeep(false) : back()), ESC_OUTSIDE_DIALOGS, [brush, picker, state.look, tab, selSpot, refine, depthView, dl.waiting, dl.state, deep]);
  // Saved by the store as one batch (live: one engine batch), so ⌘Z undoes it.
  const restore = (v: Version) => dispatch({ type: 'recipe/set', id: p.id, recipe: v.recipe, label: `Restored v${v.n}`, by: 'you' });
  useSettingsKeys(p.id, []);
  useRotateKeys(p.id, []);
  useCreatePresetKey(p.id, recipe);
  const auto = () => {
    // Says which Quick fixes Auto added; each shows as a ticked chip a click takes off.
    dispatch(autoAction([p.id], (id) => recipeOf(state, id), (_, fixes) => fixes.length && dispatch({ type: 'toast', text: `Auto added ${fixesLine(fixes, true)}` })));
    dispatch({ type: 'toast', text: `Auto on ${p.file}` });
  };
  const bw = ((recipe.global.saturation as number | undefined) ?? 0) <= -100;
  const toggleBw = () => dispatch({ type: 'recipe/global', id: p.id, key: 'saturation', value: bw ? 0 : -100, by: 'you' });
  useHotkeys('shift+a', auto, [p.id, state]);
  useHotkeys('v', toggleBw, [p.id, bw]);

  const accept = () => {
    if (!take) return;
    noteTakeAccepted();
    dispatch({ type: 'suggestion/accept', takes: [take], amount: amount / 100, label: `Suggestion: ${take.title}`, onSaved: () => setPick(-1) });
  };
  const dismiss = () => {
    if (!take) return;
    dismissSuggestion(take).catch((e) => dispatch({ type: 'toast', text: `Dismiss failed: ${errorText(e)}` }));
  };
  // The panel shows the takes coming, so no toast.
  const more = () => {
    setHelpers(true);
    return requestSuggestions(p.id).catch((e) => dispatch({ type: 'toast', text: `Couldn't ask: ${errorText(e)}` }));
  };
  useHotkeys('tab', (e) => (e.preventDefault(), cycle(1)), [takes.list.length]);
  useHotkeys('shift+tab', (e) => (e.preventDefault(), cycle(-1)), [takes.list.length]);
  useHotkeys('enter', accept, { enabled: !applyOpen }, [take, p.id, amount]);
  useHotkeys('backspace', dismiss, [take]);
  useHotkeys('r', () => void more(), [p.id]);

  const setFromPreset = (r: Recipe, label: string, key?: string) => dispatch({ type: 'recipe/set', id: p.id, recipe: r, label, by: 'you', key });
  // While a handle is dragged (a Linear or Radial Mask, the crop box) the preview follows it;
  // the Recipe changes once, on release.
  const [placing, setPlacing] = useState<{ local?: LocalAdjust; crop?: Crop; spot?: Spot } | null>(null);
  const [shown, setShown] = useState({ light: true, color: true });
  let drawn: Recipe = stroke
    ? { ...recipe, local: [...recipe.local.filter((l) => l.id !== 'live-brush'), { id: 'live-brush', name: 'Brush', mask: { kind: 'brush', dots: stroke }, adjust: { exposure: 0.5 }, source: 'you' }] }
    : recipe;
  if (placing?.local) drawn = { ...drawn, local: drawn.local.map((l) => (l.id === placing.local!.id ? placing.local! : l)) };
  if (placing?.spot) drawn = { ...drawn, spots: spotsOf(drawn).map((s) => (s.id === placing.spot!.id ? placing.spot! : s)) };
  let live = hover ?? drawn;
  // The section eyes show the photo without Light or Color; Crop shows the whole frame.
  const off = [...(shown.light ? [] : LIGHT), ...(shown.color ? [] : [...WB, ...PRESENCE])];
  if (off.length) {
    const global = { ...live.global };
    for (const d of off) delete global[d.key];
    live = { ...live, global };
  }
  const crop = placing?.crop ?? recipe.crop ?? FULL;
  // Crop shows the whole frame, turned as the Photo is rotated (⌘[ ⌘]).
  if (tab === 'crop') live = { ...live, crop: { ...FULL, angle: crop.angle, ...(crop.turns ? { turns: crop.turns } : {}) } };
  // Spots sit on the whole upright frame, so Heal shows it uncropped; so does Lens Blur's
  // depth view and Refine brush, since the depth map covers the whole frame.
  const lensOn = tab === 'edit' && (recipe.lensBlur?.amount ?? 0) > 0;
  const wholeFrame = lensOn && (depthView || refine !== 'off');
  if (tab === 'heal' || wholeFrame) live = { ...live, crop: undefined };
  const historical = useMemo(() => preview && (ownCrop ? preview.recipe : { ...preview.recipe, crop: recipe.crop }), [preview, ownCrop, recipe.crop]);
  if (historical) live = before ? recipe : historical;
  if (compareSaved && conflict) live = conflict.recipe ?? emptyRecipe();
  const render = useLiveRender(p.id, loaded ? live : null, LIVE && !dl.waiting);
  const depth = useDepth(p.id, recipe.lensBlur, lensOn);
  const engineMasks = useEngineMasks(p.id, live, LIVE && (masks || brush || tab === 'masking'));
  const selLocal = tab === 'masking' ? recipe.local.find((l) => l.id === selMask) : undefined;
  const placed = selLocal && placing?.local?.id === selLocal.id ? placing.local : selLocal;
  // Handles place the selected component of a combined Mask, or the Mask itself.
  const placedMask = placed && maskPart(placed.mask, selPart);
  const [frame, setFrame] = useState(1.5);
  useEffect(() => {
    if (!p.preview) return;
    const img = new Image();
    img.onload = () => img.naturalHeight && setFrame(img.naturalWidth / img.naturalHeight);
    img.src = p.preview;
  }, [p.preview]);

  // Lightroom's zoom and pan; a click zooms unless it paints a Mask or moves the crop.
  const painting = lensOn && refine !== 'off';
  const zp = useZoomPan({ photoKey: p.id, natural: longEdge(p), click: !brush && !picker && !painting && tab !== 'crop' && tab !== 'heal' });
  const covers = useCovers(zp.z);
  const zoomed = useZoomed(zp.z);
  const denoise = useDenoiseStatus(p, Boolean(live.global.denoise) && !dl.waiting);
  const quality = denoise?.full ? 3 : denoise?.half ? 2 : denoise?.ready ? 1 : 0;
  const need = frameEdge({ covers, zoomed, crop: live.crop, aspect: frame, viewBaseOnly: Boolean(live.global.denoise) && quality < 2 });
  const previous = useRef({ id: p.id, quality });
  useEffect(() => {
    if (quality > previous.current.quality && previous.current.id === p.id) baseChanged();
    previous.current = { id: p.id, quality };
  }, [quality, p.id]);
  const facts = usePhotoFacts(p.id, loaded && !dl.waiting);
  const visibleFaces = useMemo(() => {
    if (!facts || String(facts.photo_id) !== p.id || before || take || tab === 'crop') return [];
    const visible = new DOMMatrix(render.matrix).inverse();
    return facts.faces.map((f) => visible.transformPoint({ x: f.x + f.w / 2, y: f.y + f.h / 2 }))
      .filter(({ x, y }) => x >= 0 && x <= 1 && y >= 0 && y <= 1);
  }, [p.id, facts, render.matrix, before, take, tab]);
  const detail = useDetailRender(p.id, live, need, 1536, longEdge(p), LIVE && loaded && !take && !before && !dl.waiting, zoomed ? zp.z : undefined);

  const at = (e: React.PointerEvent) => {
    const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const pt = toFrame(render.matrix, (e.clientX - b.left) / b.width, (e.clientY - b.top) / b.height);
    const [a, c, d, f] = render.matrix ?? [1, 0, 0, 1];
    const norm = Math.max(frame, 1);
    const scale = Math.max(Math.hypot(a * frame, c), Math.hypot(d * frame, f)) / norm;
    return { ...pt, r: 0.06 * scale };
  };
  // A click adds to the selected Selection Layer, or starts one; a drag sets its box.
  const [boxFrom, setBoxFrom] = useState<{ x: number; y: number } | null>(null);
  const addSelect = (change: { point?: { x: number; y: number; keep?: boolean }; box?: { x0: number; y0: number; x1: number; y1: number } }) => {
    const cur = recipe.local.find((l) => l.id === selMask);
    if (cur && cur.mask.kind === 'select') {
      const m = cur.mask;
      const mask = { ...m, ...(change.point ? { points: [...(m.points ?? []), change.point] } : {}), ...(change.box ? { box: change.box } : {}) };
      dispatch({ type: 'recipe/local-upsert', id: p.id, local: { ...cur, mask }, label: `${cur.name}: ${change.box ? 'box' : change.point?.keep === false ? 'left out a part' : 'added a part'}` });
      return;
    }
    const n = recipe.local.filter((l) => l.mask.kind === 'select').length + 1;
    const local: LocalAdjust = { id: `select${Date.now()}${seq++}`, name: n > 1 ? `Selection ${n}` : 'Selection', mask: { kind: 'select', ...(change.point ? { points: [{ ...change.point, keep: undefined }] } : {}), ...(change.box ? { box: change.box } : {}) }, adjust: {}, source: 'you' };
    dispatch({ type: 'recipe/local-upsert', id: p.id, local, label: `Selected with a ${change.box ? 'box' : 'click'}` });
    setSelMask(local.id);
    setMasks(true);
  };
  const pickerHandlers = {
    onPointerDown: (e: React.PointerEvent<HTMLDivElement>) => {
      if (zp.z.hand || e.button !== 0) return;
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      setBoxFrom(at(e));
    },
    onPointerUp: (e: React.PointerEvent<HTMLDivElement>) => {
      if (!boxFrom) return;
      const to = at(e);
      setBoxFrom(null);
      if (Math.hypot(to.x - boxFrom.x, to.y - boxFrom.y) > 0.03) addSelect({ box: { x0: Math.min(boxFrom.x, to.x), y0: Math.min(boxFrom.y, to.y), x1: Math.max(boxFrom.x, to.x), y1: Math.max(boxFrom.y, to.y) } });
      else addSelect({ point: { x: to.x, y: to.y, ...(e.altKey ? { keep: false } : {}) } });
    },
  };
  const brushHandlers = brush
    ? {
        onPointerDown: (e: React.PointerEvent<HTMLDivElement>) => {
          if (zp.z.hand || e.button !== 0) return;
          (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
          setStroke([at(e)]);
        },
        onPointerMove: (e: React.PointerEvent<HTMLDivElement>) => {
          if (!stroke) return;
          const d = at(e);
          const last = stroke[stroke.length - 1];
          if (Math.hypot(d.x - last.x, d.y - last.y) > 0.02 && stroke.length < 80) setStroke([...stroke, d]);
        },
        onPointerUp: () => {
          if (!stroke) return;
          // In Deep mode a stroke paints into the selected brush Layer and the brush stays up,
          // as painting on a Photoshop layer does (Dodge, Burn).
          const into = deep ? recipe.local.find((l) => l.id === selMask && l.mask.kind === 'brush') : undefined;
          if (into && into.mask.kind === 'brush') {
            dispatch({ type: 'recipe/local-upsert', id: p.id, local: { ...into, mask: { ...into.mask, dots: [...into.mask.dots, ...stroke] } }, label: `Painted on ${into.name}` });
            setStroke(null);
            return;
          }
          const local: LocalAdjust = { id: `brush${Date.now()}${seq++}`, name: `Brush ${recipe.local.filter((l) => l.mask.kind === 'brush').length + 1}`, mask: { kind: 'brush', dots: stroke }, adjust: { exposure: 0.5 }, source: 'you' };
          dispatch({ type: 'recipe/local-upsert', id: p.id, local, label: `Drew ${local.name}` });
          setStroke(null);
          setBrush(false);
          setSelMask(local.id);
          setMasks(true);
        },
      }
    : {};

  // Lens Blur's Refine brush: drag to paint Focus (stays sharp) or Blur dots; ⌥ flips it.
  const refineHandlers = painting
    ? {
        onPointerDown: (e: React.PointerEvent<HTMLDivElement>) => {
          if (zp.z.hand || e.button !== 0) return;
          (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
          const mode = e.altKey ? (refine === 'focus' ? 'blur' : 'focus') : (refine as 'focus' | 'blur');
          const d = at(e);
          setRefineStroke({ mode, dots: [{ x: d.x, y: d.y, r: brushRadius(refineSize) }] });
        },
        onPointerMove: (e: React.PointerEvent<HTMLDivElement>) => {
          const d = at(e);
          setRefineAt({ x: d.x, y: d.y });
          if (!refineStroke) return;
          const r = brushRadius(refineSize);
          const last = refineStroke.dots[refineStroke.dots.length - 1];
          if (Math.hypot(d.x - last.x, d.y - last.y) > r * 0.5 && refineStroke.dots.length < 400) setRefineStroke({ ...refineStroke, dots: [...refineStroke.dots, { x: d.x, y: d.y, r }] });
        },
        onPointerLeave: () => setRefineAt(null),
        onPointerUp: () => {
          if (!refineStroke) return;
          const lb = recipe.lensBlur ?? {};
          const k = refineStroke.mode === 'focus' ? 'focusBrush' : 'blurBrush';
          const round = (v: number) => Math.round(v * 1e4) / 1e4;
          const dots = refineStroke.dots.map((d) => ({ x: round(d.x), y: round(d.y), r: round(d.r) }));
          dispatch({ type: 'recipe/set', id: p.id, recipe: { ...recipe, lensBlur: { ...lb, [k]: [...(lb[k] ?? []), ...dots] } }, label: refineStroke.mode === 'focus' ? 'Lens Blur: painted focus' : 'Lens Blur: painted blur', by: 'you' });
          setRefineStroke(null);
        },
      }
    : {};
  // A brush dot's size on the stage: `r` is a share of the long edge.
  const dotSize = (r: number) => `${2 * r * 100 * Math.max(1, 1 / frame)}%`;
  const refineDots = painting
    ? [
        ...(recipe.lensBlur?.focusBrush ?? []).map((d) => ({ ...d, mode: 'focus' })),
        ...(recipe.lensBlur?.blurBrush ?? []).map((d) => ({ ...d, mode: 'blur' })),
        ...(refineStroke?.dots.map((d) => ({ ...d, mode: refineStroke.mode })) ?? []),
      ]
    : [];

  const diff = take && (
    <div className="take-diff" data-testid="take-diff">
      <div className="row">
        <div style={{ fontWeight: 500 }}>{take.title}</div>
        <span className="grow" />
        <span className="faint" style={{ fontSize: 12 }}>vs your edit</span>
      </div>
      {takeDiff(recipe, take.recipe).map(([k, a, b]) => (
        <div key={k} className="diff-row">
          <span className="faint">{k}</span>
          <span className="mono faint">{a}</span>
          <span className="mono">{b}</span>
        </div>
      ))}
    </div>
  );
  const takesPanel = (
    <TakesPanel
      photo={p}
      recipe={live}
      look={state.look}
      list={takes.list}
      pick={pick}
      onPick={setPick}
      onPeek={setPeek}
      onAccept={accept}
      amount={amount}
      onAmount={setAmount}
      onDismiss={dismiss}
      onMore={() => void more()}
      onCancel={() => coming && void cancelTakes(p.id, coming).then(() => dispatch({ type: 'toast', text: 'Cancelled the new Suggestions' }))}
      job={coming}
      held={!coming ? null : coming.focus && !queue?.paused ? null : queue?.paused ? 'Paused' : queue?.battery_paused ? 'Waiting for the charger' : null}
      waiting={takes.loading ? 'Loading…' : 'None for this photo yet. Press R to ask for some'}
      diff={diff}
    />
  );

  const groups: { key: string; items: Version[] }[] = [];
  for (let i = versions.length - 1; i >= 0; i--) {
    const v = versions[i];
    const changed = v.recipe.local.filter((l) => {
      const prev = versions[i - 1]?.recipe.local.find((x) => x.id === l.id);
      return prev && JSON.stringify(prev) !== JSON.stringify(l);
    });
    const key = v.by + '/' + (changed.length === 1 ? 'mask/' + changed[0].id : v.label.replace(/ [+-]?\d+(\.\d+)?%?$/, ''));
    const last = groups.at(-1);
    if (last && last.key === key && !expanded && v.by === 'you') last.items.push(v);
    else groups.push({ key, items: [v] });
  }
  const historyPanel = (
    <div className="dev-panel" style={{ paddingLeft: 0, paddingRight: 0 }}>
      <div className="dev-title" style={{ padding: '0 12px' }}>
        <span>History</span>
        <span className="grow" />
        {versions.length > 0 && <span className="faint dev-note">v{versions.length}</span>}
      </div>
      {!versions.length && <div className="faint" style={{ padding: '0 12px', fontSize: 12 }}>No changes yet. Every edit, yours or the AI's, becomes a Version here.</div>}
      {(expanded || groups.length < versions.length) && <Button variant="ghost" size="sm" onClick={() => setExpanded(!expanded)}>{expanded ? 'Group related changes' : 'Show all ' + versions.length + ' steps'}</Button>}
      {preview && <div className="dev-note">
        <div>v{preview.n} · {preview.recipe.local.length} Masks{preview.recipe.look ? ' · Using today’s Look' : ''}</div>
        <div>Hold backslash for your current edit.</div>
        <Button variant="ghost" size="sm" onClick={() => setOwnCrop(!ownCrop)}>{ownCrop ? 'Use current crop' : 'Show original framing'}</Button>
        <Button size="sm" data-testid="restore-version" onClick={() => { restore(preview); setSelected(null); }}>Restore v{preview.n}</Button>
        <Button size="sm" variant="ghost" onClick={() => setSelected(null)}>Close preview</Button>
      </div>}
      {groups.map(({ items: [v, ...rest] }, i) => (
        <button key={v.n} className={'version ' + ((preview ? preview.n === v.n : i === 0) ? 'cur' : '')} onClick={() => setSelected(v)} title="Preview this Version">
          {rest.length > 0 && <span className="faint">{rest.length + 1} steps</span>}
          <span className="mono faint" style={{ width: 28 }}>v{v.n}</span>
          <span className="grow" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{v.label}</span>
          <span className={`who ${v.by}`}>{v.by === 'ai' ? 'AI' : 'You'}</span>
        </button>
      ))}
    </div>
  );

  const controls = (
    <>
    <Navigator z={zp.z}>
      <PhotoView photo={p} recipe={live} look={state.look} rendered={render.url} style={{ borderRadius: 0 }} />
    </Navigator>
    <div className="dev-scroll" role="tabpanel" aria-label={tab}>
      {tab === 'edit' && <EditPanel key={p.id} photo={p} recipe={recipe} look={state.look} versions={versions.length} shown={shown} onShown={setShown} onHover={setHover} onAuto={auto} onPick={(label, then) => setPicking({ label, then })} helpers={helpers} onHelpers={setHelpers} showingTake={pick >= 0 || !!coming} takes={takesPanel} lensBlur={{ visualize: depthView, onVisualize: setDepthView, refine, onRefine: setRefine, size: refineSize, onSize: setRefineSize, depth }} />}
      {tab === 'crop' && <CropPanel photoId={p.id} recipe={recipe} frame={sideways(recipe) ? 1 / frame : frame} />}
      {tab === 'heal' && <HealPanel photoId={p.id} recipe={recipe} sel={selSpot} onSel={setSelSpot} brush={healBrush} onBrush={setHealBrush} onRepick={(id) => void repick(id)} />}
      {tab === 'masking' && <MaskingPanel photo={p} recipe={recipe} overlay={masks} onOverlay={setMasks} sel={selMask} onSel={(id) => (setSelMask(id), setSelPart(null))} brush={brush} onBrush={setBrush} part={selPart} onPart={setSelPart} onPick={(label, then) => setPicking({ label, then })} deep={deep} />}
      {tab === 'presets' && <PresetsPanel photo={p} recipe={recipe} look={state.look} onHover={setHover} onSet={setFromPreset} onAuto={auto} />}
      {tab === 'history' && historyPanel}
    </div>
    {offer && tab === 'edit' && <ApplyLookOffer count={offerCount} onOpen={() => setApplyOpen(true)} onDismiss={() => setOfferGone(offerKey)} />}
    </>
  );
  const strip = (
    <ToolStrip
      value={tab}
      onChange={setTab}
      tools={[
        { id: 'edit', label: 'Edit', icon: SlidersHorizontal, keys: 'E' },
        { id: 'crop', label: 'Crop', icon: CropIcon, keys: 'C' },
        { id: 'heal', label: 'Heal', icon: Bandage, keys: 'H', badge: spotsOf(recipe).length || undefined },
        { id: 'masking', label: 'Masking', icon: SquareDashedMousePointer, keys: 'M', badge: recipe.local.length || undefined },
        { id: 'presets', label: 'Presets', icon: Layers, keys: '⇧P' },
        { id: 'history', label: 'History', icon: History, badge: versions.length || undefined },
      ]}
    />
  );

  return (
    <>
      {deep && <LayersPanel photoId={p.id} recipe={recipe} sel={selMask} onSel={(id) => (setSelMask(id), setSelPart(null), setTab('masking'))} onOpen={setTab} onBrush={() => (setBrush(true), setMasks(true))} others={order.filter((x) => x !== p.id)} selecting={picker} onSelecting={(on) => (setPicker(on), on && setBrush(false))} />}
      <main className="panel main" style={{ flexDirection: 'column' }} data-deep={deep || undefined}>
        <header className="panel-head toolbar" data-testid="edit-head">
          <HeadLead>
            <span className="mono trunc" title={p.file}>{p.file}</span>
          </HeadLead>
          <ModeSwitch mode="edit" current={p.id} />
          <span className="vsep" />
          {before && !view && !preview ? <span className="compare-label">Before</span> : source && <span className="faint" data-testid="edit-source">{source}</span>}
          <span className="grow" />
          <Tip label={deep ? 'Leave Deep mode' : 'Deep mode: Layers, blend modes, Remove'} keys="D">
            <Button variant={deep ? 'default' : 'ghost'} size="sm" aria-pressed={deep} onClick={toggleDeep} data-testid="deep-toggle">
              <Layers2 size={12} /> <span className="btn-label">Deep</span>
            </Button>
          </Tip>
          <Tip label={`Hold \\ for ${take ? 'your edit' : 'before'}`} keys={'\\'}>
            <span className="faint head-hint" hidden={before} style={{ fontSize: 11 }}>
              <Kbd quiet>{'\\'}</Kbd> {take ? 'your edit' : 'before'}
            </span>
          </Tip>
          <ApplyLook hero={p} recipe={live} open={applyOpen} onOpenChange={setApplyOpen} before={before} onApplied={() => setOfferGone(offerKey)}>
            <Button variant="ghost" size="sm" className={applyOpen ? 'bg-chip text-text' : undefined} aria-label="Apply look to Shoot (⇧⌘A)" title="Apply this Photo's look to the rest of the Shoot, each matched to its own light (⇧⌘A)" data-testid="apply-look-open">
              <Copy size={12} /> <span className="btn-label">Apply look</span>
              {offer && <span className="apply-dot" aria-hidden />}
            </Button>
          </ApplyLook>
          <Framing open={framingOpen} onOpenChange={setFramingOpen} before={before}>
            <Button variant="ghost" size="sm" className={framingOpen ? 'bg-chip text-text' : undefined} aria-label="Crop and straighten the Shoot (⌥⌘R)" title="Straighten crooked horizons and walls, and tighten loose framing, across the Shoot (⌥⌘R)" data-testid="framing-open">
              <CropIcon size={12} /> <span className="btn-label">Crop &amp; straighten</span>
            </Button>
          </Framing>
        </header>
        {conflict && <div className="panel-head toolbar" role="alert">
          <span>Unsaved draft</span>
          <Button size="sm" variant="ghost" onClick={() => setCompareSaved(!compareSaved)}>{compareSaved ? 'Show draft' : 'Compare saved edit'}</Button>
          <Button size="sm" variant="ghost" onClick={() => resolveConflict(false)}>Use saved edit</Button>
          <Button size="sm" onClick={() => resolveConflict(true)}>Save draft as new Version</Button>
        </div>}
        <FlagMenu v={verdictOf(state, p.id)} onSet={(v) => flag(p.id, v)} onRemove={() => remove(p.id)}>
        <div className="stage" data-testid="edit-stage" data-mark={state.overrides[p.id]} {...zp.stageProps}>
          <DriveDownloadBar dl={dl} file={p.file} />
          <div className="stage-fit"><PhotoView photo={p} size="full" recipe={view && !before ? view.recipe : live} look={state.look} original={before && !view && !preview}
            originalFrame={tab === 'crop' ? undefined : render.matrix}
            onRendered={source === 'Preview' && !dl.waiting && !view && !preview && render.url ? () => {
              zp.z.originalReady(render.matrix);
              setSource('Original');
            } : undefined}
            rendered={view ? (before ? render.url : viewUrl) : (detail.url ?? render.url)} tile={view ? null : detail.tile} matrix={render.matrix} engineMasks={view ? undefined : engineMasks} showMasks={(masks || brush || tab === 'masking') && !before && !view} maskFocus={tab === 'masking' && selMask && !masks ? selMask : null} className={brush || painting || picker ? 'brushing' : ''} {...(brush ? brushHandlers : picker ? pickerHandlers : refineHandlers)}>
            {preview && <span className="compare-flag" data-testid="version-preview">{before ? 'Current edit' : 'Preview · v' + preview.n}</span>}
            {view && <span className="compare-flag" data-testid="previewing">{before ? 'Your edit' : `Previewing · ${view.title}`}</span>}
            {!LIVE && view?.recipe.crop && !before && (
              <span className="crop-box" style={{ left: `${view.recipe.crop.x * 100}%`, top: `${view.recipe.crop.y * 100}%`, width: `${view.recipe.crop.w * 100}%`, height: `${view.recipe.crop.h * 100}%`, transform: `rotate(${view.recipe.crop.angle}deg)` }} />
            )}
            {LIVE && render.busy && !before && !view && <span className="compare-flag" data-testid="rendering">Rendering…</span>}
            {brush && !stroke && <span className="compare-flag">Drag to paint a Mask · Esc to stop</span>}
            {lensOn && depthView && depth.info?.image && !before && !view && <img className="depth-view" src={depth.info.image} alt="Depth map" data-testid="depth-view" />}
            {refineDots.map((d, i) => (
              <span key={i} className={`refine-dot ${d.mode}`} style={{ left: `${d.x * 100}%`, top: `${d.y * 100}%`, width: dotSize(d.r), aspectRatio: '1' }} />
            ))}
            {painting && refineAt && !refineStroke && <span className="refine-cursor" style={{ left: `${refineAt.x * 100}%`, top: `${refineAt.y * 100}%`, width: dotSize(brushRadius(refineSize)), aspectRatio: '1' }} />}
            {painting && !refineStroke && <span className="compare-flag">Paint {refine === 'focus' ? 'what stays sharp' : 'what blurs'} · ⌥ for {refine === 'focus' ? 'Blur' : 'Focus'} · Esc to stop</span>}
            {placedMask && (placedMask.kind === 'linear' || placedMask.kind === 'radial') && !before && !take && (
              <MaskHandles
                mask={placedMask} matrix={render.matrix}
                onChange={(m, done) => {
                  const local = { ...placed!, mask: withPart(placed!.mask, selPart, m) };
                  if (!done) return setPlacing({ local });
                  dispatch({ type: 'recipe/local-upsert', id: p.id, local, label: `Moved ${placed!.name}` });
                  setPlacing(null);
                }}
              />
            )}
            {picking && !before && !take && (
              <PickOverlay
                label={picking.label}
                onCancel={() => setPicking(null)}
                onPick={(at) => {
                  setPicking(null);
                  picking.then(at);
                }}
              />
            )}
            {tab === 'heal' && !before && !take && (
              <HealOverlay
                spots={spotsOf(drawn)}
                sel={selSpot}
                frame={frame}
                r={healBrush.r}
                onAdd={(x, y) => void addSpot(x, y)}
                onSel={setSelSpot}
                onChange={(spot, done) => {
                  if (!done) return setPlacing({ spot });
                  saveSpots(spotsOf(recipe).map((s) => (s.id === spot.id ? spot : s)), 'Moved a Spot');
                  setPlacing(null);
                }}
              />
            )}
            {tab === 'crop' && !before && !take && (
              <CropOverlay
                crop={crop}
                onChange={(c, done, label) => {
                  if (!done) return setPlacing({ crop: c });
                  dispatch({ type: 'recipe/set', id: p.id, recipe: { ...recipe, crop: c }, label: label ?? 'Moved crop', by: 'you' });
                  setPlacing(null);
                }}
              />
            )}
          </PhotoView></div>
          <ZoomReadout z={zp.z} loading={zoomed && detail.loading} faces={visibleFaces} draft={detail.failed || (Boolean(live.global.denoise) && !before && !view && need > longEdge(p) / 2 && detail.state !== 'full' && detail.state !== 'unsupported')} />
        </div>
        </FlagMenu>
        {deep ? null : onPick ? <PicksRail open={p.id} onFlag={flag} onRemove={remove} /> :
          <Filmstrip order={order} pos={pos} open={(n) => go({ name: 'edit', id: n })} onFlag={flag} onRemove={remove} />}
      </main>
      <SidePanel label="Edit" strip={strip}>
        {controls}
      </SidePanel>
    </>
  );
}
