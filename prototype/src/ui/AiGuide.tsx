// How the AI helps: one small sheet that names each AI feature, says in a line what it does,
// where it shows and its key, and how far it got on the open Shoot (2026-11-30, after a friend
// testing Argus found the AI "a bit hard to figure out" and a small model slow). Open it from
// ⌘K, the grid's first-run hint, the Status bar's Background work panel or Settings › AI.
// It reads what other screens already know; it starts nothing but the cull and Run it all.

import { useEffect, useState, type ReactNode } from 'react';
import { Award, Layers, Play, Sparkle, Sparkles, Tag, Wand2 } from 'lucide-react';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { useLibrary, type State } from '../store/library';
import { MIN_FLAGS } from '../data/learn';
import { runAll } from '../data/prepare';
import { go } from '../router';
import { queueLine, useModelLine, useQueueOrDemo } from './Queue';
import { etaLeft } from './Progress';
import { Kbd } from './kit';

/** Open the sheet from anywhere. */
export function openAiGuide() {
  window.dispatchEvent(new Event('argus:ai-guide'));
}

/** The AI cull has run on the open Shoot. Live loads an "unflagged" AI Verdict for every Photo,
 *  so Verdicts alone can't tell; the cull stars every Photo it sees. */
export function aiHasCulled(state: Pick<State, 'aiStars' | 'aiVerdicts'>): boolean {
  return Object.keys(state.aiStars).length > 0 || Object.values(state.aiVerdicts).some((v) => v !== 'unflagged');
}

/** Your own Picks and Rejects so far: what the stars learn from. */
function yourFlags(state: State) {
  const v = Object.values(state.overrides);
  return { picks: v.filter((x) => x === 'pick').length, rejects: v.filter((x) => x === 'reject').length };
}

function Row({ icon, name, keys, children, status }: { icon: ReactNode; name: string; keys?: string; children: ReactNode; status?: ReactNode }) {
  return (
    <div className="guide-row" data-testid={`guide-${name.toLowerCase().replace(/[^a-z]+/g, '-')}`}>
      <span className="guide-icon">{icon}</span>
      <div className="guide-text">
        <div className="guide-name">
          {name}
          {keys && <Kbd quiet>{keys}</Kbd>}
        </div>
        <div className="guide-what">{children}</div>
      </div>
      {status && <div className="guide-status">{status}</div>}
    </div>
  );
}

export function AiGuideDialog({ onCull }: { onCull: () => void }) {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const on = () => setOpen(true);
    window.addEventListener('argus:ai-guide', on);
    return () => window.removeEventListener('argus:ai-guide', on);
  }, []);
  const { state } = useLibrary();
  const q = useQueueOrDemo();
  const model = useModelLine(open);
  const culled = aiHasCulled(state);
  const mine = yourFlags(state);
  const learned = mine.picks >= MIN_FLAGS && mine.rejects >= MIN_FLAGS;
  const waiting = !!q && !q.running && q.queued > 0 && (q.waiting_for_idle || q.waiting_for_overnight);
  // A row shows the Queue's job only when it is that row's work ("Analysing photos" is neither).
  const job = (kinds: RegExp) =>
    q?.running && kinds.test(q.running.kind) ? (
      <span className="faint mono">
        {q.running.total ? `${q.running.done} of ${q.running.total}` : 'Running'}
        {etaLeft(q.eta_s) ? ` · ${etaLeft(q.eta_s)}` : ''}
      </span>
    ) : null;
  const runNow = waiting ? (
    <Button variant="ghost" size="sm" onClick={() => void runAll()} data-testid="guide-run-all" title="Every waiting job now, at Full, keeping the Mac awake">
      <Play size={11} /> Run now
    </Button>
  ) : null;

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent className="ai-guide" data-testid="ai-guide" onOpenAutoFocus={(e) => e.preventDefault()}>
        <DialogTitle className="guide-title">
          <Sparkles size={14} className="acc" /> How the AI helps
        </DialogTitle>
        <p className="guide-lead">
          The AI suggests; you decide. It never Picks a photo or changes one you flagged, starred or edited, and everything runs on this Mac.
        </p>

        <Row
          icon={<Sparkles size={13} />}
          name="AI cull"
          status={
            culled ? (
              <span className="faint">Done for this Shoot</span>
            ) : (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  setOpen(false);
                  onCull();
                }}
                data-testid="guide-run-cull"
              >
                Run it
              </Button>
            )
          }
        >
          Looks at the whole Shoot in seconds: Rejects blurry, shaky and eyes-closed frames, stars the rest and stacks bursts. Library toolbar, or on at import.
        </Row>
        <Row
          icon={<Sparkle size={13} />}
          name="AI stars"
          keys="1–5"
          status={<span className="faint">{learned ? `Tuned to your ${mine.picks} Picks` : `${Math.min(mine.picks, MIN_FLAGS)} of ${MIN_FLAGS} Picks, ${Math.min(mine.rejects, MIN_FLAGS)} of ${MIN_FLAGS} Rejects`}</span>}
        >
          Dim stars with a sparkle are the AI's guess; yours are solid. After {MIN_FLAGS} Picks and {MIN_FLAGS} Rejects of your own they re-rate the rest of the Shoot to your taste.
        </Row>
        <Row icon={<Award size={13} />} name="Best Photos">
          The few frames the AI would show first, with a gold badge. Filter the grid by the award, or Pick them all from the bar after a cull.
        </Row>
        <Row icon={<Layers size={13} />} name="Keepers first" keys="⇧K">
          A sort that brings the likeliest keepers up next while you flag. In the Sort menu and the Loupe's header.
        </Row>
        <Row
          icon={<Wand2 size={13} />}
          name="Suggestions"
          keys="Tab"
          status={job(/^suggest/) ?? runNow}
        >
          Edits for your Picks, made in the background, waiting in Edit. Tab previews one, ↵ accepts it; nothing changes until you do.
        </Row>
        <Row icon={<Tag size={13} />} name="Shoot names and Keywords" status={job(/^(tag|name)/) ?? runNow}>
          A small local model names a Shoot at import and suggests Keywords for search. On a smaller Mac this is the slow part, so it waits until you step away.
        </Row>

        <div className="guide-foot">
          <span className="guide-now" data-testid="guide-now">
            {q ? (queueLine(q)) : 'Nothing running'}
            {model && <span className="faint"> · {model}</span>}
          </span>
          <span className="grow" />
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setOpen(false);
              go({ name: 'work' });
            }}
          >
            Background work <Kbd quiet>⌘5</Kbd>
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
