import { useEffect, useRef, useState } from 'react';
import { useHotkeys } from '@/ui/hotkeys';
import { askRemove } from '../ui/Remove';
import { Award, Flag, Sparkles, X } from 'lucide-react';
import { PHOTOS, PHOTO_BY_ID, SHOOT, stackOf } from '../data/dummy';
import type { Photo, Verdict } from '../domain/types';
import { starsOf, useLibrary, verdictOf } from '../store/library';
import { go, takeBack } from '../router';
import type { Suggestion } from '../domain/types';
import { PhotoView, usePreview } from '../ui/PhotoView';
import { Filmstrip } from '../ui/Filmstrip';
import { STAR_KEYS, Stars } from '../ui/Stars';
import { LIVE, aiName, focusPhoto } from '../data/live';
import { useSuggestionImage, useSuggestions } from '../data/suggestions';
import { Kbd, VERDICT_KEYS, VERDICT_HOTKEYS, VERDICT_LABEL, ESC_OUTSIDE_DIALOGS } from '../ui/kit';
import { BackToGrid, Hints, ViewSwitch } from '../ui/ViewBar';
import { Histogram } from '../ui/Histogram';
import { toggleKeepers, useSort } from '../ui/Sort';
import { useLearnAsYouCull } from '../data/learn';
import { keeperRank, keepersAt, keepersReset, movedUp, useKeepers } from '../data/keepers';
import { Button } from '@/components/ui/button';
import { Tip } from '../ui/kit';
import { sortPhotos } from '../domain/sort';
import { passesFilter, useGridFilter } from '../data/gridFilter';
import { eyeFlagsOf, useEyeFlags, usePhotoFacts, type FaceFacts } from '../data/facts';
import { EyeBadges } from '../ui/EyeBadges';
import { longEdge, useNeed, useZoomPan, useZoomed } from '../ui/zoomPan';
import { ZoomReadout } from '../ui/Navigator';
import { useDetailRender } from '../data/liveEdit';
import { useSettingsKeys } from '../ui/PasteSettings';
import { useRotateKeys } from '../ui/rotate';
import { TagsPanel } from '../ui/TagsPanel';

/** Face boxes (F shows them all; closed eyes always show). Live, from the faces Analyzer's Facts. */
function Faces({ p, all = true, found }: { p: Photo; all?: boolean; found?: FaceFacts[] }) {
  const boxes = found
    ? found.map((f) => ({ left: f.x, top: f.y, w: f.w, h: f.h, closed: !!f.eyes_closed }))
    : p.faces.map((f) => ({ left: f.x - f.r, top: f.y - f.r * 1.5, w: f.r * 2, h: f.r * 3, closed: f.eyesClosed }));
  return (
    <>
      {boxes.filter((f) => all || f.closed).map((f, i) => (
        <div key={i} className={`facebox ${f.closed ? 'closed' : ''}`} style={{ left: `${f.left * 100}%`, top: `${f.top * 100}%`, width: `${f.w * 100}%`, height: `${f.h * 100}%` }}>
          {f.closed && <span className="tag">Eyes closed</span>}
        </div>
      ))}
    </>
  );
}

export function LoupeScreen({ id }: { id: string }) {
  const { state, dispatch } = useLibrary();
  // Face boxes clutter the photo; F shows them all, and a closed eye always shows.
  const [faces, setFaces] = useState(false);
  const [before, setBefore] = useState(false);
  const p = PHOTO_BY_ID[id] ?? PHOTOS[0];
  // The grid's sort order, Stacks kept together.
  const [sort, setSort] = useSort();
  // Learn as you cull here too, so Keepers first re-orders the frames ahead while reviewing.
  useLearnAsYouCull(state, dispatch, true);
  const keepers = useKeepers();
  // The filmstrip and ← → walk only what the grid's filter shows, as Lightroom's filmstrip follows the
  // Library filter. The open Photo stays in even once it no longer passes (just flagged out), until you move on.
  const gf = useGridFilter();
  const shown = PHOTOS.slice(0, state.imported).filter((x) => x.id === p.id || (passesFilter(state, x, gf) && gf.aiOk(x)));
  const sorted = sortPhotos(shown, sort, { stars: (x) => starsOf(state, x).stars, verdict: (x) => verdictOf(state, x), keeper: keeperRank });
  // Best Photos keep their rank order under Capture time, as in the grid.
  if (gf.filter === 'best' && sort.key === 'capture') sorted.sort((a, b) => (a.best ?? 1e9) - (b.best ?? 1e9));
  const order = sorted.map((x) => x.id);
  useEffect(() => keepersAt(p.id, order));
  void keepers.version;
  const keepersOn = sort.key === 'keepers';
  const flipKeepers = () => {
    const next = toggleKeepers(sort);
    if (next.key === 'keepers') keepersReset();
    setSort(next);
  };
  const pos = order.indexOf(p.id);
  // Keepers first re-orders the frames ahead while pos stays put, so the keys below follow the order itself.
  const orderKey = order.join(',');
  const nextKey = order.slice(pos + 1, pos + 4).join(',');
  useEffect(() => focusPhoto(p.id, nextKey ? nextKey.split(',') : []), [p.id, nextKey]);
  // Lightroom's zoom: pinch, tap Space, click, Space-drag, ⌘+ / ⌘−; it stays on for the next photo.
  const zp = useZoomPan({ photoKey: p.id, natural: longEdge(p) });
  const zoomed = useZoomed(zp.z);
  const need = useNeed(zp.z);
  const detail = useDetailRender(p.id, null, need, 1536, longEdge(p), LIVE && !before);
  const v = verdictOf(state, p.id);
  const ai = state.aiVerdicts[p.id];
  // Only a real AI Verdict (one a cull wrote) is the AI's suggestion; unflagged is no opinion.
  const hasAi = ai === 'pick' || ai === 'reject';
  const stack = stackOf(p);
  const stackIds = stack.length > 1 ? stack.map((s) => s.id) : [];
  const rating = starsOf(state, p.id);
  const aiStars = state.aiStars[p.id];
  const culled = Object.keys(state.aiVerdicts).length > 0;
  const thumb = usePreview(p, 'thumb');
  // What the specialist models saw (live), or the dummy Photo's stand-in.
  const facts = usePhotoFacts(LIVE ? p.id : null, LIVE);
  const demoEyes = useEyeFlags();
  const eyes = LIVE ? eyeFlagsOf(facts) : demoEyes(p.id);
  // Moves from the Photo the address shows, not this render's: a second ← before React has
  // re-rendered the last move would otherwise go back to the same frame.
  const orderRef = useRef(order);
  orderRef.current = order;
  const move = (d: number) => {
    const ids = orderRef.current;
    const m = /#\/loupe\/([^/?]+)/.exec(location.hash);
    const from = m ? ids.indexOf(decodeURIComponent(m[1])) : -1;
    const n = ids[(from >= 0 ? from : pos) + d];
    if (n) go({ name: 'loupe', id: n });
  };
  // Greg's pick: setting a Verdict in the loupe moves on to the next photo.
  // It moves after a beat, so the flag shows first. A second key within that beat goes to the
  // next Photo (fast typing flags one Photo per key), and leaving the Loupe or opening another
  // Photo meanwhile cancels the move, so Esc right after P stays on the grid.
  const here = useRef(p.id);
  here.current = p.id;
  const advance = useRef<{ from: string; to: string; timer: number } | null>(null);
  useEffect(() => () => clearTimeout(advance.current?.timer), []);
  const thenMove = (act: (id: string) => void) => {
    const pending = advance.current?.from === here.current ? advance.current : null;
    if (advance.current) clearTimeout(advance.current.timer);
    advance.current = null;
    const at = pending?.to ?? here.current;
    // Esc has left the Loupe (here is '') but the grid hasn't taken over yet: a key in that
    // gap once flagged "Photo 0" and failed to save (2026-11-30 key-mash fuzz).
    if (!at) return;
    act(at);
    if (at !== here.current) {
      here.current = at;
      go({ name: 'loupe', id: at });
    }
    const to = order[order.indexOf(at) + 1];
    if (!to) return;
    const timer = window.setTimeout(() => {
      advance.current = null;
      if (here.current === at) go({ name: 'loupe', id: to });
    }, 160);
    advance.current = { from: at, to, timer };
  };
  const set = (x: Verdict) => thenMove((id) => dispatch({ type: 'verdict/set', id, verdict: x, by: 'you' }));
  const rate = (n: number) => thenMove((id) => dispatch({ type: 'stars/set', id, stars: n, by: 'you' }));
  const compare = () => stackIds.length && go({ name: 'moments', id: p.id });

  // Delete removes this Photo from the Library (after asking) and shows the next one.
  useHotkeys(
    ['backspace', 'delete'],
    () => {
      const next = order[pos + 1] ?? order[pos - 1];
      askRemove({ photos: [p.id], after: () => go(next ? { name: 'loupe', id: next } : { name: 'cull' }) });
    },
    { preventDefault: true },
    [p.id, pos, orderKey],
  );
  useHotkeys('right', () => move(1), [pos, orderKey]);
  useHotkeys('left', () => move(-1), [pos, orderKey]);
  // Cancel a pending move first: on a busy machine the grid can take longer than the beat to
  // draw, and the move would then pull the person back into the Loupe after Esc.
  useHotkeys(
    'escape',
    () => {
      if (advance.current) clearTimeout(advance.current.timer);
      advance.current = null;
      here.current = '';
      go(takeBack() ?? { name: 'cull' });
    },
    ESC_OUTSIDE_DIALOGS,
  );
  useHotkeys('g', () => (takeBack(), go({ name: 'cull' })));
  useHotkeys(VERDICT_HOTKEYS, (e) => set(VERDICT_KEYS[e.key.toLowerCase()]), [p.id, pos, orderKey]);
  useHotkeys(STAR_KEYS, (e) => rate(Number(e.key)), [p.id, pos, orderKey]);
  useHotkeys('f', () => setFaces((f) => !f));
  useHotkeys('backslash', () => setBefore((b) => !b));
  useHotkeys('d', () => go({ name: 'edit', id: p.id }), [p.id]);
  useHotkeys('shift+k', flipKeepers, [sort]);
  useSettingsKeys(p.id, []);
  useRotateKeys(p.id, []);
  useHotkeys('c', compare, [stackIds.join(',')]);

  return (
    <div className="panel main view" style={{ flexDirection: 'column', borderRadius: 0, border: 'none', background: 'var(--bg)' }}>
      <header className="panel-head view-head">
        <BackToGrid />
        <span className="mono view-file">{p.file}</span>
        <span className="mono faint view-meta">
          {pos + 1} of {order.length} ·
        </span>
        <span className="mono faint view-meta trunc">{p.exif}</span>
        <span className="grow" />
        <Tip label={keepersOn ? 'Keepers first: the frames ahead re-order as you flag. Back to capture time' : 'Keepers first: review the likeliest keepers next'} keys="⇧K">
          <Button variant="ghost" size="sm" className={keepersOn ? 'on' : ''} onClick={flipKeepers} data-testid="keepers-first" aria-pressed={keepersOn}>
            <Sparkles size={12} className={keepersOn ? 'accent-text' : undefined} /> Keepers first
          </Button>
        </Tip>
        <ViewSwitch view="loupe" id={p.id} compareIds={stackIds} />
      </header>
      <div style={{ flex: 1, display: 'flex', minHeight: 0 }}>
        <div style={{ flex: 1, display: 'flex', flexDirection: 'column', minWidth: 0 }}>
          <div className="stage" data-testid="loupe" {...zp.stageProps}>
            <div className="stage-fit">
              <PhotoView photo={p} size="full" recipe={state.recipes[p.id]} look={state.look} original={before} rendered={detail.url} edits>
                <Faces p={p} all={faces} found={LIVE ? (facts?.faces ?? []) : undefined} />
                {before && <span className="look-label">Before</span>}
              </PhotoView>
            </div>
            <ZoomReadout z={zp.z} loading={detail.loading} />
          </div>
          <div className="loupe-bar" data-testid="loupe-strip">
            <FlagSeg v={v} onSet={set} />
            <span className="row" style={{ gap: 6 }}>
              <Stars n={rating.stars} you={rating.you} onSet={(n) => dispatch({ type: 'stars/set', id: p.id, stars: n, by: 'you' })} size={12} />
              {!rating.you && aiStars ? <span className="faint">AI {aiStars}, press {aiStars} to confirm</span> : null}
            </span>
            {culled && p.best != null && (
              <span className="v-chip best">
                <Award size={11} /> Best #{p.best}
              </span>
            )}
            <EyeBadges flags={eyes} inline />
            <span className="grow" />
            <Hints
              items={[
                ['Space', zoomed ? 'Fit' : '100%'],
                ['← →', 'Move'],
                ['\\', before ? 'After' : 'Before'],
                ...(stackIds.length ? ([['C', 'Compare']] as [string, string][]) : []),
              ]}
            />
          </div>
        </div>
        <aside className="side info-side" aria-label="Info">
            <div className="scroll info-scroll">
              <section style={{ padding: '10px 12px 8px' }}>
                <Histogram src={thumb} exif={p.exif} />
              </section>
              {(hasAi || p.reason) && (
                <section>
                  <div className="row side-title">
                    <h2>{hasAi ? 'AI read' : 'Read'}</h2>
                    <span className="grow" />
                    {hasAi && <span className="faint mono">{aiName()}</span>}
                  </div>
                  <p className="ai-read">
                    {hasAi && v === ai ? `${VERDICT_LABEL[ai]}. ` : ''}
                    {p.reason ? `${p.reason}. ` : ''}
                    {p.stackId ? ((p.stackRank ?? 0) === 0 ? `Best frame in a Stack of ${stack.length}.` : `${ordinal((p.stackRank ?? 0) + 1)} best of ${stack.length} in its Stack.`) : ''}
                    {v && hasAi && v !== ai && (!LIVE || p.reason) ? ` ${aiName()} said ${VERDICT_LABEL[ai]}; your choice wins and is logged as an Override.` : ''}
                  </p>
                  {/* The engine doesn't score focus, eyes or exposure yet, so real Photos have no Signals. */}
                  {!LIVE && <SignalBars p={p} />}
                </section>
              )}
              {facts?.summary && (
                <section>
                  <div className="row side-title">
                    <h2>Seen</h2>
                    <span className="grow" />
                    <span className="faint mono">on-device models</span>
                  </div>
                  <p className="ai-read" data-testid="facts-summary">
                    {facts.summary.charAt(0).toUpperCase() + facts.summary.slice(1)}.
                  </p>
                </section>
              )}
              {stackIds.length > 0 && (
                <section>
                  <div className="row side-title">
                    <h2>Stack of {stack.length}</h2>
                    <span className="grow" />
                    <span className="faint mono">
                      {stack.findIndex((s) => s.id === p.id) + 1} of {stack.length}
                    </span>
                  </div>
                  <div className="side-thumbs">
                    {stack.map((s) => (
                      <button key={s.id} className={s.id === p.id ? 'on' : ''} onClick={() => go({ name: 'loupe', id: s.id })} aria-label={s.file}>
                        <PhotoView photo={s} size="tile" recipe={state.recipes[s.id]} look={state.look} edits style={{ width: '100%', height: '100%', borderRadius: 0 }} />
                      </button>
                    ))}
                  </div>
                </section>
              )}
              <TagsPanel photoId={p.id} faces={LIVE ? (facts?.faces.length ?? 0) : p.faces.length} />
              <Takes p={p} />
              <section style={{ borderBottom: 'none' }}>
                <h2>Metadata</h2>
                <Metadata p={p} pos={pos} total={order.length} stack={stack.length} />
              </section>
            </div>
        </aside>
      </div>
      <Filmstrip order={order} pos={pos} stackIds={stackIds} upNext={keepersOn} moved={keepersOn ? movedUp() : undefined} open={(id) => go({ name: 'loupe', id })} />
    </div>
  );
}

/** Lightroom's flag row: Pick, Clear, Reject, with their keys. */
function FlagSeg({ v, onSet }: { v: Verdict | null; onSet: (v: Verdict) => void }) {
  return (
    <span className="flag-seg" role="group" aria-label="Flag">
      <button className={v === 'pick' ? 'on pick' : 'pick'} aria-pressed={v === 'pick'} onClick={() => onSet('pick')}>
        <Flag size={11} strokeWidth={2} fill={v === 'pick' ? 'currentColor' : 'none'} /> Pick <Kbd>Z</Kbd>
      </button>
      <button className={!v || v === 'unflagged' ? 'on' : ''} aria-pressed={!v || v === 'unflagged'} onClick={() => onSet('unflagged')}>
        Clear <Kbd>U</Kbd>
      </button>
      <button className={v === 'reject' ? 'on reject' : 'reject'} aria-pressed={v === 'reject'} onClick={() => onSet('reject')}>
        <X size={11} strokeWidth={2.4} /> Reject <Kbd>X</Kbd>
      </button>
    </span>
  );
}

/** The AI's Signals as small bars (dummy Photos only; the engine doesn't score them yet). */
function SignalBars({ p }: { p: Photo }) {
  const s = p.signals;
  const [open, of] = s.eyesOpen;
  const rows: [string, number, string, boolean][] = [
    ['Focus', s.focus, s.focus.toFixed(2), s.focus < 0.6],
    ['Eyes open', of ? open / of : 1, of ? `${open} of ${of}` : 'No faces', open < of],
    ['Exposure', 1 - Math.min(1, Math.abs(s.exposure) / 2), `${s.exposure > 0 ? '+' : s.exposure < 0 ? '−' : ''}${Math.abs(s.exposure).toFixed(1)}`, Math.abs(s.exposure) > 1],
  ];
  return (
    <div className="signal-bars">
      {rows.map(([label, f, value, bad]) => (
        <div key={label} className="signal-bar">
          <span className="muted">{label}</span>
          <span className="track">
            <i style={{ width: `${Math.round(f * 100)}%`, background: bad ? 'var(--reject)' : undefined }} />
          </span>
          <span className="mono" style={{ color: bad ? 'var(--reject)' : undefined }}>
            {value}
          </span>
        </div>
      ))}
      <div className="signal-bar">
        <span className="muted">Expression</span>
        <span />
        <span className="mono">{s.expression}</span>
      </div>
    </div>
  );
}

/** The Photo's Suggestions, small: a click opens Edit with them. */
function Takes({ p }: { p: Photo }) {
  const { list } = useSuggestions(p.id);
  const open = list.filter((s) => s.status === 'open');
  if (!open.length) return null;
  return (
    <section>
      <div className="row side-title">
        <h2>Suggestions</h2>
        <span className="grow" />
        <span className="v-chip accent">{open.length} ready</span>
      </div>
      <div className="side-thumbs takes">
        {open.slice(0, 3).map((s) => (
          <TakeThumb key={s.id} p={p} s={s} />
        ))}
      </div>
    </section>
  );
}

function TakeThumb({ p, s }: { p: Photo; s: Suggestion }) {
  const { state } = useLibrary();
  const url = useSuggestionImage(s, 240);
  return (
    <button onClick={() => go({ name: 'edit', id: p.id })} title={`${s.title}: ${s.why}`} aria-label={s.title}>
      <PhotoView photo={p} recipe={s.recipe} look={state.look} rendered={url} style={{ width: '100%', height: '100%', borderRadius: 0 }} />
    </button>
  );
}

/** Lightroom's Metadata panel, trimmed to what a cull needs. */
function Metadata({ p, pos, total, stack }: { p: Photo; pos: number; total: number; stack: number }) {
  const [shutter, aperture, iso, focal] = p.exif.split(' · ');
  return (
    <div className="signals meta">
      <span className="muted">File</span>
      <span className="mono">{p.file}</span>
      <span className="muted">Shoot</span>
      <span>{SHOOT.name}</span>
      <span className="muted">Position</span>
      <span className="mono">{pos + 1} of {total}</span>
      {stack > 1 && (
        <>
          <span className="muted">Stack rank</span>
          <span className="mono">{(p.stackRank ?? 0) + 1} of {stack}</span>
        </>
      )}
      {LIVE && p.meta ? (
        <>
          {p.meta.camera && (
            <>
              <span className="muted">Camera</span>
              <span className="mono" title={p.meta.camera}>{p.meta.camera}</span>
            </>
          )}
          {p.meta.lens && (
            <>
              <span className="muted">Lens</span>
              <span className="mono" title={p.meta.lens}>{p.meta.lens}</span>
            </>
          )}
          {p.meta.exposure && (
            <>
              <span className="muted">Shutter · f</span>
              <span className="mono">{p.meta.exposure.replace(' · ', '  ')}</span>
            </>
          )}
          {p.meta.isoFocal && (
            <>
              <span className="muted">ISO · Focal</span>
              <span className="mono">{p.meta.isoFocal}</span>
            </>
          )}
          <span className="muted">Captured</span>
          <span className="mono">{p.meta.captured}</span>
          <span className="muted">Size</span>
          <span className="mono">{p.meta.size}</span>
        </>
      ) : (
        <>
          <span className="muted">Shutter · f</span>
          <span className="mono">{[shutter, aperture].filter(Boolean).join('  ')}</span>
          <span className="muted">ISO · Focal</span>
          <span className="mono">{[iso?.replace('ISO ', ''), focal].filter(Boolean).join(' · ')}</span>
        </>
      )}
    </div>
  );
}

/** 1st, 2nd, 3rd, 11th, 22nd: the AI's rank in a Stack, kept apart from "28 of 40", the frame's place in it. */
function ordinal(n: number): string {
  const t = n % 100;
  const end = t >= 11 && t <= 13 ? 'th' : (['th', 'st', 'nd', 'rd'][n % 10] ?? 'th');
  return `${n}${end}`;
}
