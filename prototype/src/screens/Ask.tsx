// What the AI app asks the person, answered here and not in its chat (Greg, 2026-12-30, "Build
// as drawn"; canvas "2. Choose a style", "3. One tap for full size", "4. Check the first
// three"). Several edits of the same Photos: choose one with a letter and Return. One edit:
// check the finished Photos and say what needs a fix. The app waits for the answer and carries
// on by itself (engine/src/tools/briefs.rs).

import { useEffect, useState, type ReactNode } from 'react';
import { Check, ScanEye, Sparkles } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { toastFailure } from '@/lib/utils';
import { useHotkeys } from '@/ui/hotkeys';
import { answerAsk, demoPicture, useAiWork, useAskPicture, type AiWork, type Answer, type Ask, type AskPhoto, type Finding, type Offer } from '../data/aiWork';
import { libraryUrl } from '../data/backend';
import { emptyRecipe } from '../domain/render';
import { go } from '../router';
import { EmptyState } from '../ui/Empty';
import { ESC_OUTSIDE_DIALOGS, Kbd } from '../ui/kit';
import { PhotoView } from '../ui/PhotoView';
import { StatusFoot } from '../ui/StatusBar';
import { HeadLead, Hints } from '../ui/ViewBar';

const LETTERS = ['A', 'B', 'C', 'D'];
const WORDS = ['', 'one', 'two', 'three', 'four', 'five', 'six'];
const BOARD_EDGE = 1200;
const FULL_EDGE = 2560;
const lines = (note: string) => note.split('\n').map((l) => l.trim()).filter(Boolean);
const stem = (file: string) => file.replace(/\.[^.]+$/, '');
const many = (n: number) => `${n} ${n === 1 ? 'Photo' : 'Photos'}`;

export function AskScreen() {
  const work = useAiWork();
  const ask = work?.ask;
  useHotkeys(['escape', 'g'], () => go({ name: 'cull' }), { ...ESC_OUTSIDE_DIALOGS, enabled: !ask });
  if (!work || !ask)
    return (
      <EmptyState art="tray" testId="ask-none" title="Nothing to answer">
        Styles and finished photos from your AI show up here.
        <Button size="sm" onClick={() => go({ name: 'cull' })}>
          Back to Library
        </Button>
      </EmptyState>
    );
  return ask.offers.length > 1 ? <Choose key={ask.id} work={work} ask={ask} /> : <CheckFinished key={ask.id} work={work} ask={ask} />;
}

/** One Photo in one of the edits on offer; `before` shows it unedited in the same frame. */
function Picture({ ask, offer, photo, before, full }: { ask: Ask; offer: Offer; photo: AskPhoto; before: boolean; full?: boolean }) {
  const small = useAskPicture(ask.id, offer.name, photo.id, BOARD_EDGE);
  const large = useAskPicture(ask.id, offer.name, photo.id, full ? FULL_EDGE : BOARD_EDGE);
  const was = useAskPicture(ask.id, 'original', photo.id, BOARD_EDGE);
  const alt = `${stem(photo.file)}, ${before ? 'before' : offer.name}`;
  const ratio = `${photo.width} / ${photo.height}`;
  const demo = demoPicture(photo.id, offer.name);
  if (demo) {
    const recipe = { ...emptyRecipe(), global: demo.global };
    return <span className="ask-photo" style={{ aspectRatio: ratio }}><PhotoView photo={demo.photo} size="full" recipe={recipe} original={before} /></span>;
  }
  const url = before ? was : large ?? small;
  // Until the engine has drawn it, the Photo as imported, dimmed.
  return url ? <img className="ask-photo" src={url} alt={alt} draggable={false} /> : <img className="ask-photo drawing" src={libraryUrl(photo.preview)} alt={`${alt}, being drawn`} style={{ aspectRatio: ratio }} draggable={false} />;
}

/** `\` held, or the pointer held on the button, shows the Photos before. */
function useBefore() {
  const [before, setBefore] = useState(false);
  useHotkeys('backslash', (e) => setBefore(e.type === 'keydown'), { keydown: true, keyup: true });
  const button = (
    <Button variant="ghost" onPointerDown={() => setBefore(true)} onPointerUp={() => setBefore(false)} onPointerLeave={() => setBefore(false)}>
      Before <Kbd quiet>\</Kbd>
    </Button>
  );
  return { before, button };
}

function useAnswer(ask: Ask) {
  const [busy, setBusy] = useState(false);
  const send = async (a: Partial<Answer>, said: string) => {
    if (busy) return;
    setBusy(true);
    try {
      await answerAsk(ask.id, { choice: null, note: '', fixes: {}, ...a });
      go({ name: 'cull' });
      toast(said, { id: 'argus', description: `${ask.app} carries on by itself.` });
    } catch (e) {
      toastFailure('Couldn’t send your answer')(e);
      setBusy(false);
    }
  };
  return { busy, send };
}

function Head({ title, sub }: { title: string; sub: ReactNode }) {
  return (
    <header className="panel-head view-head">
      <HeadLead>
        <Button variant="ghost" onClick={() => go({ name: 'cull' })} data-testid="ask-back">
          Library <Kbd quiet>esc</Kbd>
        </Button>
      </HeadLead>
      <h1>{title}</h1>
      <span className="faint trunc">{sub}</span>
    </header>
  );
}

function Said({ ask }: { ask: Ask }) {
  if (!ask.note) return null;
  return (
    <p className="ask-said">
      <Sparkles size={12} className="ai-icon" /> {ask.app}: {ask.note}
    </p>
  );
}

function Keys({ items }: { items: [string, string][] }) {
  return (
    <StatusFoot className="view-foot">
      <span className="grow" />
      <Hints items={items} />
    </StatusFoot>
  );
}

function Choose({ work, ask }: { work: AiWork; ask: Ask }) {
  const { offers } = ask;
  const [on, setOn] = useState(() => Math.max(0, offers.findIndex((o) => o.name === ask.suggested)));
  const [full, setFull] = useState<number | null>(null);
  const [note, setNote] = useState('');
  const { before, button } = useBefore();
  const { busy, send } = useAnswer(ask);
  const total = work.progress?.total ?? 0;
  const letter = LETTERS[on];
  const use = () => void send({ choice: offers[on].name, note }, `${offers[on].name} it is`);
  const photos = work.photos;

  useHotkeys(LETTERS.slice(0, offers.length).map((l) => l.toLowerCase()), (e) => setOn(LETTERS.indexOf(e.key.toUpperCase())));
  useHotkeys(['left', 'right'], (e) => {
    const step = e.key === 'ArrowLeft' ? -1 : 1;
    if (full == null) setOn((n) => (n + step + offers.length) % offers.length);
    else setFull((n) => ((n ?? 0) + step + photos.length) % photos.length);
  }, { preventDefault: true });
  useHotkeys('space', () => setFull((n) => (n == null ? 0 : null)), { preventDefault: true });
  useHotkeys('enter', use, { ignoreEventWhen: (e) => !!(e.target as HTMLElement).closest('button:not([data-ask-photo])') });
  useHotkeys('escape', () => (full == null ? go({ name: 'cull' }) : setFull(null)), ESC_OUTSIDE_DIALOGS);

  const go_ = (
    <Button variant="default" onClick={use} disabled={busy} data-testid="ask-use">
      Use {letter}
      {total > 0 ? ` for all ${total}` : ''} <Kbd>↵</Kbd>
    </Button>
  );
  return (
    <div className="panel main view ask" data-testid="ask-choose">
      <Head title="Choose a style" sub={total ? `${many(total)} in ${work.shoot}, shown on ${WORDS[photos.length] ?? photos.length} of them` : work.shoot} />
      <Said ask={ask} />
      {full == null ? (
        <>
          <div className="ask-board" style={{ gridTemplateColumns: `repeat(${offers.length}, minmax(0, 1fr))` }}>
            {offers.map((o, i) => (
              <Style key={o.name} ask={ask} offer={o} letter={LETTERS[i]} photos={photos} on={i === on} before={before} pick={() => setOn(i)} see={(n) => (setOn(i), setFull(n))} />
            ))}
          </div>
          <footer className="ask-foot">
            <input
              className="field"
              aria-label={`Note to ${ask.app}`}
              placeholder={`Add a note, like “${letter}, but keep the faces brighter”`}
              value={note}
              onChange={(e) => setNote(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') use();
                if (e.key === 'Escape') {
                  e.stopPropagation();
                  e.currentTarget.blur();
                }
              }}
              data-testid="ask-note"
            />
            <span className="grow" />
            <Button variant="ghost" disabled={busy} onClick={() => void send({ note }, 'Asked for three more')} data-testid="ask-none-of-these">
              None of these, try three more
            </Button>
            {go_}
          </footer>
        </>
      ) : (
        <>
          <div className="ask-full">
            <Picture key={photos[full].id} ask={ask} offer={offers[on]} photo={photos[full]} before={before} full />
          </div>
          <footer className="ask-foot">
            <Strip ask={ask} offer={offers[on]} photos={photos} at={full} pick={setFull} />
            <span className="ask-styles" role="group" aria-label="Style">
              {offers.map((o, i) => (
                <Button key={o.name} variant="ghost" aria-pressed={i === on} className={i === on ? 'on' : ''} title={o.name} onClick={() => setOn(i)}>
                  <span className="mono faint">{LETTERS[i]}</span> <span className="ask-style-name">{o.name}</span>
                </Button>
              ))}
            </span>
            <span className="grow" />
            {button}
            <Button variant="ghost" onClick={() => setFull(null)}>
              Side by side <Kbd quiet>esc</Kbd>
            </Button>
            {go_}
          </footer>
        </>
      )}
      <Keys items={[[LETTERS.slice(0, offers.length).join(' '), 'Choose'], ['Space', full == null ? 'Full size' : 'Side by side'], ['\\', 'Before'], ['↵', 'Use it']]} />
    </div>
  );
}

function Style({ ask, offer, letter, photos, on, before, pick, see }: { ask: Ask; offer: Offer; letter: string; photos: AskPhoto[]; on: boolean; before: boolean; pick: () => void; see: (n: number) => void }) {
  const [idea, ...does] = lines(offer.note);
  // A landscape frame leads, across the column; the rest sit in two columns under it.
  const lead = Math.max(0, photos.findIndex((p) => p.width > p.height));
  const rest = photos.map((_, n) => n).filter((n) => n !== lead);
  const columns = [0, 1].map((side) => rest.filter((_, i) => i % 2 === side));
  const [left, right] = columns.map((ns) => ns.reduce((sum, n) => sum + photos[n].height / photos[n].width, 0));
  // What the edit does fills the gap beside a portrait, or runs under two frames of a height.
  const beside = left - right > 0.4;
  const tile = (n: number) => (
    <button key={photos[n].id} data-ask-photo className="ask-tile" onClick={() => see(n)} aria-label={`See ${stem(photos[n].file)} in ${offer.name} full size`}>
      <Picture ask={ask} offer={offer} photo={photos[n]} before={before} />
    </button>
  );
  const notes = does.length > 0 && (
    <ul className="ask-does">
      {does.map((d) => (
        <li key={d}>{d}</li>
      ))}
    </ul>
  );
  return (
    <section className={`ask-style ${on ? 'on' : ''}`} aria-label={offer.name}>
      <button className="ask-pick" onClick={pick} aria-pressed={on} data-testid={`ask-style-${letter}`}>
        <span className="mono ask-letter">{letter}</span>
        <span className="ask-idea">
          <b>{offer.name}</b>
          <span title={idea}>{idea}</span>
        </span>
        {ask.suggested === offer.name && (
          <span className="ask-suggested">
            <Sparkles size={12} className="ai-icon" /> {ask.app} suggests this
          </span>
        )}
      </button>
      {tile(lead)}
      <div className="ask-rest">
        <div>{columns[0].map(tile)}</div>
        <div>
          {columns[1].map(tile)}
          {beside && notes}
        </div>
      </div>
      {!beside && notes}
    </section>
  );
}

function Strip({ ask, offer, photos, at, pick }: { ask: Ask; offer: Offer; photos: AskPhoto[]; at: number; pick: (n: number) => void }) {
  return (
    <span className="ask-strip" role="group" aria-label="Photo">
      {photos.map((p, n) => (
        <button key={p.id} aria-pressed={n === at} aria-label={stem(p.file)} className={n === at ? 'on' : ''} onClick={() => pick(n)}>
          <Picture ask={ask} offer={offer} photo={p} before={false} />
        </button>
      ))}
    </span>
  );
}

const FOUND: Record<string, string> = {
  seam: 'a mask edge',
  halo: 'a halo',
  cut_out: 'people who look cut out',
  lost_texture: 'soft skin',
  lifted_noise: 'some noise',
  clipped: 'blown highlights',
  crushed: 'black shadows',
};

/** What the close look at 100% said, in a sentence. */
export function checkedLine(findings: Finding[] | null): string {
  if (!findings) return 'Not checked at 100% yet';
  const what = [...new Set(findings.map((f) => FOUND[f.kind] ?? 'something'))];
  if (!what.length) return 'Checked at 100%: no halos, mask edges or lost skin detail';
  const list = what.length > 1 ? `${what.slice(0, -1).join(', ')} and ${what[what.length - 1]}` : what[0];
  return `Checked at 100%: look for ${list}`;
}

function CheckFinished({ work, ask }: { work: AiWork; ask: Ask }) {
  const offer = ask.offers[0];
  const [fixes, setFixes] = useState<Record<string, string>>({});
  const [note, setNote] = useState('');
  const [full, setFull] = useState<number | null>(null);
  const [focus, setFocus] = useState(0);
  const { before, button } = useBefore();
  const { busy, send } = useAnswer(ask);
  const photos = work.photos;
  const left = Math.max(0, (work.progress?.total ?? 0) - photos.length);
  const n = Object.keys(fixes).length;
  const finish = left ? `finish the other ${left}` : '';
  const label = n ? `Fix ${n}${finish ? `, then ${finish}` : ''}` : finish ? finish[0].toUpperCase() + finish.slice(1) : 'Looks good';
  const done = () => void send({ choice: offer.name, note, fixes }, n ? `${ask.app} will fix ${many(n)}` : 'Looks good');

  useHotkeys(['left', 'right'], (e) => {
    const step = e.key === 'ArrowLeft' ? -1 : 1;
    const to = ((full ?? focus) + step + photos.length) % photos.length;
    setFocus(to);
    if (full != null) setFull(to);
  }, { preventDefault: true }, [full, focus]);
  useHotkeys('space', () => setFull((f) => (f == null ? focus : null)), { preventDefault: true });
  useHotkeys('enter', done, { ignoreEventWhen: (e) => !!(e.target as HTMLElement).closest('button:not([data-ask-photo])') });
  useHotkeys('escape', () => (full == null ? go({ name: 'cull' }) : setFull(null)), ESC_OUTSIDE_DIALOGS);
  useEffect(() => {
    if (full != null) setFocus(full);
  }, [full]);

  const fix = (id: number) => setFixes(({ [id]: had, ...others }) => (had == null ? { ...others, [id]: '' } : others));
  const send_ = (
    <Button variant="default" onClick={done} disabled={busy} data-testid="ask-finish">
      {label} <Kbd>↵</Kbd>
    </Button>
  );
  return (
    <div className="panel main view ask" data-testid="ask-check">
      <Head title={left ? `Check the first ${WORDS[photos.length] ?? photos.length}` : `Check ${many(photos.length)}`} sub={left ? `${offer.name}, finished as the other ${left} will be` : offer.name} />
      <Said ask={ask} />
      {full == null ? (
        <div className="ask-checks" style={{ gridTemplateColumns: `repeat(${Math.min(3, photos.length)}, minmax(0, 1fr))` }}>
          {photos.map((p, i) => {
            const shown = offer.photos[p.id];
            const clean = shown?.findings?.length === 0;
            const id = String(p.id);
            return (
              <section key={p.id} aria-label={stem(p.file)} data-testid={`ask-photo-${p.id}`}>
                <button data-ask-photo className={`ask-well ${i === focus ? 'on' : ''}`} onClick={() => setFull(i)} onFocus={() => setFocus(i)} aria-label={`See ${stem(p.file)} full size`}>
                  <Picture ask={ask} offer={offer} photo={p} before={before} />
                </button>
                <div className="ask-name">
                  <span className="mono">{stem(p.file)}</span>
                  <span className="grow" />
                  <Button variant="ghost" aria-pressed={id in fixes} className={id in fixes ? 'on' : ''} onClick={() => fix(p.id)} data-testid={`ask-fix-${p.id}`}>
                    Needs a fix
                  </Button>
                </div>
                {id in fixes && (
                  <input
                    autoFocus
                    className="field"
                    aria-label={`What to fix on ${stem(p.file)}`}
                    placeholder="What should change?"
                    value={fixes[id]}
                    onChange={(e) => setFixes({ ...fixes, [id]: e.target.value })}
                    onKeyDown={(e) => e.key === 'Enter' && done()}
                  />
                )}
                <ul className="ask-does">
                  {lines(shown?.note ?? '').map((d) => (
                    <li key={d}>{d}</li>
                  ))}
                </ul>
                <p className={`ask-checked ${clean ? 'clean' : ''}`}>
                  {clean ? <Check size={13} /> : <ScanEye size={13} />} {checkedLine(shown?.findings ?? null)}
                </p>
              </section>
            );
          })}
        </div>
      ) : (
        <div className="ask-full">
          <Picture key={photos[full].id} ask={ask} offer={offer} photo={photos[full]} before={before} full />
        </div>
      )}
      <footer className="ask-foot">
        {full == null ? (
          <input className="field" aria-label="Note for every Photo" placeholder="Anything to change on every photo?" value={note} onChange={(e) => setNote(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && done()} data-testid="ask-note" />
        ) : (
          <Strip ask={ask} offer={offer} photos={photos} at={full} pick={setFull} />
        )}
        <span className="grow" />
        {button}
        {full != null ? (
          <Button variant="ghost" onClick={() => setFull(null)}>
            All {photos.length} <Kbd quiet>esc</Kbd>
          </Button>
        ) : (
          work.brief &&
          work.brief.kind !== 'custom' && (
            <Button variant="ghost" disabled={busy} onClick={() => void send({ note }, 'Asked for other styles')} data-testid="ask-other-style">
              Choose another style
            </Button>
          )
        )}
        {send_}
      </footer>
      <Keys items={[['← →', 'Photo'], ['Space', full == null ? 'Full size' : 'All'], ['\\', 'Before'], ['↵', 'Finish']]} />
    </div>
  );
}
