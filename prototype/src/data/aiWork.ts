// The job the person handed their AI app (Claude or ChatGPT, on their own plan) and what it
// asks them back: the engine's Brief, Ask and steps (engine/src/tools/briefs.rs), from one
// poll. Both apps change the Library from another process, so this is also where the window
// learns that edits landed.

import { useEffect, useState } from 'react';
import { call } from './backend';
import { LIVE, refreshLivePhotos } from './live';
import { onAnswer, refreshPolls, usePoll } from './poll';
import type { FlowDelivery } from './export';
import { DEMO_STYLES, demoAiWork, demoApps, demoChange, demoConnect, demoPhoto, demoRules } from './aiWorkDemo';

export type AppId = 'claude' | 'chatgpt';
export type BriefKind = 'edit' | 'cull_and_edit' | 'custom';

export interface Brief {
  id: number;
  shoot_id: number;
  app: string;
  kind: BriefKind;
  photo_ids: number[];
  note: string;
  paused: boolean;
  /** The app has called Argus since: the person pressed Return there. */
  begun: boolean;
}

/** A Finding of the app's close look at 100% (engine/src/edit_check.rs). */
export interface Finding {
  kind: string;
}

/** One Photo of an edit on offer. `note` is a line per change, `findings` null when nobody looked. */
export interface Shown {
  note: string;
  findings: Finding[] | null;
}

export interface Offer {
  name: string;
  /** The idea on the first line, then what it does, a line each. */
  note: string;
  photos: Record<string, Shown>;
}

export interface AskPhoto {
  id: number;
  file: string;
  width: number;
  height: number;
  preview: string;
}

export interface Ask {
  id: number;
  app: string;
  photo_ids: number[];
  offers: Offer[];
  suggested: string | null;
  note: string;
}

export interface Step {
  kind: 'edit' | 'check' | 'ask' | 'refused' | 'export' | 'cull';
  text: string;
  at: string;
}

export interface Progress {
  total: number;
  drafted: number;
  inspected: number;
  saved: number;
  exported: number | null;
}

export interface AiWork {
  brief: Brief | null;
  /** The Shoot of the Brief, or of the Ask when nothing was handed over. */
  shoot: string | null;
  ask: Ask | null;
  /** The Ask's Photos, whichever Shoot is open. */
  photos: AskPhoto[];
  progress?: Progress;
  eta_s?: number | null;
  steps?: Step[];
  /** The person answered and the app hasn't picked it up. */
  unread?: boolean;
}

export interface Answer {
  /** The edit they took, or null: show me others. */
  choice: string | null;
  note: string;
  fixes: Record<string, string>;
}

export interface AiAppStatus {
  id: AppId;
  name: string;
  installed: boolean;
  connected: boolean;
  last_seen: string | null;
}

export interface Rules {
  no_added_blur: boolean;
  min_long_edge: number | null;
  inspect_first: boolean;
  no_cut_outs: boolean;
  ask_style: boolean;
  plan_first: boolean;
  samples_first: boolean;
  fresh_review: boolean;
}

const EVERY_MS = 2000;
const demoSubs = new Set<(f: (n: number) => number) => void>();

export function useAiWork(): AiWork | null {
  const live = usePoll<AiWork>(LIVE ? 'brief_status' : null, {}, EVERY_MS);
  const [, again] = useState(0);
  useEffect(() => {
    demoSubs.add(again);
    return () => void demoSubs.delete(again);
  }, []);
  return LIVE ? live ?? null : demoAiWork();
}

// Edits the app saved or flags it set show without a reload.
let landed = '';
onAnswer('brief_status', (v) => {
  const w = v as AiWork;
  const now = w.brief ? `${w.brief.id}:${w.progress?.saved}:${w.steps?.find((s) => s.kind === 'cull')?.at ?? ''}` : '';
  if (landed && now && now !== landed) void refreshLivePhotos();
  landed = now;
});

/** How far a job is, in the Status bar's words. */
export type Stage = 'start' | 'ask' | 'unread' | 'paused' | 'working' | 'done';
export function stageOf(w: AiWork): Stage | null {
  if (w.ask) return 'ask';
  if (!w.brief) return null;
  if (!w.brief.begun) return 'start';
  if (w.brief.paused) return 'paused';
  if (w.unread) return 'unread';
  const p = w.progress;
  return p && p.total > 0 && p.saved === p.total ? 'done' : 'working';
}

async function change(command: string, args: Record<string, unknown> = {}): Promise<unknown> {
  if (!LIVE) {
    demoChange(command, args);
    demoSubs.forEach((f) => f((n) => n + 1));
    return null;
  }
  const out = await call(command, args);
  refreshPolls('brief_status');
  return out;
}

export const handToAi = (a: { app: AppId; photo_ids: number[]; kind: BriefKind; note: string; export?: FlowDelivery }) => change('hand_to_ai', a);
export const answerAsk = (ask_id: number, a: Answer) => change('answer_ask', { ask_id, ...a });
export const pauseAi = (paused: boolean) => change('pause_ai', { paused });
export const endBrief = () => change('end_brief');
export const undoBrief = () => change('undo_brief') as Promise<{ batch_id: number; photo_ids: number[] } | null>;
export const openAiApp = (app: AppId) => change('open_ai_app', { app });
/** The app Argus can open by itself, or null for one it only knows as "Your AI". */
export const appId = (name: string): AppId | null => ({ ChatGPT: 'chatgpt', Claude: 'claude' } as const)[name] ?? null;

export function useAiApps(ms = 3000): AiAppStatus[] | null {
  const live = usePoll<{ apps: AiAppStatus[] }>(LIVE ? 'ai_apps' : null, {}, ms);
  return LIVE ? live?.apps ?? null : demoApps();
}

/** What's left in an app that is set up but has never called: ChatGPT reads its setup as it starts. */
export const toFinish = (a: AiAppStatus | undefined) => (a?.connected && !a.last_seen ? `Quit ${a.name} and open it again, so it finds Argus` : null);

/** Set Argus up in an app; the answer says what the person does next. */
export async function connectAiApp(app: AppId): Promise<string> {
  if (!LIVE) return demoConnect(app);
  const out = await call<{ next: string }>('connect_ai_app', { app });
  refreshPolls('ai_apps');
  return out.next;
}

export function useRules(): [Rules | null, (r: Partial<Rules>) => Promise<void>] {
  const live = usePoll<Rules>(LIVE ? 'ai_rules' : null, {}, Infinity);
  const [demo, setDemo] = useState(demoRules);
  const rules = LIVE ? live ?? null : demo;
  return [
    rules,
    async (r) => {
      if (!rules) return;
      if (!LIVE) return setDemo({ ...demo, ...r });
      await call('set_ai_rules', { ...rules, ...r });
      refreshPolls('ai_rules');
    },
  ];
}

/** The demo has no engine to draw an Ask: the Photo and sliders the browser draws it from. */
export function demoPicture(id: number, edit: string) {
  const photo = LIVE ? undefined : demoPhoto(id);
  return photo ? { photo, global: DEMO_STYLES[edit] ?? {} } : null;
}

// Each edit of an Ask, drawn once per size. An Ask never changes, so its pictures don't.
const pictures = new Map<string, Promise<string>>();

/** The engine's picture of `edit` (an offer's name, or `original`) on a Photo of the Ask. */
export function useAskPicture(ask: number, edit: string, photo: number, edge: number): string | null {
  const key = `${ask}|${edit}|${photo}|${edge}`;
  const [got, setGot] = useState<{ key: string; url: string } | null>(null);
  useEffect(() => {
    if (!LIVE) return;
    let on = true;
    let p = pictures.get(key);
    if (!p) {
      p = call<{ images: string[] }>('ask_image', { ask_id: ask, edit, photo_id: photo, long_edge: edge }).then((r) => r.images[0]);
      pictures.set(key, p);
      // A failed one is asked for again next time it shows.
      p.catch(() => pictures.delete(key));
    }
    p.then((url) => on && setGot({ key, url }), () => {});
    return () => {
      on = false;
    };
  }, [key, ask, edit, photo, edge]);
  return got?.key === key ? got.url : null;
}
