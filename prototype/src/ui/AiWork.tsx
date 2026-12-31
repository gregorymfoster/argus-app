// The AI app's job in the Status bar, and its panel (canvas "5. While it works"): how far it
// is, what it just did, and Open, Pause and Undo all. It leads the bar while the app waits for
// the person.

import { Fragment, useEffect, useRef, useState, type ReactNode } from 'react';
import { Flag, MessageCircleQuestion, ScanEye, ShieldAlert, Sparkles, Upload } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { toastFailure } from '@/lib/utils';
import { appId, endBrief, openAiApp, pauseAi, stageOf, undoBrief, useAiWork, type AiWork, type Stage, type Step } from '../data/aiWork';
import { ago } from '../data/updates';
import { go, routeNow } from '../router';
import { etaLeft } from './Progress';

const ICON: Record<Step['kind'], ReactNode> = {
  edit: <Sparkles size={12} />,
  check: <ScanEye size={12} />,
  ask: <MessageCircleQuestion size={12} />,
  refused: <ShieldAlert size={12} />,
  export: <Upload size={12} />,
  cull: <Flag size={12} />,
};

/** The app's name inside a sentence. */
const named = (app: string) => (appId(app) ? app : 'your AI');
const photos = (n: number) => `${n} ${n === 1 ? 'Photo' : 'Photos'}`;

function line(w: AiWork, stage: Stage, app: string): string {
  switch (stage) {
    case 'start':
      return `Press Return in ${named(app)} to start`;
    case 'ask':
      return `${app} is waiting for you`;
    case 'unread':
      return `Open ${named(app)} and say continue`;
    case 'paused':
      return `${app} is paused`;
    case 'done':
      return `${app} finished ${photos(w.progress!.total)}`;
    case 'working':
      return `${app} is editing`;
  }
}

// The person came back to the window this recently: from the app that asks, which brings
// Argus forward (`show_argus` in engine/src/ai_apps.rs).
const JUST_BACK_MS = 5000;
let backAt = -Infinity;
if (typeof window !== 'undefined') window.addEventListener('focus', () => (backAt = performance.now()));

/** Shows an Ask the moment it arrives: the screen itself when the person was away in the app
 *  that asks, and a toast when they are busy in Argus. */
export function useAskArrives() {
  const work = useAiWork();
  const ask = work?.ask;
  const seen = useRef<number | null>(null);
  useEffect(() => {
    if (!ask || seen.current === ask.id) return;
    seen.current = ask.id;
    if (routeNow().name === 'ask') return;
    const show = () => go({ name: 'ask' });
    if (!document.hasFocus() || performance.now() - backAt < JUST_BACK_MS) return show();
    toast(ask.offers.length > 1 ? `${ask.app} has ${ask.offers.length} styles to show you` : `${ask.app} has ${photos(ask.photo_ids.length)} for you to check`, {
      id: 'ai-ask',
      duration: Infinity,
      closeButton: true,
      action: { label: 'Look', onClick: show },
    });
  }, [ask]);
  // Answered, or replaced: its toast has nothing to open.
  useEffect(() => {
    if (!ask) toast.dismiss('ai-ask');
  }, [ask]);
}

export function AiWorkItem() {
  const work = useAiWork();
  const [open, setOpen] = useState(false);
  const stage = work && stageOf(work);
  if (!work || !stage) return null;
  const app = work.brief?.app ?? work.ask!.app;
  const p = work.progress;
  const left = stage === 'working' ? etaLeft(work.eta_s) : null;
  const item = (
    <button className="sb-item live" data-testid="status-ai" onClick={stage === 'ask' ? () => go({ name: 'ask' }) : undefined}>
      <Sparkles size={12} className="sb-icon on" />
      <span className="sb-label">{line(work, stage, app)}</span>
      {stage === 'working' && p && p.total > 0 && (
        <>
          <span className="mono sb-count">
            {p.saved}/{p.total}
          </span>
          <span className="job-bar sb-bar">
            <span style={{ width: `${(100 * p.saved) / p.total}%` }} />
          </span>
        </>
      )}
      {left && <span className="sb-eta">{left}</span>}
    </button>
  );
  if (stage === 'ask') return item;
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>{item}</PopoverTrigger>
      <PopoverContent align="start" side="top" className="ai-work" data-testid="ai-work-panel">
        {open && <Panel work={work} stage={stage} app={app} onClose={() => setOpen(false)} />}
      </PopoverContent>
    </Popover>
  );
}

function Panel({ work, stage, app, onClose }: { work: AiWork; stage: Stage; app: string; onClose: () => void }) {
  const p = work.progress;
  const paused = !!work.brief?.paused;
  const id = appId(app);
  const undo = async () => {
    onClose();
    try {
      const n = (await undoBrief())?.photo_ids.length ?? 0;
      toast(n ? `Took back ${app}’s edits on ${photos(n)}` : `${app} has no edits to take back`, { id: 'argus', description: n ? 'Photos you edited since stay as they are.' : undefined });
    } catch (e) {
      toastFailure('Couldn’t take the edits back')(e);
    }
  };
  const rows: [string, number][] = p ? [['Drafted', p.drafted], ['Checked at 100%', p.inspected], ['Saved', p.saved], ...(p.exported == null ? [] : ([['Exported', p.exported]] as [string, number][]))] : [];
  return (
    <>
      <div className="ai-work-head">
        <span className="ai-work-title" title={work.shoot ?? undefined}>
          {stage === 'working' ? `${app} is editing ${work.shoot}` : line(work, stage, app)}
        </span>
        {stage === 'working' && <span className="faint">{etaLeft(work.eta_s)}</span>}
      </div>
      {stage === 'unread' && <p className="ai-work-note">Your answer is saved. {app} stopped waiting for it, so ask it to carry on.</p>}
      {p && stage !== 'start' && (
        <div className="ai-work-steps">
          {rows.map(([label, n]) => (
            <Fragment key={label}>
              <span>{label}</span>
              <span className="job-bar">
                <span style={{ width: p.total ? `${(100 * n) / p.total}%` : 0 }} />
              </span>
              <span className="mono faint">
                {n}/{p.total}
              </span>
            </Fragment>
          ))}
        </div>
      )}
      {!!work.steps?.length && (
        <ul className="ai-work-log" data-testid="ai-work-log">
          {work.steps.slice(0, 4).map((s, i) => (
            <li key={`${s.at}-${i}`} data-kind={s.kind}>
              {ICON[s.kind]}
              <span title={s.text}>{s.text}</span>
              <span className="faint">{ago(Date.parse(s.at) / 1000)}</span>
            </li>
          ))}
        </ul>
      )}
      <div className="ai-work-foot">
        {id && (
          <Button variant="ghost" onClick={() => void openAiApp(id).catch(toastFailure(`Couldn’t open ${app}`))}>
            Open {app}
          </Button>
        )}
        {stage === 'done' ? (
          <Button variant="ghost" onClick={() => (onClose(), void endBrief())} data-testid="ai-work-done">
            Done
          </Button>
        ) : (
          <Button variant="ghost" onClick={() => void pauseAi(!paused).catch(toastFailure('Couldn’t pause'))} data-testid="ai-work-pause">
            {paused ? 'Let it carry on' : 'Pause its edits'}
          </Button>
        )}
        <span className="grow" />
        {stage === 'start' ? (
          <Button variant="ghost" onClick={() => (onClose(), void endBrief())}>
            Call it off
          </Button>
        ) : (
          !!p?.saved && (
            <Button variant="ghost" onClick={() => void undo()} data-testid="ai-work-undo">
              Undo all {p.saved}
            </Button>
          )
        )}
      </div>
    </>
  );
}
