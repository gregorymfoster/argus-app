import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { useHotkeys } from '@/ui/hotkeys';
import { useVirtualizer } from '@tanstack/react-virtual';
import { Award, Check, Cloud, ChevronDown, CircleHelp, Columns2, Copy, Download, Flag, FileWarning, Folder, FolderInput, FolderPlus, Grid2x2, Grid3x3, Layers, RotateCcwSquare, RotateCwSquare, Scissors, SlidersHorizontal, Sparkles, Square, Star, Trash2, Upload, Wand2, X } from 'lucide-react';
import { toast } from 'sonner';
import { LIVE, inCollection, movePhotos, revealInFinder } from '../data/live';
import { importingBytes } from '../data/import';
import { call } from '../data/backend';
import { type AiState } from '../data/aiStatus';
import { useEyeFlags, type EyeFlags } from '../data/facts';
import { EyeBadges } from '../ui/EyeBadges';
import { damagedTitle, useDamaged, type DamagedPhoto } from '../data/damaged';
import { IN_DRIVE_TITLE, useInDrive } from '../data/cloud';
import { askRemove } from '../ui/Remove';
import { OTHER_SHOOTS, PHOTOS, PHOTO_BY_ID, SHOOT, STACK_BY_ID, stackOf } from '../data/shoot';
import type { Photo, Suggestion, Verdict } from '../domain/types';
import { recipeOf, roundIn, starsOf, useLibrary, verdictOf } from '../store/library';
import { autoAction, runAuto } from '../data/auto';
import { usePref } from '../store/variants';
import { FILTERS, useGridFilter, type Filter } from '../data/gridFilter';
import { MIN_FLAGS, useLearnAsYouCull, type Learning } from '../data/learn';
import { Hint, useHint } from '../ui/Hint';
import { aiHasCulled, openAiGuide } from '../ui/AiGuide';
import { keeperRank, keepersAt, keepersReset, useKeepers } from '../data/keepers';
import { acceptCropOffers, dismissCropOffers, useCropOffers, type CropOffers } from '../data/cropOffer';
import { sortToString } from '../domain/sort';
import { go } from '../router';
import { PhotoView } from '../ui/PhotoView';
import { eta } from '../ui/Progress';
import { FlagButtons, useTileStamp, VerdictChip } from '../ui/Flags';
import { Tick } from '../ui/motion';
import { EmptyState } from '../ui/Empty';
import { STAR_KEYS, Stars } from '../ui/Stars';
import { ModeSwitch } from '../ui/ViewBar';
import { SortMenu, toggleKeepers, toggleStars, useSort } from '../ui/Sort';
import { sortBy, sortPhotos } from '../domain/sort';
import { aiName } from '../data/live';
import { ESC_OUTSIDE_DIALOGS, Kbd, MenuKeys, Seg, Tip, VERDICT_KEYS, VERDICT_HOTKEYS } from '../ui/kit';
import { HandToAi } from '../ui/HandToAi';
import { picksOf } from '../data/modes';
import { askSettings, hasCopiedSettings, lastGroups, pasteClip, pasteSettings, useSettingsKeys } from '../ui/PasteSettings';
import { rotatePhotos, useRotateKeys } from '../ui/rotate';
import { askAuto, openApply } from '../ui/ApplyEdit';
import { ALL_GROUPS } from '../domain/settings';
import { Button } from '@/components/ui/button';
import { FoundLine } from '../ui/Search';
import { Slider } from '@/components/ui/slider';
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuSeparator, ContextMenuSub, ContextMenuSubContent, ContextMenuSubTrigger, ContextMenuTrigger, DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/menu';
import { StatusFoot } from '../ui/StatusBar';
import { newestShootFirst } from '../domain/shootOrder';
import { errorText } from '../data/errors';


// Thumbnail width in CSS pixels, before tiles stretch to fill the row.
export const THUMB_MIN = 72;
export const THUMB_MAX = 420;
export const THUMB_DEFAULT = 132;
/** Matches the engine's grid thumbnails (`THUMB_EDGE` in engine/src/commands.rs). */
const THUMB_EDGE = 480;
const clampThumb = (n: number) => Math.max(THUMB_MIN, Math.min(THUMB_MAX, n));

interface TileProps {
  p: Photo;
  /** Arrived with the latest batch of an Import: its place in that batch, for a staggered pop-in. */
  arrive?: number;
  multi: boolean;
  v: Verdict | null;
  you: boolean;
  stars: { stars: number; you: boolean };
  /** Rank in Best Photos, shown once the Shoot is culled. */
  best?: number;
  /** Cull Round reached (GLOSSARY: Round): a badge from Round 2 on. */
  round?: number;
  hero?: boolean;
  /** How many Suggestions are waiting for this Photo. */
  takes?: number;
  /** Whether the background AI is on this Photo now or has it queued. */
  ai?: AiState;
  /** Closed eyes or soft focus from the eyes model. */
  eyes?: EyeFlags | null;
  /** The RAW is partly noise or another photo (a failing card). */
  damaged?: DamagedPhoto | null;
  /** The original is only in Google Drive (ADR 0022). */
  inDrive?: boolean;
  onStars: (n: number) => void;
  selected: boolean;
  current: boolean;
  /** Frames in this Photo's Stack, when the tile stands for it (0 otherwise). */
  stackSize: number;
  expanded: boolean;
  /** Where the tile sits in an expanded Stack: its frame number, and whether it starts or ends the run. */
  stackPos?: number;
  stackFirst?: boolean;
  stackLast?: boolean;
  /** The frame a collapsed Stack shows (its kept Pick, else its best frame). */
  stackCover?: boolean;
  culling: boolean;
  onToggleStack: () => void;
  onClick: (e: React.MouseEvent) => void;
  onSet: (v: Verdict) => void;
  /** The right-click menu's actions on this Photo (and the selection), read when it opens. */
  menu: () => TileMenu;
  /** Small enough for the grid thumbnail (a tenth of the preview's pixels to decode). */
  small?: boolean;
}

const capturedOf = (p: Photo) => p.meta?.captured ?? '';

/** A new Shoot's name before the person renames it: the engine dates it by its first Photo,
 * so only the part of the day is given, as Import's Splits are named. */
function partOfDay(ids: string[]): string {
  const first = ids.map((id) => capturedOf(PHOTO_BY_ID[id])).sort()[0] ?? '';
  const h = Number(first.slice(11, 13));
  return Number.isNaN(h) || !first ? 'Shoot' : h >= 5 && h < 12 ? 'Morning' : h < 17 && h >= 12 ? 'Afternoon' : h < 21 && h >= 17 ? 'Evening' : 'Night';
}

interface TileMenu {
  /** How many other Photos are selected, for "to selection" items. */
  others: number;
  onAuto: () => void;
  onApplyToSelection: () => void;
  onPaste: () => void;
  onSync: () => void;
  onCompare: () => void;
  onExport: () => void;
  onRemove: () => void;
  /** Rotate the Photo under the menu (and the selection, when it is in it) a quarter turn. */
  onRotate: (by: number) => void;
  /** Its Stack's size and whether it is expanded, for the Stack items. */
  stack: { size: number; open: boolean; any: boolean };
  onToggleStack: () => void;
  onAllStacks: (open: boolean) => void;
  /** The Photo under the menu is in the selection, so selection items act on all of it. */
  selected: boolean;
  /** Shoots the Photos can move to (not the open one), newest first. */
  shoots: { id: string; name: string }[];
  /** Move the Photos to that Shoot, or to a new one when null. */
  onMoveTo: (shootId: string | null) => void;
  /** Move this Photo and every later one into a new Shoot (null when no Shoot is open). */
  onSplitHere: (() => void) | null;
}

type TileInfo = 'full' | 'compact' | 'photo';
const TILE_INFO: TileInfo[] = ['full', 'compact', 'photo'];
const TILE_INFO_LABEL: Record<TileInfo, string> = { full: 'everything', compact: 'flag, Stack and stars', photo: 'photo only' };

// A grid tile re-renders only when what it shows changed (a flag used to re-render every
// tile on screen). Its handlers are ignored here: the screen routes them through its latest
// state, so a tile that skipped a render never acts on an old selection.
const sameTile = (a: TileProps, b: TileProps) =>
  (Object.keys({ ...a, ...b }) as (keyof TileProps)[]).every((k) =>
    typeof a[k] === 'function' ? typeof b[k] === 'function' : k === 'stars' ? a.stars.stars === b.stars.stars && a.stars.you === b.stars.you : Object.is(a[k], b[k]),
  );

/** What an empty grid says, with Greg's art and the one next step (docs/design.md, Feedback and motion). */
function GridEmpty({ library, shoot, hidden, filter, stars, showAll }: { library: boolean; shoot: boolean; hidden: number; filter: Filter; stars: number; showAll: () => void }) {
  if (!library || !shoot)
    return (
      <EmptyState art="tray" title={library ? 'This Shoot is empty' : 'No photos yet'} testId="grid-empty">
        Import a card or a folder. Argus reads the originals in place and never changes them.
        <Button variant="default" onClick={() => go({ name: 'import' })} data-testid="empty-import">
          Import a Shoot <Kbd>⇧⌘I</Kbd>
        </Button>
      </EmptyState>
    );
  const all = (
    <Button variant="outline" size="sm" onClick={showAll} data-testid="empty-show-all">
      Show all
    </Button>
  );
  if (filter === 'unflagged' && !stars)
    return (
      <EmptyState art="culled" title="Nothing left to cull" testId="grid-empty">
        Every Photo in this Shoot has a flag.
        {all}
      </EmptyState>
    );
  const what = { all: 'Photos', pick: 'Picks', reject: 'Rejects', unflagged: 'Unflagged Photos', best: 'Best Photos' }[filter];
  return (
    <EmptyState
      title={<span data-testid="empty-hidden">{hidden.toLocaleString()} {hidden === 1 ? 'Photo is' : 'Photos are'} hidden by the filter</span>}
      testId="grid-empty"
    >
      {stars ? `No ${what} with ${stars}★ or more.` : filter === 'pick' ? 'No Picks yet. Z picks the Photo under the cursor.' : `No ${what} yet.`}
      {all}
    </EmptyState>
  );
}

/** Stagger only the first visible batch. Drop the map once it settles so scrolling
 * or changing the grid size can't replay an entrance. */
function useArrivals(imported: number, importing: boolean) {
  const last = useRef(imported);
  const started = useRef(false);
  const [arrivals, setArrivals] = useState<Map<string, number> | null>(null);
  useEffect(() => {
    if (!importing) started.current = false;
    else if (!started.current && imported > last.current) {
      started.current = true;
      setArrivals(new Map(PHOTOS.slice(last.current, Math.min(imported, last.current + 40)).map((p, i) => [p.id, i])));
    }
    last.current = imported;
  }, [imported, importing]);
  useEffect(() => {
    if (!arrivals) return;
    const timeout = window.setTimeout(() => setArrivals(null), 220);
    return () => clearTimeout(timeout);
  }, [arrivals]);
  return arrivals;
}

const Tile = memo(function Tile({ p, arrive, multi, v, you, stars, best, round, hero, takes, ai, eyes, damaged, inDrive, onStars, selected, current, stackSize, expanded, stackPos, stackFirst, stackLast, stackCover, culling, onToggleStack, onClick, onSet, menu, small }: TileProps) {
  const stk = stackSize > 1 ? ['stk', expanded ? 'stk-open' : 'stk-shut', stackCover && 'stk-cover', stackFirst && 'stk-first', stackLast && 'stk-last'] : [];
  const tile = useTileStamp(v, !!you && !multi);
  const cls = ['tile', arrive != null && 'arrive', hero && 'hero', selected && 'sel', current && 'cur', v === 'reject' && 'faded', ...stk].filter(Boolean).join(' ');
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>
        <figure ref={tile} className={cls} style={arrive != null ? ({ '--i': Math.min(arrive, 24) } as CSSProperties) : undefined} onClick={onClick} onDoubleClick={() => go({ name: 'loupe', id: p.id })} data-testid={`tile-${p.id}`} data-verdict={v ?? ''} data-mark={you && !multi ? v : undefined}>
          <div className="ph">
            <PhotoView photo={p} size={small ? 'tile' : 'thumb'} edits style={{ width: '100%', height: '100%', borderRadius: 0 }} />
            <VerdictChip v={v} you={you} />
            <div className="tile-tr">
              {inDrive && (
                <Tip label={IN_DRIVE_TITLE}>
                  <span className="best-badge drive-badge" data-testid="drive-badge" aria-label="In Drive">
                    <Cloud size={10} strokeWidth={2.2} />
                    {!small && <span className="drive-text">In Drive</span>}
                  </span>
                </Tip>
              )}
              {stackSize > 1 && (
                <Tip label={expanded ? `Collapse Stack (frame ${stackPos} of ${stackSize}${stackCover ? ', the cover' : ''})` : `Expand Stack of ${stackSize}`} keys="S">
                  <button
                    className="badge stack-badge"
                    data-testid="stack-badge"
                    aria-label={expanded ? 'Collapse Stack' : `Expand Stack of ${stackSize}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onToggleStack();
                    }}
                  >
                    {(!expanded || stackCover) && <Layers size={10} strokeWidth={2.2} />}
                    {expanded ? `${stackPos}/${stackSize}` : stackSize}
                  </button>
                </Tip>
              )}
              {!!round && round > 1 && (
                <Tip label={`Kept through Round ${round} of Cull`}>
                  <span className="best-badge round-badge" data-testid="round-badge" aria-label={`Round ${round}`}>
                    R{round}
                  </span>
                </Tip>
              )}
              {best != null && hero === undefined && (
                <Tip label={`Number ${best} of the Shoot's Best Photos`} keys="B">
                  <span className="best-badge" aria-label={`Best Photos number ${best}`}>
                    <Award size={10} strokeWidth={2.2} />
                    {best}
                  </span>
                </Tip>
              )}
            </div>
            {hero !== undefined && best != null && <span className="rank">#{best}</span>}
            {!!takes && v !== 'reject' && (
              <Tip label={`${takes} Suggestion${takes > 1 ? 's' : ''} to review in Edit`} keys="A accepts the first">
                <span className="takes-badge" data-testid="takes-badge">
                  <Sparkles size={10} strokeWidth={2.2} />
                  {takes}
                </span>
              </Tip>
            )}
            {!takes && ai && (
              <Tip label={ai === 'working' ? 'The AI is on this photo now' : 'Waiting for the AI: Suggestions come when its turn comes'}>
                <span className={`ai-mark ${ai}`} data-testid="ai-mark" data-ai={ai} aria-label={ai === 'working' ? 'AI working' : 'Queued for AI'} />
              </Tip>
            )}
            <EyeBadges flags={eyes ?? null} />
            {damaged && (
              <Tip label={damagedTitle(damaged)}>
                <span className="eye-badge damaged-badge" data-testid="damaged-badge" aria-label="Damaged">
                  <FileWarning size={11} strokeWidth={2.2} />
                </span>
              </Tip>
            )}
            {culling && <div className="shimmer" />}
            {!culling && <FlagButtons v={v} onSet={onSet} />}
          </div>
          <figcaption title={p.reason || undefined}>
            {!culling && (stars.stars > 0 || stars.you) && <Stars n={stars.stars} you={stars.you} onSet={onStars} />}
            <span className="cap-text">{v && p.reason ? p.reason : culling ? 'Scoring…' : p.file}</span>
          </figcaption>
        </figure>
      </ContextMenuTrigger>
      <ContextMenuContent className="min-w-[280px]">
        <TileMenuItems p={p} stars={stars} onStars={onStars} onSet={onSet} menu={menu} />
      </ContextMenuContent>
    </ContextMenu>
  );
}, sameTile);

/** The right-click menu, built when it opens so it reflects the selection then. */
function TileMenuItems({ p, stars, onStars, onSet, menu: menuOf }: Pick<TileProps, 'p' | 'stars' | 'onStars' | 'onSet' | 'menu'>) {
  const menu = menuOf();
  return (
    <>
      <ContextMenuItem onSelect={() => onSet('pick')}>
        <Flag size={13} /> Pick <MenuKeys keys={['Z']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={() => onSet('reject')}>
        <X size={13} /> Reject <MenuKeys keys={['X']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={() => onSet('unflagged')}>
        <span style={{ width: 13 }} /> Clear flag <MenuKeys keys={['U']} />
      </ContextMenuItem>
      <div className="menu-rate" role="group" aria-label="Rate">
        <Star size={13} />
        <span>Rate</span>
        <span className="grow" />
        <Stars n={stars.stars} you={stars.you} onSet={onStars} />
      </div>
      <ContextMenuSeparator />
      <ContextMenuItem onSelect={menu.onAuto}>
        <Wand2 size={13} /> Auto <MenuKeys keys={['⇧', 'A']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={() => go({ name: 'edit', id: p.id })}>
        <SlidersHorizontal size={13} /> Edit <MenuKeys keys={['D']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={() => menu.onRotate(-1)}>
        <RotateCcwSquare size={13} /> Rotate left <MenuKeys keys={['⌘', '[']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={() => menu.onRotate(1)}>
        <RotateCwSquare size={13} /> Rotate right <MenuKeys keys={['⌘', ']']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={menu.onApplyToSelection} disabled={menu.others === 0}>
        <Copy size={13} /> Apply this edit to {menu.others ? `${menu.others} selected` : 'selection'} <MenuKeys keys={['⌘', '⇧', 'A']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={() => askSettings({ mode: 'copy', from: p.id, targets: [] })}>
        <span style={{ width: 13 }} /> Copy settings… <MenuKeys keys={['⌘', '⇧', 'C']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={menu.onPaste} disabled={!hasCopiedSettings()}>
        <span style={{ width: 13 }} /> Paste settings{menu.others > 0 && menu.selected ? ` to ${menu.others + 1} Photos` : ''} <MenuKeys keys={['⌘', '⇧', 'V']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={menu.onSync} disabled={menu.others === 0}>
        <span style={{ width: 13 }} /> Sync settings to {menu.others ? `${menu.others} selected` : 'selection'}… <MenuKeys keys={['⌘', '⇧', 'S']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={menu.onCompare} disabled={menu.others === 0 && !p.stackId}>
        <Columns2 size={13} /> {menu.others === 0 && p.stackId ? 'Stack side by side' : 'Side by side with selection'} <MenuKeys keys={['C']} />
      </ContextMenuItem>
      {menu.stack.any && (
        <>
          <ContextMenuItem onSelect={menu.onToggleStack} disabled={menu.stack.size < 2}>
            <Layers size={13} /> {menu.stack.size < 2 ? 'Not in a Stack' : menu.stack.open ? `Collapse Stack of ${menu.stack.size}` : `Expand Stack of ${menu.stack.size}`} <MenuKeys keys={['S']} />
          </ContextMenuItem>
          <ContextMenuItem onSelect={() => menu.onAllStacks(true)}>
            <span style={{ width: 13 }} /> Expand all Stacks
          </ContextMenuItem>
          <ContextMenuItem onSelect={() => menu.onAllStacks(false)}>
            <span style={{ width: 13 }} /> Collapse all Stacks
          </ContextMenuItem>
        </>
      )}
      <ContextMenuSeparator />
      <ContextMenuSub>
        <ContextMenuSubTrigger disabled={!LIVE} data-testid="tile-move">
          <FolderInput size={13} /> {menu.others > 0 && menu.selected ? `Move ${menu.others + 1} Photos to Shoot` : 'Move to Shoot'}
        </ContextMenuSubTrigger>
        <ContextMenuSubContent className="max-h-[360px] overflow-y-auto">
          <ContextMenuItem onSelect={() => menu.onMoveTo(null)} data-testid="tile-move-new">
            <FolderPlus size={13} /> New Shoot
          </ContextMenuItem>
          {menu.shoots.length > 0 && <ContextMenuSeparator />}
          {menu.shoots.map((s) => (
            <ContextMenuItem key={s.id} onSelect={() => menu.onMoveTo(s.id)} data-testid="tile-move-to">
              <span style={{ width: 13 }} /> {s.name}
            </ContextMenuItem>
          ))}
        </ContextMenuSubContent>
      </ContextMenuSub>
      <ContextMenuItem disabled={!LIVE || !menu.onSplitHere} onSelect={() => menu.onSplitHere?.()} data-testid="tile-split">
        <Scissors size={13} /> Split Shoot here
      </ContextMenuItem>
      <ContextMenuSeparator />
      <ContextMenuItem disabled={!LIVE} onSelect={() => revealInFinder({ photo_id: Number(p.id) }).catch((e) => toast(errorText(e), { id: 'argus' }))}>
        <Folder size={13} /> Show original in Finder <MenuKeys keys={['⌘', 'R']} />
      </ContextMenuItem>
      <ContextMenuItem onSelect={menu.onExport}>
        <Upload size={13} /> {menu.others > 0 && menu.selected ? `Export ${menu.others + 1} Photos…` : 'Export…'}
      </ContextMenuItem>
      <ContextMenuItem onSelect={() => void navigator.clipboard?.writeText(p.file).then(() => toast(`Copied ${p.file}`, { id: 'argus' }))}>
        <span style={{ width: 13 }} /> Copy file name
      </ContextMenuItem>
      <ContextMenuSeparator />
      <ContextMenuItem onSelect={menu.onRemove} data-testid="tile-remove">
        <Trash2 size={13} /> {menu.others > 0 && menu.selected ? `Remove ${menu.others + 1} Photos from Library…` : 'Remove from Library…'} <MenuKeys keys={['⌫']} />
      </ContextMenuItem>
    </>
  );
}

/** The runs of an expanded Stack's frames in one grid row: the band behind them spans these columns. */
function stackRuns(row: Photo[], pos: Record<string, { first: boolean; last: boolean }>) {
  const runs: { stackId: string; from: number; to: number; first: boolean; last: boolean }[] = [];
  row.forEach((p, j) => {
    if (!p.stackId || !pos[p.id]) return;
    const r = runs[runs.length - 1];
    if (r && r.stackId === p.stackId && r.to === j - 1) {
      r.to = j;
      r.last = pos[p.id].last;
    } else runs.push({ stackId: p.stackId, from: j, to: j, first: pos[p.id].first, last: pos[p.id].last });
  });
  return runs;
}

/** The grid's selection of two or more, for ⌘E (App owns the key; the selection lives here). */
export const gridSelection = { ids: [] as string[], review: [] as string[] };

export function CullScreen({ onExport, onCull }: { onExport: (ids?: string[]) => void; onCull: () => void }) {
  const { state, dispatch } = useLibrary();
  // Thumbnail size: pinch on the grid, the toolbar slider, or = and − as in Lightroom's
  // Grid (⌘+ / ⌘− zoom the whole app). Remembered for this viewer.
  const [thumb, setThumb] = usePref<string>('thumb', String(THUMB_DEFAULT));
  // Lightroom's grid view styles, cycled with J: everything, compact (flag, Stack, stars), or the photo alone.
  const [tileInfo, setTileInfo] = usePref<TileInfo>('tile-info', 'compact');
  // The grid's filters stay on, as Lightroom's Library filter does, until the person changes them:
  // leaving for the Loupe, Edit or another mode and coming back keeps them (Greg, 2026-11-02:
  // "I keep filtering on flagged, and the filter keeps unsetting"). The Loupe's filmstrip follows them.
  const { filter, setFilter, minStars, setMinStars, minRound, setMinRound, aiFilter, setAiFilter, takes, aiStatus, openTakes, aiOf, aiOk } = useGridFilter();
  const [sort, setSort] = useSort();
  // Learn as you cull: the AI's stars refresh from the person's flags (data/learn.ts).
  const learn = useLearnAsYouCull(state, dispatch, true);
  // Keepers first: the frames ahead of the cursor re-order as the person flags (data/keepers.ts).
  const keepers = useKeepers();
  // Edit as you cull: Shoot matches for the Picks and likely keepers, once a RAW is hand-edited.
  const crops = useCropOffers();
  // Sorted by Stars, the grid holds the order it had when the sort was chosen while the AI's
  // stars refresh, so nothing moves under the person (Greg, 2026-10-22); choosing it again re-sorts.
  const held = useRef<Record<string, number> | null>(null);
  const sortKey = sortToString(sort);
  useEffect(() => {
    held.current = null;
  }, [sortKey]);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [cur, setCur] = useState(0);
  const [sel, setSel] = useState<Set<string>>(new Set());
  // Removed Photos leave the selection too.
  useEffect(() => {
    gridSelection.ids = sel.size > 1 ? [...sel] : [];
    return () => void (gridSelection.ids = []);
  }, [sel]);
  useEffect(() => setSel((cur) => (cur.size && [...cur].some((id) => !PHOTO_BY_ID[id]) ? new Set([...cur].filter((id) => PHOTO_BY_ID[id])) : cur)), [state.imported]);
  const gridRef = useRef<HTMLDivElement>(null);
  const all = PHOTOS.slice(0, state.imported);
  const culled = aiHasCulled(state);
  const arrived = useArrivals(state.imported, state.importing);

  // Best Photos: the cull's ranked short list, minus any the person has since rejected.
  const bestPhotos = useMemo(
    () => (culled ? all.filter((p) => p.best != null && !(state.overrides[p.id] === 'reject')).sort((a, b) => a.best! - b.best!) : []),
    [all, culled, state.overrides],
  );
  const eyesOf = useEyeFlags();
  const damagedOf = useDamaged();
  const inDrive = useInDrive();
  // A collapsed Stack shows the frame that was kept (its best Pick, the one that went furthest in
  // the Cull Rounds), else its best frame.
  const cover = useMemo(() => {
    const out: Record<string, string> = {};
    const rank = (p: Photo) => (verdictOf(state, p.id) === 'pick' ? -100 * (1 + roundIn(state, p.id).round) : 0) + (p.stackRank ?? 99);
    for (const p of all) if (p.stackId && (!out[p.stackId] || rank(p) < rank(PHOTO_BY_ID[out[p.stackId]]))) out[p.stackId] = p.id;
    return out;
  }, [all, state]);
  const stackCount = Object.keys(cover).length;
  const visible = useMemo(() => {
    if (sort.key === 'stars' && !held.current) held.current = Object.fromEntries(all.map((p) => [p.id, starsOf(state, p.id).stars]));
    const stars = (id: string) => (sort.key === 'stars' && starsOf(state, id).you === false ? held.current?.[id] ?? starsOf(state, id).stars : starsOf(state, id).stars);
    const facts = { stars, verdict: (id: string) => verdictOf(state, id), keeper: keeperRank, round: (id: string) => roundIn(state, id).round };
    if (filter === 'best') {
      const best = bestPhotos.filter((p) => starsOf(state, p.id).stars >= minStars && aiOk(p));
      // Best Photos stay in rank order unless another sort is chosen.
      return sort.key === 'capture' ? best : sortPhotos(best, sort, facts, false);
    }
    const shown = all.filter((p) => {
      if (minStars && starsOf(state, p.id).stars < minStars) return false;
      if (minRound && roundIn(state, p.id).round < minRound) return false;
      if (!aiOk(p)) return false;
      if (!minStars && !minRound && p.stackId && cover[p.stackId] !== p.id && !expanded.has(p.stackId)) return false;
      return filter === 'all' || (verdictOf(state, p.id) ?? 'unflagged') === filter;
    });
    // The star filter shows every frame of a Stack, so they sort one by one then.
    return sortPhotos(shown, sort, facts, sort.key !== 'keepers' && !minStars && !minRound);
  }, [all, bestPhotos, cover, expanded, filter, minStars, minRound, state, aiFilter, takes, aiStatus, sort, keepers.version]);
  // Rounds reached so far, from 2 up, with how many Photos got at least that far.
  const rounds = useMemo(() => {
    const got = all.map((p) => roundIn(state, p.id).round);
    const top = Math.max(1, ...got);
    return [[0, all.length] as [number, number], ...Array.from({ length: top - 1 }, (_, i) => [i + 2, got.filter((r) => r >= i + 2).length] as [number, number])];
  }, [all, state]);
  const counts = useMemo(() => {
    const c = { all: all.length, pick: 0, reject: 0, unflagged: 0, best: bestPhotos.length };
    all.forEach((p) => {
      c[verdictOf(state, p.id) ?? 'unflagged']++;
    });
    return c;
  }, [all, bestPhotos, state]);
  const atLeast = useMemo(() => [0, 1, 2, 3, 4, 5].map((n) => all.filter((p) => starsOf(state, p.id).stars >= n).length), [all, state]);

  useEffect(() => {
    gridSelection.review = visible.filter((p) => sel.has(p.id)).map((p) => p.id);
    return () => void (gridSelection.review = []);
  }, [sel, visible]);
  const current = visible[Math.min(cur, visible.length - 1)];
  useEffect(() => keepersAt(current?.id ?? null, visible.map((p) => p.id)), [current, visible]);
  // Lightroom: flags apply to every selected photo, or the current one.
  const targets = sel.size ? [...sel] : current ? [current.id] : [];

  const setVerdict = (ids: string[], v: Verdict) => {
    if (ids.length === 1) dispatch({ type: 'verdict/set', id: ids[0], verdict: v, by: 'you' });
    else dispatch({ type: 'batch', label: `${ids.length} ${v === 'unflagged' ? 'unflagged' : `to ${v}`}`, actions: ids.map((id) => ({ type: 'verdict/set', id, verdict: v, by: 'you' })) });
  };
  const proposals = Object.values(takes).flat().filter((t) => t.proposal && t.status === 'open');
  const latest = proposals.reduce((n, t) => Math.max(n, t.proposal ?? 0), 0);
  // One take per Photo here, the app's first; Edit shows them side by side.
  const draft = proposals.filter((t, i) => t.proposal === latest && proposals.findIndex((o) => o.proposal === latest && o.photoId === t.photoId) === i);
  const reviewEdits = (edits: Suggestion[]) => openApply({
    kind: 'takes', takes: edits,
    words: { title: 'Review assistant edits', note: 'Each Photo has its own adjustments.', foot: 'will change. The rest stay waiting' },
    apply: (keep) => acceptNow(edits.filter((t) => keep.includes(t.photoId))),
  });
  // A accepts the first take on each target as one batch.
  // A: the first waiting take on each Photo; on more than one through the Apply popover.
  const acceptFirst = (ids: string[]) => {
    const staged = draft.filter((t) => ids.includes(t.photoId));
    if (staged.length) return reviewEdits(staged);
    const firsts = ids.map((id) => (takes[id] ?? []).find((t) => t.status === 'open' && !t.proposal)).filter((t) => !!t);
    if (!firsts.length) return dispatch({ type: 'toast', text: 'No Suggestions waiting on these Photos' });
    if (firsts.length > 1) return openApply({ kind: 'takes', takes: firsts, apply: (keep) => acceptNow(firsts.filter((t) => keep.includes(t.photoId))) });
    acceptNow(firsts);
  };
  const acceptNow = (firsts: Suggestion[]) => firsts.length && dispatch({ type: 'suggestion/accept', takes: firsts, label: `Suggestions on ${firsts.length} Photo${firsts.length > 1 ? 's' : ''}` });
  const setStars = (ids: string[], n: number) => {
    if (ids.length === 1) dispatch({ type: 'stars/set', id: ids[0], stars: n, by: 'you' });
    else dispatch({ type: 'batch', label: `${ids.length} to ${n} stars`, actions: ids.map((id) => ({ type: 'stars/set', id, stars: n, by: 'you' })) });
  };
  const changeSort = (s: typeof sort) => {
    if (s.key === 'keepers') keepersReset();
    setSort(s);
    setCur(0);
    setSel(new Set());
  };
  // Collapsing lands on the cover, as in Lightroom; expanding stays on the frame you were on.
  const toggleStack = (id: string) => {
    const open = expanded.has(id);
    setFollow(open ? cover[id] : (visible[cur]?.id ?? cover[id]));
    setExpanded((x) => {
      const n = new Set(x);
      if (open) n.delete(id);
      else n.add(id);
      return n;
    });
  };
  const setAllStacks = (open: boolean) => {
    setFollow(visible[cur]?.stackId && !open ? cover[visible[cur].stackId!] : (visible[cur]?.id ?? null));
    setExpanded(open ? new Set(Object.keys(cover)) : new Set());
  };
  // Each expanded Stack's frames, numbered in the order they show, and where its run starts and ends.
  const stackPos = useMemo(() => {
    const out: Record<string, { n: number; first: boolean; last: boolean }> = {};
    const seen: Record<string, number> = {};
    visible.forEach((p, i) => {
      if (!p.stackId || !expanded.has(p.stackId) || minStars || filter === 'best') return;
      seen[p.stackId] = (seen[p.stackId] ?? 0) + 1;
      out[p.id] = { n: seen[p.stackId], first: visible[i - 1]?.stackId !== p.stackId, last: visible[i + 1]?.stackId !== p.stackId };
    });
    return out;
  }, [visible, expanded, minStars, filter]);
  const move = (d: number) => {
    setSel(new Set());
    setCur((s) => Math.max(0, Math.min(visible.length - 1, s + d)));
  };
  // After a flag or star, move on to the Photo that was next, wherever it lands: under a
  // flag or star filter the flagged Photo leaves the grid, and sorted by stars or flag it
  // moves, so stepping the cursor by one would skip a Photo or jump away.
  const [follow, setFollow] = useState<string | null>(null);
  const moveOn = () => {
    const next = visible[Math.min(cur, visible.length - 1) + 1];
    if (next) setFollow(next.id);
  };
  useLayoutEffect(() => {
    if (!follow) return;
    const i = visible.findIndex((p) => p.id === follow);
    if (i >= 0) setCur(i);
    setFollow(null);
  }, [visible, follow]);

  // TanStack Virtual renders only the rows on screen. Columns follow the panel width and
  // the thumbnail size; tiles stretch to fill the row, as in Lightroom.
  const [width, setWidth] = useState(900);
  useLayoutEffect(() => {
    const el = gridRef.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setWidth(e.contentRect.width));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const size = clampThumb(Number(thumb) || THUMB_DEFAULT);
  const dense = size < 110;
  const gap = dense ? 3 : 6;
  const pad = dense ? 8 : 10;
  const cols = Math.max(1, Math.floor((width - pad * 2 + gap) / (size + gap)));
  const tileW = (width - pad * 2 - gap * (cols - 1)) / cols;
  const rowH = tileW * (2 / 3) + (tileInfo === 'photo' ? 0 : 27) + gap;
  const small = tileW * (window.devicePixelRatio || 1) <= THUMB_EDGE;
  const rows = Math.ceil(visible.length / cols);
  const virt = useVirtualizer({ count: rows, getScrollElement: () => gridRef.current, estimateSize: () => rowH, overscan: 3, paddingStart: pad, paddingEnd: pad });
  useEffect(() => virt.measure(), [rowH, virt]);
  useEffect(() => {
    if (anchor.current) return;
    virt.scrollToIndex(Math.floor(cur / cols), { align: 'auto' });
  }, [cur, cols, virt]);

  // Zooming keeps the Photo under the pointer (or the current one, from the keyboard)
  // where it was: remember its index and height on screen, then scroll it back after
  // the grid re-flows.
  const anchor = useRef<{ index: number; frac: number; y: number } | null>(null);
  const layout = useRef({ cols, rowH, pad, gap, tileW });
  layout.current = { cols, rowH, pad, gap, tileW };
  const resize = (next: number, at?: { x: number; y: number }) => {
    const el = gridRef.current;
    const n = clampThumb(Math.round(next));
    if (!el || n === size) return;
    const { cols: c, rowH: h, pad: p, gap: g, tileW: w } = layout.current;
    if (at) {
      const top = el.scrollTop + at.y - p;
      const row = Math.max(0, Math.floor(top / h));
      const col = Math.max(0, Math.min(c - 1, Math.floor((at.x - p) / (w + g))));
      anchor.current = { index: Math.min(visible.length - 1, row * c + col), frac: top / h - row, y: at.y };
    } else {
      const row = Math.floor(cur / c);
      anchor.current = { index: cur, frac: 0.5, y: p + row * h + h / 2 - el.scrollTop };
    }
    setThumb(String(n));
  };
  useLayoutEffect(() => {
    const el = gridRef.current;
    const a = anchor.current;
    if (!el || !a) return;
    anchor.current = null;
    el.scrollTop = pad + (Math.floor(a.index / cols) + a.frac) * rowH - a.y;
  }, [cols, rowH, pad]);
  // Trackpad pinch: Chromium and Firefox send ctrl+wheel; WebKit (the Mac app) sends
  // gesture events. Both scale the size smoothly.
  const sizeRef = useRef(size);
  sizeRef.current = size;
  const resizeRef = useRef(resize);
  resizeRef.current = resize;
  useEffect(() => {
    const el = gridRef.current;
    if (!el) return;
    const point = (e: { clientX: number; clientY: number }) => {
      const r = el.getBoundingClientRect();
      return { x: e.clientX - r.left, y: e.clientY - r.top };
    };
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      resizeRef.current(sizeRef.current * Math.exp(-e.deltaY * 0.01), point(e));
    };
    let start = 0;
    type Gesture = Event & { scale: number; clientX: number; clientY: number };
    const gestureStart = (e: Event) => {
      e.preventDefault();
      start = sizeRef.current;
    };
    const gestureChange = (e: Event) => {
      e.preventDefault();
      const g = e as Gesture;
      resizeRef.current(start * g.scale, point(g));
    };
    el.addEventListener('wheel', wheel, { passive: false });
    el.addEventListener('gesturestart', gestureStart);
    el.addEventListener('gesturechange', gestureChange);
    return () => {
      el.removeEventListener('wheel', wheel);
      el.removeEventListener('gesturestart', gestureStart);
      el.removeEventListener('gesturechange', gestureChange);
    };
  }, []);
  useHotkeys(['equal', 'shift+equal'], () => resize(size * 1.25), [size, cur, visible]);
  useHotkeys('minus', () => resize(size / 1.25), [size, cur, visible]);

  useHotkeys('right', () => move(1), { preventDefault: true }, [visible]);
  useHotkeys('left', () => move(-1), { preventDefault: true }, [visible]);
  useHotkeys('down', () => move(cols), { preventDefault: true }, [visible, cols]);
  useHotkeys('up', () => move(-cols), { preventDefault: true }, [visible, cols]);
  useHotkeys(
    VERDICT_HOTKEYS,
    (e) => {
      setVerdict(targets, VERDICT_KEYS[e.key.toLowerCase()]);
      // design.md: flagging jumps to the next Photo. A multi-selection stays put.
      if (!sel.size) moveOn();
    },
    [targets, visible, sel],
  );
  // Lightroom: 0-5 set stars (0 clears); pressing the AI's number confirms it. Like flags,
  // rating moves on to the next Photo unless several are selected.
  useHotkeys(
    STAR_KEYS,
    (e) => {
      setStars(targets, Number(e.key));
      if (!sel.size) moveOn();
    },
    [targets, visible, sel],
  );
  useHotkeys(
    'b',
    () => {
      if (!bestPhotos.length) return dispatch({ type: 'toast', text: 'Cull the Shoot first: the AI picks its Best Photos' });
      setFilter((f) => (f === 'best' ? 'all' : 'best'));
      setCur(0);
      setSel(new Set());
    },
    [bestPhotos],
  );
  useHotkeys(['space', 'enter', 'e'], () => current && go({ name: 'loupe', id: current.id }), { preventDefault: true }, [current]);
  useHotkeys('d', () => current && go({ name: 'edit', id: current.id }), [current]);
  useHotkeys('s', () => current?.stackId && toggleStack(current.stackId), [current]);
  useHotkeys('shift+s', () => changeSort(toggleStars(sort)), [sort]);
  useHotkeys('shift+k', () => changeSort(toggleKeepers(sort)), [sort]);
  // N (Lightroom's Survey key) opens Cull mode on the current Photo's moment. Moments cover single
  // frames too, so it works before anything is stacked.
  useHotkeys('n', () => go(current ? { name: 'moments', id: current.id } : { name: 'moments' }), [current]);
  useHotkeys('j', () => {
    const next = TILE_INFO[(TILE_INFO.indexOf(tileInfo) + 1) % TILE_INFO.length];
    setTileInfo(next);
    toast(`Tiles: ${TILE_INFO_LABEL[next]}`, { id: 'tile-info', description: 'J cycles what the grid tiles show' });
  }, [tileInfo]);
  useHotkeys(
    'c',
    () => {
      const ids = sel.size > 1 ? [...sel] : current ? stackOf(current).map((x) => x.id) : [];
      // One side-by-side view (Greg, 2026-11-29): a selection opens Cull's Survey on just those
      // frames, a Stack opens its own moment there.
      if (sel.size > 1) go({ name: 'moments', ids });
      else if (ids.length > 1 && current) go({ name: 'moments', id: current.id });
      else dispatch({ type: 'toast', text: 'Select two or more photos, or a Stack, to compare' });
    },
    [sel, current],
  );
  useHotkeys('a', () => acceptFirst(targets), [targets, takes]);
  useHotkeys('mod+a', () => setSel(new Set(visible.map((p) => p.id))), { preventDefault: true }, [visible]);
  useHotkeys('escape', () => setSel(new Set()), ESC_OUTSIDE_DIALOGS);
  // Lightroom: Delete removes the selection (or the current Photo) from the Library, after asking.
  useHotkeys(['backspace', 'delete'], () => targets.length && askRemove({ photos: targets }), { preventDefault: true }, [targets]);
  // L sets a Look on the Shoot's Picks; say why when it can't.
  // Lightroom's Auto on the selection, or on the whole Shoot before culling starts.
  const autoIds = sel.size > 1 ? [...sel] : all.map((p) => p.id);
  // Through the Apply popover (ui/ApplyEdit.tsx): the selection, or the Shoot with Picks / All but Rejects.
  const runIds = (ids: string[]) => runAuto(ids, (id) => recipeOf(state, id), dispatch);
  const autoAll = () => askAuto(sel.size > 1 ? [...sel] : null, runIds, document.querySelector('[data-testid="auto-all"]'));
  useHotkeys('shift+a', autoAll, [autoIds, state]);
  useHotkeys('g', () => go({ name: 'cull' }));

  // The right-click menu acts on the Photo under it, and on the selection where it says so.
  const menuFor = (p: Photo): TileMenu => {
    const others = [...sel].filter((id) => id !== p.id);
    return {
      others: others.length,
      onAuto: () => {
        const ids = sel.has(p.id) ? [...sel] : [p.id];
        if (ids.length > 1) askAuto(ids, runIds);
        else dispatch(autoAction(ids, (id) => recipeOf(state, id)));
      },
      onApplyToSelection: () => copyEdit(p.id, others),
      onPaste: () => pasteCopied(sel.has(p.id) && sel.size > 1 ? [...sel] : [p.id]),
      onSync: () => pasteSettings(state, dispatch, p.id, others, lastGroups(), 'sync'),
      onCompare: () => go(others.length ? { name: 'moments', ids: [p.id, ...others] } : { name: 'moments', id: p.id }),
      onExport: () => onExport(sel.has(p.id) && sel.size > 1 ? [...sel] : [p.id]),
      selected: sel.has(p.id),
      onRemove: () => askRemove({ photos: sel.has(p.id) ? [...sel] : [p.id] }),
      onRotate: (by) => rotatePhotos(state, dispatch, sel.has(p.id) ? [...sel] : [p.id], by),
      stack: { size: p.stackId ? STACK_BY_ID[p.stackId].photoIds.length : 0, open: !!p.stackId && expanded.has(p.stackId), any: stackCount > 0 },
      onToggleStack: () => p.stackId && toggleStack(p.stackId),
      onAllStacks: setAllStacks,
      shoots: OTHER_SHOOTS.filter((s) => s.id !== SHOOT.id).sort(newestShootFirst),
      onMoveTo: (shootId) => {
        const ids = sel.has(p.id) ? [...sel] : [p.id];
        moveTo(ids, shootId ? { shoot_id: shootId } : { new_shoot_name: partOfDay(ids) });
      },
      // Lightroom has no Split; this is "everything from here on is another outing".
      onSplitHere: inCollection()
        ? null
        : () => {
            const from = capturedOf(p);
            const later = PHOTOS.filter((x) => capturedOf(x) >= from).map((x) => x.id);
            moveTo(later, { new_shoot_name: partOfDay([p.id]) });
          },
    };
  };
  const moveTo = (ids: string[], to: Parameters<typeof movePhotos>[1]) =>
    void movePhotos(ids, to).catch((e) => toast(errorText(e), { id: 'argus' }));
  // "Apply this edit": the whole edit onto the others, as one batch (⇧⌘S asks which groups).
  const copyEdit = (from: string, to: string[]) => pasteSettings(state, dispatch, from, to, ALL_GROUPS, 'copy');
  const pasteCopied = (to: string[]) => pasteClip(state, dispatch, to);
  useSettingsKeys(current?.id ?? null, [...sel]);
  useRotateKeys(current?.id ?? null, [...sel]);
  useHotkeys('mod+shift+a', () => current && copyEdit(current.id, [...sel].filter((id) => id !== current.id)), { preventDefault: true }, [current, sel, state]);
  // ⌘R as Lightroom Classic's Show in Finder; ⇧⌘R is Run it all.
  useHotkeys('mod+r', () => current && LIVE && void revealInFinder({ photo_id: Number(current.id) }).catch(() => {}), { preventDefault: true }, [current]);


  const clickTile = (i: number, p: Photo, e: React.MouseEvent) => {
    if (e.metaKey || e.ctrlKey) {
      setSel((s) => {
        const n = new Set(s.size ? s : current ? [current.id] : []);
        if (n.has(p.id)) n.delete(p.id);
        else n.add(p.id);
        return n;
      });
    } else if (e.shiftKey) {
      const [a, b] = [Math.min(cur, i), Math.max(cur, i)];
      setSel(new Set(visible.slice(a, b + 1).map((x) => x.id)));
      return;
    } else setSel(new Set());
    setCur(i);
  };
  // What the (memoised) tiles call: always this render's state and selection.
  const tileActs = {
    stars: (id: string, n: number) => setStars(sel.has(id) ? [...sel] : [id], n),
    flag: (id: string, v: Verdict) => setVerdict(sel.has(id) ? [...sel] : [id], v),
    click: (p: Photo, e: React.MouseEvent) => clickTile(visible.indexOf(p), p, e),
    toggleStack,
    menuFor,
  };
  const act = useRef(tileActs);
  act.current = tileActs;

  return (
    <>
      <main className="panel main">
        <header className="panel-head toolbar cull-head">
          <ModeSwitch mode="library" current={current?.id} />
          <span className="vsep" />
          <h1 title={SHOOT.name}>{SHOOT.name}</h1>
          <FoundLine />
          {draft.length > 0 && <Button variant="outline" size="sm" data-testid="review-assistant" title="Review the latest assistant edits without changing your selection" onClick={() => reviewEdits(draft)}>Review {draft.length} changed {draft.length === 1 ? 'Photo' : 'Photos'}</Button>}
          {state.importing && <ImportProgress />}
          <span className="grow" />
          <Seg
            quiet
            label="Filter by flag"
            className="filter-seg"
            value={filter}
            onChange={(f) => {
              setFilter(f);
              setCur(0);
              setSel(new Set());
            }}
            items={FILTERS.map((f) => ({
              value: f,
              title: { all: 'All', pick: 'Picks', reject: 'Rejects', unflagged: 'Unflagged', best: 'Best Photos (B)' }[f],
              label: (
                <>
                  {f === 'all' ? 'All' : f === 'pick' ? <Flag size={11} /> : f === 'reject' ? <X size={12} /> : f === 'unflagged' ? <Square size={11} /> : <Award size={11} />}
                  <Tick className="n" value={culled || f === 'all' || f === 'unflagged' ? counts[f] : '–'} />
                </>
              ),
            }))}
          />
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" aria-label="Filter by stars" data-testid="stars-filter" className="stars-trigger">
                <Star size={12} fill={minStars ? 'currentColor' : 'none'} /> {minStars ? `${minStars}${minStars < 5 ? '+' : ''}` : 'Any'}
                {!!minRound && <span className="mono">R{minRound}+</span>}
                {aiFilter !== 'any' && <Sparkles size={11} className="ai-icon" />} <ChevronDown size={11} />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {[5, 4, 3, 2, 1, 0].map((n) => (
                <DropdownMenuItem
                  key={n}
                  onSelect={() => {
                    setMinStars(n);
                    setCur(0);
                    setSel(new Set());
                  }}
                >
                  <span style={{ width: 14 }}>{n === minStars && <Check size={12} />}</span>
                  <span className="grow">{n === 0 ? 'Any rating' : n === 5 ? '★★★★★ only' : `${'★'.repeat(n)} and up`}</span>
                  <span className="n mono faint">{atLeast[n]}</span>
                </DropdownMenuItem>
              ))}
              <div className="menu-sep" />
              <div className="menu-label">Background AI</div>
              {(
                [
                  ['any', 'Any', all.length],
                  ['ready', 'Suggestions ready', all.filter((p) => openTakes(p.id) > 0).length],
                  ['waiting', 'Waiting for AI', all.filter((p) => aiOf(p.id) != null).length],
                ] as const
              ).map(([k, label, n]) => (
                <DropdownMenuItem
                  key={k}
                  data-testid={`ai-filter-${k}`}
                  onSelect={() => {
                    setAiFilter(k);
                    setCur(0);
                    setSel(new Set());
                  }}
                >
                  <span style={{ width: 14 }}>{k === aiFilter && <Check size={12} />}</span>
                  <span className="grow">{label}</span>
                  <span className="n mono faint">{n}</span>
                </DropdownMenuItem>
              ))}
              {rounds.length > 1 && (
                <>
                  <div className="menu-sep" />
                  <div className="menu-label">Cull Round</div>
                  {rounds.map(([r, n]) => (
                    <DropdownMenuItem
                      key={r}
                      data-testid={`round-filter-${r}`}
                      onSelect={() => {
                        setMinRound(r);
                        setCur(0);
                        setSel(new Set());
                      }}
                    >
                      <span style={{ width: 14 }}>{r === minRound && <Check size={12} />}</span>
                      <span className="grow">{r ? `Round ${r} and up` : 'Any Round'}</span>
                      <span className="n mono faint">{n}</span>
                    </DropdownMenuItem>
                  ))}
                </>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
          <SortMenu sort={sort} onChange={changeSort} rank={filter === 'best'} />
          <Tip label="Thumbnail size: pinch, or = and −">
            <div className="thumb-size" data-testid="thumb-size">
              <Grid3x3 size={12} />
              <Slider aria-label="Thumbnail size" min={THUMB_MIN} max={THUMB_MAX} step={1} value={[size]} onValueChange={([v]) => resize(v)} />
              <Grid2x2 size={13} className="wide-only" />
            </div>
          </Tip>
          <Tip label={sel.size > 1 ? 'Lightroom-style Auto on the selected Photos' : 'Lightroom-style Auto on every Photo in the Shoot'} keys="⇧A">
            <Button variant="ghost" onClick={autoAll} disabled={!autoIds.length} data-testid="auto-all">
              <Wand2 size={13} /> <span className="mid-only">{sel.size > 1 ? `Auto ${sel.size}` : 'Auto all'}</span>
            </Button>
          </Tip>
          {!inCollection() && (
          <Tip label={culled ? 'Cull the whole Shoot again: Verdicts, stars, Stacks and Best Photos' : 'Cull the whole Shoot: Verdicts, stars, Stacks and Best Photos'}>
            <Button variant="ghost" onClick={onCull} disabled={!all.length || state.culling} data-testid="ai-cull">
              <Sparkles size={13} className="ai-icon" /> <span className="mid-only">{state.culling ? 'Culling…' : 'AI cull'}</span>
            </Button>
          </Tip>
          )}
          {!inCollection() && <HandToAi picks={picksOf(state).map((p) => p.id)} all={all.map((p) => p.id)} selected={sel.size > 1 ? [...sel] : []} />}
        </header>
        {!culled && !state.culling && all.length > 0 && !inCollection() && <CullHint onCull={onCull} />}
        {culled && !state.culling && counts.pick === 0 && !inCollection() && (
          <NextStep
            shootId={String(SHOOT.id)}
            rejects={counts.reject}
            onKeepers={() => {
              setFilter('all');
              setMinStars(0);
              setMinRound(0);
              setAiFilter('any');
              setExpanded(new Set(Object.keys(cover)));
              changeSort(sortBy('keepers'));
            }}
            best={bestPhotos.map((p) => p.id)}
            onPick={(ids) => setVerdict(ids, 'pick')}
            onReview={() => {
              const first = visible.find((p) => (verdictOf(state, p.id) ?? 'unflagged') === 'unflagged') ?? visible[0];
              if (first) go({ name: 'loupe', id: first.id });
            }}
          />
        )}
        {crops.ready.length > 0 && (
          <CropOfferLine
            crops={crops}
            onAccept={(at) =>
              crops.ready.length > 1
                ? openApply(
                    {
                      kind: 'takes',
                      takes: crops.ready,
                      onHand: true,
                      words: { title: 'Crop like this', note: `Each frame shot around ${crops.hero ?? 'the Photo you cropped'} with your crop.`, foot: 'take the crop, nothing else' },
                      apply: (keep) => acceptCropOffers(crops.ready.filter((s) => keep.includes(s.photoId)), dispatch),
                    },
                    at,
                  )
                : acceptCropOffers(crops.ready, dispatch)
            }
            onShow={() => {
              setAiFilter('ready');
              setCur(0);
            }}
          />
        )}
        {filter === 'best' && (
          <BestPhotos
            photos={visible}
            total={all.length}
            render={(p, i) => (
              <Tile
                key={p.id}
                p={p}
                arrive={arrived?.get(p.id)}
                multi={sel.size > 1}
                v={verdictOf(state, p.id)}
                you={p.id in state.overrides}
                stars={starsOf(state, p.id)}
                takes={openTakes(p.id)}
                ai={aiOf(p.id)}
                eyes={eyesOf(p.id)}
                damaged={damagedOf(p.id)}
                inDrive={inDrive(p.id)}
                best={p.best}
                hero={i === 0}
                onStars={(n) => act.current.stars(p.id, n)}
                selected={sel.has(p.id)}
                current={i === cur}
                stackSize={0}
                expanded={false}
                culling={state.culling}
                onToggleStack={() => {}}
                onClick={(e) => act.current.click(p, e)}
                onSet={(v) => act.current.flag(p.id, v)}
                menu={() => act.current.menuFor(p)}
                small={small}
              />
            )}
          />
        )}
        <div ref={gridRef} className={`scroll grid-v ${state.importing ? 'importing' : ''} ${dense ? 'dense' : ''} tiles-${tileInfo}`} hidden={filter === 'best'}>
          <div style={{ height: virt.getTotalSize(), position: 'relative' }}>
            {virt.getVirtualItems().map((row) => (
              <div
                key={row.key}
                className="grid-row"
                style={{ position: 'absolute', top: 0, left: pad, right: pad, transform: `translateY(${row.start}px)`, gap, gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`, ['--g' as string]: `${gap}px` }}
              >
                {stackRuns(visible.slice(row.index * cols, row.index * cols + cols), stackPos).map((r) => (
                  <Tip key={`band-${r.stackId}`} label="Collapse Stack" keys="S">
                    <button
                      className="stack-band"
                      data-testid="stack-band"
                      aria-label="Collapse Stack"
                      onClick={() => act.current.toggleStack(r.stackId)}
                      style={{ left: r.from * (tileW + gap) - gap / 2, width: (r.to - r.from + 1) * (tileW + gap), top: -gap / 2, height: rowH }}
                    />
                  </Tip>
                ))}
                {visible.slice(row.index * cols, row.index * cols + cols).map((p, j) => {
                  const i = row.index * cols + j;
                  return (
              <Tile
                key={p.id}
                p={p}
                arrive={arrived?.get(p.id)}
                multi={sel.size > 1}
                v={verdictOf(state, p.id)}
                you={p.id in state.overrides}
                stars={starsOf(state, p.id)}
                takes={openTakes(p.id)}
                ai={aiOf(p.id)}
                eyes={eyesOf(p.id)}
                damaged={damagedOf(p.id)}
                inDrive={inDrive(p.id)}
                best={culled ? p.best : undefined}
                round={roundIn(state, p.id).round}
                onStars={(n) => act.current.stars(p.id, n)}
                selected={sel.has(p.id)}
                current={i === cur}
                stackSize={p.stackId && (cover[p.stackId] === p.id || stackPos[p.id]) ? STACK_BY_ID[p.stackId].photoIds.length : 0}
                expanded={!!stackPos[p.id]}
                stackPos={stackPos[p.id]?.n}
                stackFirst={stackPos[p.id]?.first ?? true}
                stackLast={stackPos[p.id]?.last ?? true}
                stackCover={!!p.stackId && cover[p.stackId] === p.id}
                culling={state.culling}
                onToggleStack={() => act.current.toggleStack(p.stackId!)}
                onClick={(e) => act.current.click(p, e)}
                onSet={(v) => act.current.flag(p.id, v)}
                menu={() => act.current.menuFor(p)}
                small={small}
              />
                  );
                })}
              </div>
            ))}
          </div>
          {!visible.length && !state.importing && (
            <GridEmpty
              library={PHOTOS.length > 0}
              shoot={all.length > 0}
              hidden={all.length}
              filter={filter}
              stars={minStars}
              showAll={() => {
                setFilter('all');
                setMinStars(0);
              }}
            />
          )}
        </div>
        {/* Lightroom's grid info line: what the cursor is on, then the keys. */}
        <StatusFoot className="panel-foot cull-foot">
          {sel.size > 1 ? (
            <span style={{ color: 'var(--text)' }}>{sel.size} selected</span>
          ) : current ? (
            <span className="foot-info" data-testid="cull-info">
              <span className="mono" style={{ color: 'var(--text)' }}>{current.file}</span>
              <span className="mono">{current.exif}</span>
              {current.reason && <span>{current.reason}</span>}
            </span>
          ) : null}
          <span className="grow" />
          {culled && <LearnHint l={learn} moved={sort.key === 'keepers' ? keepers.moved : 0} />}
          <span className="foot-keys">
            <span><Kbd quiet>Z</Kbd> Pick</span>
            <span><Kbd quiet>X</Kbd> Reject</span>
            <span><Kbd quiet>U</Kbd> Clear</span>
            <span><Kbd quiet>1-5</Kbd> Stars</span>
            <span><Kbd quiet>C</Kbd> Side by side</span>
            <span><Kbd quiet>N</Kbd> Cull</span>
            <span><Kbd quiet>D</Kbd> Edit</span>
            <span><Kbd quiet>⌘</Kbd><Kbd quiet>Z</Kbd> Undo</span>
          </span>
        </StatusFoot>
      </main>
    </>
  );
}

/** The Shoot's Best Photos, ranked: #1 large, the rest in rank order, each with its reason. */
function BestPhotos({ photos, total, render }: { photos: Photo[]; total: number; render: (p: Photo, i: number) => React.ReactNode }) {
  return (
    <div className="scroll" style={{ flex: 1 }} data-testid="best-photos">
      <div className="best-summary">
        <span>
          {photos.length
            ? `${photos.length} of ${total}, about one in ${Math.max(1, Math.round(total / photos.length))} and never two from one Stack, ranked by ${aiName()}.`
            : 'No Best Photos left: cull the Shoot to have them chosen.'}
        </span>
      </div>
      <div className="best-view">{photos.map(render)}</div>
    </div>
  );
}

/** The views of this Shoot, as icons with their Lightroom keys: Grid, Loupe, Side by side, Edit. */
/** An Import filling this Shoot, in the header: count, size, time left and Cancel. */
function ImportProgress() {
  const { state } = useLibrary();
  const done = state.importDone ?? state.imported;
  const total = state.importTotal ?? Math.max(done, PHOTOS.length);
  const left = eta(state.importEta ?? null);
  const bytes = importingBytes();
  const gb = bytes ? bytes / 1e9 : null;
  const copying = (state.importLabel ?? 'Importing').startsWith('Importing');
  return (
    <div className="head-import" data-testid="import-strip">
      <Download size={12} className="ai-icon" />
      <span className="head-import-label">{copying ? 'Importing' : state.importLabel}</span>
      <span className="mono faint head-import-meta">
        {done} / {total}
        {copying && gb && total > 0 ? ` · ${((gb * done) / total).toFixed(1)} of ${gb.toFixed(1)} GB` : ''}
        {left ? ` · ${left.replace(/^about /, '')} left` : ''}
      </span>
      <span className="head-import-bar" role="progressbar" aria-label="Import" aria-valuenow={total ? Math.round((100 * done) / total) : undefined}>
        <span style={{ width: `${total ? (100 * done) / total : 0}%` }} />
      </span>
      {LIVE && copying && (
        <button className="import-link" onClick={() => void call('cancel_import').then(() => toast('Import stopped: the photos already in stay', { id: 'argus' }))} data-testid="import-cancel-running">
          Cancel
        </button>
      )}
    </div>
  );
}

/** The footer's quiet note on learning as you cull: how far the person's flags have got, then
 * how many AI stars the last refresh changed. */
/** Before the Shoot's first AI cull: what it will do, once per Mac (ui/Hint.tsx). */
function CullHint({ onCull }: { onCull: () => void }) {
  const [shown, close] = useHint('grid-ai-cull');
  if (!shown) return null;
  return (
    <Hint
      icon={<Sparkles size={13} />}
      onClose={close}
      testId="cull-hint"
      actions={
        <>
          <Button variant="ghost" size="sm" onClick={onCull} data-testid="cull-hint-run">
            Run AI cull
          </Button>
          <Button variant="ghost" size="sm" onClick={openAiGuide} data-testid="cull-hint-guide">
            How the AI helps
          </Button>
        </>
      }
    >
      <b>AI cull</b> Rejects blurry, shaky and eyes-closed frames, stars the rest and stacks bursts. <span className="faint">It never Picks: you do.</span>
    </Hint>
  );
}

/** After a cull, which never Picks (it only sets aside broken frames), the next step in one line:
 * Cull moment by moment, with Pick the Best Photos (one Undo step), Keepers first and the Loupe under More. It goes away with
 * the first Pick, or with ✕ for this Shoot (Greg, 2026-10-22). */
function NextStep({ shootId, rejects, onKeepers, best, onPick, onReview }: { shootId: string; rejects: number; onKeepers: () => void; best: string[]; onPick: (ids: string[]) => void; onReview: () => void }) {
  const key = `argus-next-step-closed-${shootId}`;
  const [closed, setClosed] = useState(() => {
    try {
      return localStorage.getItem(key) === '1';
    } catch {
      return false;
    }
  });
  if (closed) return null;
  const close = () => {
    setClosed(true);
    try {
      localStorage.setItem(key, '1');
    } catch {
      /* fine: it comes back next time */
    }
  };
  return (
    <div className="ai-bar next-step" data-testid="next-step">
      <span>
        <b>AI cull done.</b> {rejects ? `${rejects} broken frame${rejects === 1 ? '' : 's'} set aside. ` : 'No broken frames. '}
        <span className="faint">Nothing is Picked yet. Dim stars are its guess.</span>
      </span>
      <span className="grow" />
      {/* One next step; the other ways in wait in More (Greg, 2026-12-30: four actions read as a wall). */}
      <Button variant="outline" size="sm" onClick={() => go({ name: 'moments' })} data-testid="next-cull-mode">
        Cull moment by moment <Kbd quiet>⌘2</Kbd>
      </Button>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="ghost" size="sm" data-testid="next-more">
            More <ChevronDown size={12} />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {best.length > 0 && (
            <DropdownMenuItem onSelect={() => onPick(best)} data-testid="next-pick-best">
              <Award size={13} /> Pick Best Photos · {best.length}
            </DropdownMenuItem>
          )}
          <DropdownMenuItem onSelect={onKeepers} data-testid="next-keepers" title="Review all Photos, including every frame in each Stack. Your flags refine the order.">
            <Layers size={13} /> Keepers first
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={onReview} data-testid="next-review">
            <Square size={13} /> Review one by one
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={openAiGuide} data-testid="next-ai-guide">
            <CircleHelp size={13} /> How the AI helps
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <button className="next-close" onClick={close} aria-label="Hide for this Shoot" title="Hide for this Shoot">
        <X size={12} />
      </button>
    </div>
  );
}


/** Crop like this: the hand crop offered to the frames shot around it, in one line under the
 * header (canvas board SL-Crop). Preview opens the Apply popover (one frame is accepted at once);
 * Apply is one Undo and changes only the crop; Not for these
 * dismisses them, so the same crop isn't offered to them again. */
function CropOfferLine({ crops, onAccept, onShow }: { crops: CropOffers; onAccept: (at: Element) => void; onShow: () => void }) {
  const n = crops.ready.length;
  return (
    <div className="ai-bar next-step" data-testid="crop-offers">
      <Sparkles size={12} className="accent-text" />
      <span className="trunc">
        <b>
          Your crop is ready for {n} frame{n === 1 ? '' : 's'} around {crops.hero ?? 'the Photo you cropped'},
        </b>{' '}
        the ones shot within 2 minutes of it. <span className="faint">Nothing changes until you accept.</span>
      </span>
      <span className="grow" />
      <Button variant="ghost" size="sm" onClick={(e) => onAccept(e.currentTarget)} data-testid="crop-offers-accept">
        {n > 1 ? `Preview ${n}` : 'Accept'}
      </Button>
      <Button variant="ghost" size="sm" onClick={onShow} data-testid="crop-offers-show">
        Show them
      </Button>
      <Button variant="ghost" size="sm" onClick={() => dismissCropOffers(crops.ready)} data-testid="crop-offers-dismiss">
        Not for these
      </Button>
    </div>
  );
}

/** "AI stars learn your taste after 5 Picks and 5 Rejects · 2 and 0 so far": how close learning is, and why. */
function learnsAfter(l: Learning): string {
  return `AI stars learn your taste after ${MIN_FLAGS} Picks and ${MIN_FLAGS} Rejects · ${Math.min(l.picks, MIN_FLAGS)} and ${Math.min(l.rejects, MIN_FLAGS)} so far`;
}

function LearnHint({ l, moved = 0 }: { l: Learning; moved?: number }) {
  const fresh = Date.now() - l.at < 8000;
  const text = l.learning
    ? `Learning from ${l.picks} Picks, ${l.rejects} Rejects${l.changed && fresh ? ` · ${l.changed} re-rated` : ''}${moved && fresh ? ` · ${moved} ahead moved up` : ''}`
    : learnsAfter(l);
  return (
    <Tip label={text + '. Your own flags and stars never change.'}>
      <span className="foot-learn" tabIndex={0} aria-label={text} data-testid="learn-hint" data-learning={l.learning}>
        <Sparkles size={11} /> {fresh && l.changed > 0 ? `${l.changed} re-rated` : null}
      </span>
    </Tip>
  );
}
