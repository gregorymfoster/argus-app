// What Argus tells PostHog, as pure data (ADR 0018). No imports, so `node --test` runs it as is
// (scripts/analytics-events.test.mjs).
//
// Two rules keep this safe and inside PostHog's free tier:
// - Only what is listed here is sent. Reads (photos, previews, progress polls) are never events,
//   and an engine command missing from ACTIONS sends nothing.
// - Properties are counts, booleans and small fixed words. Never a path, file or Shoot name, a
//   Keyword, a caption, an API key or anything from a photo.

export const APP = 'argus';

/** The screens, in the glossary's words. Settings is a dialog over them, sent as `settings_opened`. */
export type Screen = 'import' | 'library' | 'loupe' | 'cull' | 'round' | 'export' | 'work' | 'edit' | 'people';

/** The screen a location hash shows, matching router.ts (`#/cull` is the Library grid, `#/moments` Cull mode). */
export function screenOf(hash: string): Screen {
  const [, name, arg] = hash.replace(/^#/, '').split('/');
  switch (name) {
    case 'cull':
    case 'library':
      return 'library';
    case 'moments':
    case 'bursts':
      return 'cull';
    case 'round':
      return Number(arg) > 1 ? 'round' : 'import';
    case 'loupe':
    case 'edit':
      return arg ? name : 'import';
    // Old links: Compare opens Cull's Survey now, the Look screen the grid (2026-11-29).
    case 'compare':
      return arg ? 'cull' : 'import';
    case 'look':
      return 'library';
    case 'people':
    case 'export':
    case 'work':
    case 'import':
      return name;
    default:
      return 'import';
  }
}

export type Scalar = string | number | boolean;
export type ArgusEvent = { name: string; props: Record<string, Scalar> };

type Args = Record<string, unknown>;
type Pick = (a: Args) => Record<string, Scalar>;

const len = (v: unknown): number | undefined => (Array.isArray(v) ? v.length : undefined);
const bool = (v: unknown): boolean | undefined => (typeof v === 'boolean' ? v : undefined);
const num = (v: unknown): number | undefined => (typeof v === 'number' && Number.isFinite(v) ? v : undefined);
/** A word from a fixed set, or nothing: free text never leaves through here. */
const oneOf =
  (...words: string[]) =>
  (v: unknown): string | undefined =>
    typeof v === 'string' && words.includes(v) ? v : undefined;

const verdict = oneOf('pick', 'reject', 'unflagged');
const provider = oneOf('ollama', 'claude-code', 'claude-api');
const compute = oneOf('gentle', 'balanced', 'full');

function clean(o: Record<string, Scalar | undefined>): Record<string, Scalar> {
  const out: Record<string, Scalar> = {};
  for (const [k, v] of Object.entries(o)) if (v !== undefined) out[k] = v;
  return out;
}

/** How many Photos a command touches, from whichever id list it carries. */
const photos: Pick = (a) => clean({ photos: len(a.photo_ids) ?? len(a.ids) ?? (num(a.photo_id) !== undefined ? 1 : undefined) });

/**
 * The engine commands worth an event: what the person does, never what the screen reads.
 * Event names are past-tense product actions; the command rides along as `command`.
 */
const ACTIONS: Record<string, { event: string; props?: Pick }> = {
  // Import
  start_import: { event: 'import_started', props: (a) => clean({ copy: bool(a.copy), raw_only: bool(a.raw_only), cull: bool(a.cull), suggest: bool(a.suggest), auto: bool(a.auto), provider: provider(a.provider) }) },
  cancel_import: { event: 'import_cancelled' },
  // Cull
  flag: { event: 'photos_flagged', props: (a) => clean({ ...photos(a), verdict: verdict(a.verdict) }) },
  rate: { event: 'photos_rated', props: (a) => clean({ ...photos(a), stars: num(a.stars) }) },
  cull_shoot: { event: 'ai_cull_started', props: (a) => clean({ provider: provider(a.provider) }) },
  rerate_shoot: { event: 'ai_rerate_started' },
  mark_pass: { event: 'round_marked' },
  set_stacks: { event: 'stacks_changed' },
  // Edit
  edit: { event: 'photo_edited', props: photos },
  suggest_edits: { event: 'ai_edits_requested', props: (a) => clean({ ...photos(a), provider: provider(a.provider) }) },
  rank_presets: { event: 'looks_ranked', props: (a) => clean({ refresh: bool(a.refresh), provider: provider(a.provider) }) },
  sync_to_look: { event: 'look_synced', props: (a) => clean({ dry_run: bool(a.dry_run) }) },
  save_preset: { event: 'preset_saved' },
  undo_batch: { event: 'undo', props: photos },
  as_person: { event: 'tool_run', props: (a) => clean({ tool: typeof a.tool === 'string' && /^[a-z_]{1,40}$/.test(a.tool) ? a.tool : undefined }) },
  // Organize
  set_keywords: { event: 'keywords_set', props: photos },
  set_caption: { event: 'caption_set', props: photos },
  rename_shoot: { event: 'shoot_renamed' },
  move_photos: { event: 'photos_moved', props: photos },
  merge_shoots: { event: 'shoots_merged', props: (a) => clean({ shoots: len(a.shoot_ids), renamed: bool(a.name) }) },
  remove_photos: { event: 'photos_removed', props: (a) => clean({ ...photos(a), shoots: len(a.shoot_ids), delete_originals: bool(a.delete_originals) }) },
  restore_removed: { event: 'photos_restored' },
  save_album: { event: 'album_saved' },
  name_faces: { event: 'faces_named', props: (a) => clean({ faces: len(a.faces) }) },
  rename_person: { event: 'person_renamed' },
  hide_faces: { event: 'faces_hidden', props: (a) => clean({ faces: len(a.faces), unhide: bool(a.unhide) }) },
  // Export and backup
  start_run: { event: 'run_started', props: (a) => clean({ kind: oneOf('export', 'import', 'backup')(a.kind), photos: len((a.args as Args | undefined)?.photo_ids) }) },
  send_to_photos: { event: 'sent_to_photos', props: (a) => clean({ photos: len(a.paths), to: oneOf('apple_photos', 'google_photos')(a.to) }) },
  run_backup: { event: 'backup_started' },
  // Work and settings
  set_queue: { event: 'queue_changed', props: (a) => clean({ paused: bool(a.paused), compute: compute(a.compute), run_now: bool(a.run_now), run_anyway: bool(a.run_anyway), overnight: bool(a.overnight), idle_only: bool(a.idle_only), run_on_battery: bool(a.run_on_battery), idle_boost_min: num(a.idle_boost_min) }) },
  retry_failed: { event: 'queue_retried' },
  reorder_jobs: { event: 'queue_reordered' },
  set_model: { event: 'model_chosen' },
  set_api_key: { event: 'api_key_set' },
  open_library: { event: 'library_opened' },
  move_library: { event: 'library_moved' },
  google_photos_connect: { event: 'google_photos_connected' },
  google_photos_disconnect: { event: 'google_photos_disconnected' },
  usage_log: { event: 'training_data_changed', props: (a) => clean({ recording: bool(a.recording), clear: bool(a.clear) }) },
};

const READS_WHEN_EMPTY = new Set(['usage_log', 'set_queue']);

/** The event for an engine command the person ran, or null for reads and unknown commands. */
export function commandEvent(command: string, args: Args, ok: boolean, ms: number): ArgusEvent | null {
  const action = Object.hasOwn(ACTIONS, command) ? ACTIONS[command] : undefined;
  if (!action) return null;
  // usage_log and set_queue with no arguments only read.
  if (READS_WHEN_EMPTY.has(command) && Object.keys(args).length === 0) return null;
  return { name: action.event, props: { ...(action.props?.(args) ?? {}), command, ok, ms: Math.round(ms) } };
}

/** Every command that has an event, for the test that keeps reads out. */
export const TRACKED_COMMANDS: readonly string[] = Object.keys(ACTIONS);

// ── Outcomes ────────────────────────────────────────────────────────────────────────────────
// What happened after the person acted: how an Import, AI cull or export came out, and every
// background job that finished. These are what product debugging needs most (did the cull keep
// what Greg kept? how long did Import take per Photo?), and they are few: one per run.

const obj = (v: unknown): Args | undefined => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Args) : undefined);
const secs = (ms: unknown): number | undefined => (num(ms) !== undefined ? Math.round((ms as number) / 100) / 10 : undefined);
const word = (v: unknown): string | undefined => (typeof v === 'string' && /^[a-z][a-z0-9_-]{0,39}$/.test(v) ? v : undefined);

/** The event for what a command returned, when the result is an outcome worth keeping. */
export function resultEvent(command: string, result: unknown): ArgusEvent | null {
  const r = obj(result);
  if (!r) return null;
  if (command === 'import_result') {
    // Polled while the Import runs; only the final report is an outcome.
    const rep = obj(r.report);
    if (r.running !== false || !rep) return r.running === false && typeof r.error === 'string' ? { name: 'import_finished', props: { ok: false } } : null;
    const imported = num(rep.imported) ?? 0;
    const ms = num(rep.total_ms);
    return { name: 'import_finished', props: clean({ ok: true, found: num(rep.found), imported, duplicates: num(rep.duplicates), failed: len(rep.failed), seconds: secs(ms), ms_per_photo: ms !== undefined && imported > 0 ? Math.round(ms / imported) : undefined }) };
  }
  if (command === 'cull_shoot') {
    const stars = Array.isArray(r.stars) ? (r.stars as unknown[]) : [];
    return { name: 'ai_cull_finished', props: clean({ picks: num(r.picks), rejects: num(r.rejects), unflagged: num(r.unflagged), stacks: num(r.stacks), rated: num(r.rated), kept_person_verdicts: num(r.kept_person_verdicts), kept_person_ratings: num(r.kept_person_ratings), ...Object.fromEntries(stars.slice(1, 6).map((n, i) => [`stars_${i + 1}`, num(n)])) }) };
  }
  if (command === 'export_photos') {
    const failed = len(r.failed) ?? 0;
    // One per exported Photo would spend the quota on a big export; only a failure is news.
    return failed ? { name: 'export_failed', props: clean({ failed, exported: len(r.exported) }) } : null;
  }
  return null;
}

/** A background job as `list_jobs` returns it (engine queue). */
export type JobRow = { id: number; kind?: unknown; status?: unknown; done?: unknown; total?: unknown; created_at?: unknown; started_at?: unknown; finished_at?: unknown; error?: unknown; interrupted?: unknown };

const at = (v: unknown): number | undefined => (typeof v === 'string' && !Number.isNaN(Date.parse(v)) ? Date.parse(v) : undefined);

/**
 * `job_finished` for each job that ended after `since` (ms) and isn't in `seen`, which it then
 * adds to. Jobs that ended before the app opened are history, not news.
 */
export function finishedJobs(jobs: readonly JobRow[], seen: Set<number>, since: number): ArgusEvent[] {
  const out: ArgusEvent[] = [];
  for (const j of jobs) {
    const status = oneOf('done', 'failed', 'cancelled')(j.status);
    const end = at(j.finished_at);
    if (!status || end === undefined || seen.has(j.id)) continue;
    seen.add(j.id);
    if (end < since) continue;
    const start = at(j.started_at);
    const created = at(j.created_at);
    out.push({
      name: 'job_finished',
      props: clean({
        kind: word(j.kind) ?? 'other',
        status,
        done: num(j.done),
        total: num(j.total),
        run_seconds: start !== undefined ? Math.round((end - start) / 1000) : undefined,
        wait_seconds: start !== undefined && created !== undefined ? Math.round((start - created) / 1000) : undefined,
        had_error: typeof j.error === 'string' && j.error.length > 0,
        resumed: j.interrupted != null,
      }),
    });
  }
  return out;
}

/** Super properties a read reveals about where the person is, sent with every later event. */
export function contextFrom(command: string, args: Args, result: unknown): Record<string, Scalar> | null {
  if (command === 'list_shoots' && Array.isArray(result)) return { library_shoots: result.length, library_photos: result.reduce((n: number, s) => n + (num(obj(s)?.photos) ?? 0), 0) };
  if (command === 'photos' && Array.isArray(result) && (args.shoot_id !== undefined || args.shoot !== undefined)) return { shoot_photos: result.length };
  const r = obj(result);
  if (command === 'providers' && r) return clean({ provider: provider(r.default) ?? 'other' });
  if (command === 'set_queue' && r) return clean({ compute: compute(r.compute) });
  return null;
}

/** An error message with paths and quoted names taken out, so an error report never holds a file or Shoot name. */
export function scrub(message: string): string {
  return message
    .replace(/(?:[A-Za-z]:)?(?:~|\.{1,2})?(?:[\\/][^\s'"`:,;()]+)+/g, '<path>')
    .replace(/(["'`‘“])[^"'`’”]{1,200}(["'`’”])/g, '$1…$2')
    .slice(0, 300);
}
