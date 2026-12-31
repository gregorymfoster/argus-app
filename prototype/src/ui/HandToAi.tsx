// "Hand to AI" in the Library's header (Greg, 2026-12-30, "Build as drawn"; canvas "1. Hand to
// AI"): the job starts here, in Argus, and the person's own Claude or ChatGPT does it on
// the plan they already pay for. Argus keeps the choices and the note, so what the app gets is
// one line. Rules come from Settings › AI apps.

import { useEffect, useState, type ReactNode } from 'react';
import { HandHelping, ShieldCheck } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { toastFailure } from '@/lib/utils';
import { connectAiApp, handToAi, toFinish, useAiApps, useRules, type AppId, type BriefKind, type Rules } from '../data/aiWork';
import { openSettings } from '../settings/Settings';
import { Kbd, Seg, Tip } from './kit';

type Which = 'picks' | 'all' | 'selected';

const JOBS: { kind: BriefKind; name: string; what: (ask: boolean) => string }[] = [
  { kind: 'edit', name: 'Edit them all', what: (ask) => (ask ? 'Shows you three styles first, then finishes every photo' : 'Chooses a style, then finishes every photo') },
  { kind: 'cull_and_edit', name: 'Cull, then edit', what: () => 'Suggests Picks and waits for your OK before editing' },
  { kind: 'custom', name: 'Only what I write below', what: () => 'For one-off asks, like removing a sign' },
];

/** The Rules in one sentence. */
export function rulesLine(r: Rules): string {
  const held = [r.no_added_blur && 'no added blur', r.min_long_edge && `exports at least ${r.min_long_edge.toLocaleString('en-US')} px`, 'your own edits and flags left alone'].filter(Boolean);
  return `Argus holds it to your rules: ${held.join(', ')}.`;
}

const last = { app: 'claude' as AppId };

export function HandToAi({ picks, all, selected }: { picks: string[]; all: string[]; selected: string[] }) {
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <Tip label="Have Claude or ChatGPT edit this Shoot, on your own plan">
        <PopoverTrigger asChild>
          <Button variant="ghost" disabled={!all.length} data-testid="hand-to-ai">
            <HandHelping size={13} className="ai-icon" /> <span className="mid-only">Hand to AI</span>
          </Button>
        </PopoverTrigger>
      </Tip>
      <PopoverContent align="end" className="hand-ai" data-testid="hand-to-ai-panel" onOpenAutoFocus={(e) => e.preventDefault()}>
        {open && <Body picks={picks} all={all} selected={selected} onClose={() => setOpen(false)} />}
      </PopoverContent>
    </Popover>
  );
}

function Line({ label, children, id }: { label: string; children: ReactNode; id?: string }) {
  return (
    <div className="hand-line">
      {id ? <label htmlFor={id}>{label}</label> : <span>{label}</span>}
      {children}
    </div>
  );
}

function Body({ picks, all, selected, onClose }: { picks: string[]; all: string[]; selected: string[]; onClose: () => void }) {
  const apps = useAiApps();
  const [rules] = useRules();
  const [app, setApp] = useState<AppId>(last.app);
  const [which, setWhich] = useState<Which>(selected.length > 1 ? 'selected' : picks.length ? 'picks' : 'all');
  const [kind, setKind] = useState<BriefKind>(picks.length || selected.length > 1 ? 'edit' : 'cull_and_edit');
  const [note, setNote] = useState('');
  const [next, setNext] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const me = apps?.find((a) => a.id === app);
  const name = me?.name ?? (app === 'claude' ? 'Claude' : 'ChatGPT');
  const connected = me?.connected ?? true;
  const finish = toFinish(me);
  const ids = { picks, all, selected }[which];
  const missing = kind === 'custom' && !note.trim();
  useEffect(() => setNext(null), [app, connected]);

  const start = async () => {
    if (busy || missing || !ids.length) return;
    setBusy(true);
    last.app = app;
    try {
      if (!connected) return setNext(await connectAiApp(app));
      await handToAi({ app, photo_ids: ids.map(Number), kind, note: note.trim() });
      onClose();
      toast(`Press Return in ${name} to start`, { id: 'argus', description: 'The job is written out there. Argus shows how it goes in the bar below.' });
    } catch (e) {
      toastFailure(connected ? `Couldn’t open ${name}` : `Couldn’t connect ${name}`)(e);
    } finally {
      setBusy(false);
    }
  };

  const items: { value: Which; label: string }[] = [];
  if (picks.length) items.push({ value: 'picks', label: `${picks.length} ${picks.length === 1 ? 'Pick' : 'Picks'}` });
  items.push({ value: 'all', label: `All ${all.length}` });
  if (selected.length) items.push({ value: 'selected', label: `${selected.length} selected` });

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void start();
      }}
      onKeyDown={(e) => {
        // Return starts it from anywhere in here; ⇧Return is a new line in the note.
        if (e.key !== 'Enter' || e.shiftKey || (e.target as HTMLElement).closest('button')) return;
        e.preventDefault();
        void start();
      }}
    >
      <div className="hand-title">Hand this Shoot to your AI</div>
      <Line label="App">
        <Seg quiet label="App" value={app} onChange={setApp} items={[{ value: 'claude', label: 'Claude' }, { value: 'chatgpt', label: 'ChatGPT' }]} />
      </Line>
      <Line label="Photos">
        <Seg quiet label="Photos" value={which} onChange={setWhich} items={items} />
      </Line>
      <Line label="Job">
        <div className="hand-jobs" role="radiogroup" aria-label="Job">
          {JOBS.map((j) => (
            <button
              key={j.kind}
              type="button"
              role="radio"
              aria-checked={kind === j.kind}
              className={kind === j.kind ? 'on' : ''}
              data-testid={`hand-job-${j.kind}`}
              onClick={() => {
                setKind(j.kind);
                // Culling the Picks again is never what's meant.
                if (j.kind === 'cull_and_edit' && which === 'picks') setWhich('all');
              }}
            >
              <span>{j.name}</span>
              <span className="hand-what">{j.what(rules?.ask_style ?? true)}</span>
            </button>
          ))}
        </div>
      </Line>
      <Line label="Note" id="hand-note">
        <textarea id="hand-note" className="field" rows={2} value={note} onChange={(e) => setNote(e.target.value)} placeholder="Warm, but keep skin natural" data-testid="hand-note" />
      </Line>
      {rules && (
        <div className="hand-rules">
          <ShieldCheck size={13} />
          <span>
            {rulesLine(rules)}{' '}
            <button
              type="button"
              className="import-link"
              onClick={() => {
                onClose();
                openSettings('ai-apps');
              }}
            >
              Change rules
            </button>
          </span>
        </div>
      )}
      <div className="hand-foot">
        <p data-testid="hand-next" aria-live="polite">
          {next ?? (finish ? `${finish}. Then press Open here.` : connected ? `Opens ${name} with the job written out. Press Return there to start. It runs on your ${name} plan.` : `${name} isn’t connected to Argus yet. Connecting takes one click, once.`)}
        </p>
        <div>
          <Button type="button" variant="ghost" onClick={onClose}>
            Cancel <Kbd>esc</Kbd>
          </Button>
          <Button type="submit" variant="default" disabled={busy || missing || !ids.length} data-testid="hand-start">
            {connected ? 'Open' : 'Connect'} {name} <Kbd>↵</Kbd>
          </Button>
        </div>
      </div>
    </form>
  );
}
