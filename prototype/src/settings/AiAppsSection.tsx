// Settings › AI apps (Greg, 2026-12-30, "Build as drawn"; canvas "6. Connect once, set the
// rules once"): Claude and ChatGPT working in Argus on the person's own plan, and the Rules
// Argus holds them to (engine/src/library/rules.rs).

import { useEffect, useState } from 'react';
import { ShieldCheck } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Switch } from '@/components/ui/switch';
import { toastFailure } from '@/lib/utils';
import { connectAiApp, openAiApp, toFinish, useAiApps, useRules, type AiAppStatus } from '../data/aiWork';
import { ago } from '../data/updates';
import { Row } from './Row';

const WHAT = { claude: 'Adds Argus to the Claude desktop app', chatgpt: 'Adds Argus to the ChatGPT desktop app, for its Codex and Work chats' };

function App({ app }: { app: AiAppStatus }) {
  const [next, setNext] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const connect = async () => {
    setBusy(true);
    try {
      setNext(await connectAiApp(app.id));
    } catch (e) {
      toastFailure(`Couldn’t connect ${app.name}`)(e);
    } finally {
      setBusy(false);
    }
  };
  const where = app.id === 'chatgpt' ? '. Works in Codex and Work chats' : '';
  // It called, so whatever was left to do is done.
  useEffect(() => setNext(null), [app.last_seen]);
  const seen = app.connected && app.last_seen ? `Connected, last here ${ago(Date.parse(app.last_seen) / 1000)}${where}` : null;
  const note = next ?? toFinish(app) ?? seen ?? (app.installed ? WHAT[app.id] : `Install the ${app.name} desktop app first, then connect it here`);
  return (
    <Row title={app.name} note={note}>
      {app.connected && (
        <Button variant="ghost" onClick={() => void openAiApp(app.id).catch(toastFailure(`Couldn’t open ${app.name}`))}>
          Open {app.name}
        </Button>
      )}
      <Button variant={app.connected ? 'ghost' : 'outline'} disabled={busy} onClick={() => void connect()} data-testid={`ai-app-connect-${app.id}`}>
        {app.connected ? 'Connect again' : 'Connect'}
      </Button>
    </Row>
  );
}

/** The smallest long edge an Export may have; empty turns the Rule off. */
function LeastEdge({ value, save }: { value: number | null; save: (n: number | null) => Promise<void> }) {
  const shown = value ? value.toLocaleString('en-US') : '';
  const [text, setText] = useState(shown);
  useEffect(() => setText(shown), [shown]);
  const keep = () => {
    const n = Number(text.replace(/[^\d]/g, ''));
    if ((n || null) === value) return setText(shown);
    void save(n || null).catch((e) => {
      toastFailure('Couldn’t save the smallest size')(e);
      setText(shown);
    });
  };
  return (
    <>
      <input
        className="field mono set-edge"
        inputMode="numeric"
        aria-label="Smallest long edge in pixels"
        placeholder="Any"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={keep}
        onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
        data-testid="rule-least-edge"
      />
      <span className="faint">px long edge</span>
    </>
  );
}

export function AiAppsSection() {
  const apps = useAiApps();
  const [rules, save] = useRules();
  const failed = toastFailure('Couldn’t save the rule');
  return (
    <div className="set-page" data-testid="settings-ai-apps-page">
      <p className="set-note">Claude and ChatGPT can work in Argus directly, on the plan you already have. Argus makes no paid AI calls.</p>
      {apps?.map((a) => <App key={a.id} app={a} />)}
      <h3>Rules Argus holds them to</h3>
      {rules && (
        <>
          <Row title="No added blur" note="Lens Blur stays off. Blur you set yourself is kept">
            <Switch checked={rules.no_added_blur} onCheckedChange={(c) => void save({ no_added_blur: c }).catch(failed)} aria-label="No added blur" data-testid="rule-blur" />
          </Row>
          <Row title="Exports are at least" note="Smaller photos are enlarged. Asking for a smaller size still works">
            <LeastEdge value={rules.min_long_edge} save={(n) => save({ min_long_edge: n })} />
          </Row>
          <Row title="Look at 100% before saving" note="Every edit is checked for halos, mask edges, clipping and plastic skin">
            <Switch checked={rules.inspect_first} onCheckedChange={(c) => void save({ inspect_first: c }).catch(failed)} aria-label="Look at 100% before saving" data-testid="rule-inspect" />
          </Row>
          <Row title="No outlines around people" note="An edit that lights someone apart from the room around them isn’t saved">
            <Switch checked={rules.no_cut_outs} onCheckedChange={(c) => void save({ no_cut_outs: c }).catch(failed)} aria-label="No outlines around people" data-testid="rule-cut-outs" />
          </Row>
          <Row title="Ask me to choose a style first" note="Off means it picks one and carries on">
            <Switch checked={rules.ask_style} onCheckedChange={(c) => void save({ ask_style: c }).catch(failed)} aria-label="Ask me to choose a style first" data-testid="rule-style" />
          </Row>
          <Row title="Plan each photo first" note="Before any slider: what leads, where the light comes from, what goes quiet">
            <Switch checked={rules.plan_first} onCheckedChange={(c) => void save({ plan_first: c }).catch(failed)} aria-label="Plan each photo first" data-testid="rule-plan" />
          </Row>
          <Row title="Show me a few finished first" note="No more than 5 photos of a job are saved until you say yes to finished ones">
            <Switch checked={rules.samples_first} onCheckedChange={(c) => void save({ samples_first: c }).catch(failed)} aria-label="Show me a few finished first" data-testid="rule-samples" />
          </Row>
          <Row title="Second look by a fresh AI" note="Another AI, told nothing of the plan, checks each edit at 100% before it is saved">
            <Switch checked={rules.fresh_review} onCheckedChange={(c) => void save({ fresh_review: c }).catch(failed)} aria-label="Second look by a fresh AI" data-testid="rule-fresh" />
          </Row>
          <Row title="Your edits, flags and originals" note="Never changed by an AI app. This one is always on">
            <ShieldCheck size={15} className="faint" aria-label="Always on" />
          </Row>
        </>
      )}
    </div>
  );
}
