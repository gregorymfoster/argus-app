/// <reference types="vite/client" />
// Usage, error and session-replay reporting (ADR 0018), behind one small interface so screens
// never import PostHog. Only the released Mac app reports: the browser prototype, `just app`
// dev builds and every scripted check (WebDriver) get the no-op, so tests and screenshots never
// spend the free tier. The person can turn it off in Settings › General.

import { toast } from 'sonner';
import { APP, commandEvent, contextFrom, finishedJobs, resultEvent, screenOf, scrub, type ArgusEvent, type JobRow, type Scalar, type Screen } from './events';

export interface Analytics {
  screen(screen: Screen): void;
  track(event: ArgusEvent): void;
  /** A handled failure, with where it happened (an engine command, a screen). */
  error(error: unknown, context: string): void;
  /** Properties sent with every later event (Library size, Provider, Compute level). */
  register(props: Record<string, Scalar>): void;
  /** Stop or resume sending, remembered across launches. */
  setSharing(on: boolean): void;
}

export const noopAnalytics: Analytics = { screen() {}, track() {}, error() {}, register() {}, setSharing() {} };

let current: Analytics = noopAnalytics;
export const analytics = (): Analytics => current;

const SHARE_KEY = 'argus.share-usage';

/** Whether the person lets Argus send usage and crash reports. On unless they turned it off. */
export function sharingUsage(): boolean {
  try {
    return localStorage.getItem(SHARE_KEY) !== 'off';
  } catch {
    return true;
  }
}

export function setSharingUsage(on: boolean) {
  try {
    localStorage.setItem(SHARE_KEY, on ? 'on' : 'off');
  } catch {
    // Private storage: the choice holds until quit.
  }
  current.setSharing(on);
}

/** Whether this build reports at all: the released app only, never a check or the prototype. */
export const reports = (inApp: boolean): boolean => inApp && import.meta.env.PROD && !navigator.webdriver;

const opened = Date.now();
const seenJobs = new Set<number>();

/**
 * Report an engine call: the person's action (events.ts allowlist), its outcome when the result
 * is one (an Import's report, an AI cull's counts), jobs that finished, and context for later events.
 */
export function trackCommand(command: string, args: Record<string, unknown>, ok: boolean, ms: number, result?: unknown) {
  if (current === noopAnalytics) return;
  const e = commandEvent(command, args, ok, ms);
  if (e) current.track(e);
  if (!ok) return;
  const outcome = resultEvent(command, result);
  if (outcome) current.track(outcome);
  if (command === 'list_jobs' && Array.isArray(result)) for (const j of finishedJobs(result as JobRow[], seenJobs, opened)) current.track(j);
  const context = contextFrom(command, args, result);
  if (context) current.register(context);
}

/** Once, when the first screen has drawn: how long launch took and whether a Library opened. */
let ready: ArgusEvent | null = null;
export function trackReady(props: { library: boolean; first_run: boolean }) {
  if (ready) return;
  ready = { name: 'app_ready', props: { ...props, launch_ms: Math.round(performance.now()) } };
  // PostHog may still be loading; startAnalytics sends it then.
  if (current !== noopAnalytics) current.track(ready);
}

/**
 * Start reporting, once, at launch. Loads PostHog only when this build reports, so the
 * prototype never downloads it. A failure to start leaves the no-op in place.
 */
export async function startAnalytics(inApp: boolean, version: () => Promise<string>, listJobs: () => Promise<unknown>) {
  if (!reports(inApp)) return;
  try {
    const { posthogAnalytics } = await import('./posthog');
    current = posthogAnalytics({ app: APP, version: await version().catch(() => 'unknown'), sharing: sharingUsage() });
  } catch (e) {
    console.warn('analytics: not started', e);
    return;
  }
  // Every error the person is shown, with paths and names scrubbed: what went wrong from their side.
  const shown = toast.error;
  toast.error = ((message: unknown, data?: unknown) => {
    current.track({ name: 'error_shown', props: { message: scrub(typeof message === 'string' ? message : 'non-text error') } });
    return (shown as (m: unknown, d?: unknown) => string | number)(message, data);
  }) as typeof toast.error;
  // Background jobs (AI culls, Suggestions, previews) end while nobody watches: look once a
  // minute, an engine read that costs PostHog nothing unless a job ended.
  const poll = () => void listJobs().catch(() => {});
  setInterval(poll, 60_000);
  setTimeout(poll, 5_000);
  if (ready) current.track(ready);
  const onRoute = () => current.screen(screenOf(location.hash));
  window.addEventListener('hashchange', onRoute);
  onRoute();
  window.addEventListener('argus:settings', (e) => {
    const section = (e as CustomEvent<string | undefined>).detail;
    current.track({ name: 'settings_opened', props: { section: typeof section === 'string' && /^[a-z-]{1,24}$/.test(section) ? section : 'general' } });
  });
  // A call the engine never answers is a bug worth seeing even if nothing threw.
  window.addEventListener('argus:slow-call', (e) => {
    const d = (e as CustomEvent<{ command: string; stalled: boolean; done: boolean; ms: number }>).detail;
    if (d.done && d.ms >= 10_000) current.track({ name: 'slow_engine_call', props: { command: d.command, stalled: d.stalled, ms: Math.round(d.ms) } });
  });
}
