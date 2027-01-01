// The demo's job in an AI app: `?ai=choose|check|working|start|unread|paused|done`, for the
// prototype and the scripted shots. Nothing here runs with a Library open.

import type { AiAppStatus, AppId, AiWork, Offer, Rules, Step } from './aiWork';
import type { Photo } from '../domain/types';
import { PHOTOS } from './shoot';

const KEY = typeof location === 'undefined' ? null : new URLSearchParams(location.search).get('ai');
/** `?apps=none`: nothing is connected yet. */
const NO_APPS = typeof location !== 'undefined' && new URLSearchParams(location.search).get('apps') === 'none';

export const demoRules: Rules = { no_added_blur: true, min_long_edge: 8000, inspect_first: true, no_cut_outs: true, ask_style: true, plan_first: true, samples_first: true, fresh_review: false };

let apps: AiAppStatus[] | null = null;
export function demoApps(): AiAppStatus[] {
  return (apps ??= [
    { id: 'claude', name: 'Claude', installed: true, connected: !NO_APPS, last_seen: NO_APPS ? null : '2026-12-30T22:42:00Z' },
    { id: 'chatgpt', name: 'ChatGPT', installed: true, connected: false, last_seen: null },
  ]);
}

/** Connecting, as `Places::connect` in engine/src/ai_apps.rs does it. */
export function demoConnect(app: AppId): string {
  if (app === 'claude') return 'Press Install in Claude.';
  demoApps()[1].connected = true;
  return 'Quit ChatGPT and open it again. Argus works in its Codex and Work chats, not in a plain one.';
}

/** Sliders that stand in for each demo style (PhotoView draws them). */
export const DEMO_STYLES: Record<string, Record<string, number>> = {
  'Natural light': { exposure: 0.25, shadows: 14, vibrance: 6 },
  'Harbor editorial': { exposure: -0.35, contrast: 22, temp: -16, saturation: -18 },
  'Faded afternoon': { exposure: 0.3, contrast: -16, temp: 24, blacks: 20 },
};
const NOTES: Record<string, string> = {
  'Natural light': 'True to the day, just easier to see\nCalmer windows and sky\nFaces a little brighter\nColor as it was',
  'Harbor editorial': 'Cool, deep and quiet, like a magazine page\nDeep navy shadows\nMuted color, skin kept warm\nDarker sky and edges',
  'Faded afternoon': 'Warm film left out in the sun\nGolden highlights\nSoft, lifted blacks\nFine film grain',
};
const DID = [
  'Brightened both faces, his a little more\nPulled back the glare in the windows\nKept the red in the varnish',
  'Brought the sky back behind them\nLifted both faces against the light\nDarkened the deck so it stops pulling the eye',
  'Darkened the window reflection\nWarmed skin back up against the cool grade\nQuieted the can at the bottom edge',
];

const numeric = (p: Photo) => Number(p.id.replace(/\D/g, ''));
export const demoPhoto = (id: number): Photo | undefined => PHOTOS.find((p) => numeric(p) === id);

let work: AiWork | null = null;
export function demoAiWork(): AiWork | null {
  if (work || !KEY) return work;
  const all = PHOTOS.slice(0, 43).map(numeric);
  const shown = [PHOTOS[1], PHOTOS[5], PHOTOS[0]];
  const ids = shown.map(numeric);
  const offer = (name: string, note: (i: number) => string, looked: boolean): Offer => ({
    name,
    note: NOTES[name],
    photos: Object.fromEntries(ids.map((id, i) => [id, { note: note(i), findings: looked ? (i === 2 ? [{ kind: 'halo' }] : []) : null }])),
  });
  const ask = { id: 1, app: 'Claude', photo_ids: ids, suggested: 'Harbor editorial', note: '' };
  const styles = Object.keys(NOTES).map((n) => offer(n, () => NOTES[n], false));
  const step = (kind: Step['kind'], text: string, s: number): Step => ({ kind, text, at: new Date(Date.now() - s * 1000).toISOString() });
  const saved = KEY === 'done' ? 43 : KEY === 'start' ? 0 : 28;
  return (work = {
    brief: { id: 1, shoot_id: 1, app: 'Claude', kind: 'edit', photo_ids: all, note: 'Warm, but keep skin natural.', paused: KEY === 'paused', begun: KEY !== 'start' },
    shoot: '2026-10-12_Tahoe',
    ask: KEY === 'choose' ? { ...ask, offers: styles } : KEY === 'check' ? { ...ask, suggested: null, offers: [offer('Harbor editorial', (i) => DID[i], true)] } : null,
    photos: shown.map((p) => ({ id: numeric(p), file: p.file, width: 3, height: 2, preview: '' })),
    progress: { total: 43, drafted: Math.min(43, saved + 3), inspected: saved, saved, exported: 0 },
    eta_s: KEY === 'done' || KEY === 'start' ? null : 540,
    steps: KEY === 'start' ? [] : [step('edit', 'DSC07969: calmed the window glare, lifted her face', 12), step('check', 'Checked 8 Photos at 100%: 1 worth a closer look', 65), step('refused', 'Argus turned down a background blur', 180)],
    unread: KEY === 'unread',
  });
}

/** What the engine would do with the person's change, so the prototype answers too. */
export function demoChange(command: string, args: Record<string, unknown>): void {
  if (!work?.brief) return;
  if (command === 'pause_ai') work = { ...work, brief: { ...work.brief, paused: args.paused as boolean } };
  if (command === 'end_brief' || command === 'undo_brief') work = { brief: null, shoot: null, ask: null, photos: [] };
  if (command === 'answer_ask') {
    const fixes = Object.keys(args.fixes as object).length;
    const said = args.choice ? (fixes ? `You asked for ${fixes} ${fixes === 1 ? 'fix' : 'fixes'}` : `You chose ${args.choice}`) : 'You asked for other styles';
    work = { ...work, ask: null, photos: [], steps: [{ kind: 'ask', text: said, at: new Date().toISOString() }, ...(work.steps ?? [])] };
  }
}
