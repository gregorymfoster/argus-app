// Import: bring a folder or card into the Library as Shoots, follow the Import while it runs,
// and say how it ended. Live only; the demo Import is screens/Import.tsx's own.

import { call } from './backend';
import { errorText } from './errors';
import { chosenProvider, openShoot, store, stored, type ShootRow } from './live';

export interface ImportReport {
  shoot_id: number | null;
  shoot_name: string;
  found: number;
  imported: number;
  duplicates: number;
  failed: { file: string; error: string }[];
  total_ms: number;
}

/**
 * Import a folder (or just `files` in it) as a new Shoot and open it as soon as the engine
 * has made it, so Photos pop into the grid while the rest copy (Greg, like Lightroom). The
 * engine queues the cull itself when `cullAfter`, so leaving the page doesn't lose it.
 * Resolves with the report only when the Import ends before its Shoot could open (nothing
 * new, or an error).
 */
/**
 * Import a folder or card, then open the new Shoot as soon as its first Photo lands. With
 * `shoots` (a card split into Shoots), each is imported as its own Shoot, in order, and the
 * first one opens.
 */
export async function liveImport(folder: string, shoot: string | null, cullAfter: boolean, files?: string[], rawOnly = false, copy?: boolean, bytes?: number, auto = false, suggest = cullAfter, shoots?: { shoot_name: string; files: string[] }[], landOn = '#/cull', addTo?: number): Promise<ImportReport> {
  if (bytes) noteImportStarted(bytes, copy ?? true);
  const before = new Set((await call<ShootRow[]>('list_shoots')).map((s) => s.id));
  // Into an existing Shoot (`addTo`): all the files as one import, no split and no new name.
  const what = addTo != null ? { shoot_id: addTo, ...(files ? { files } : {}) } : shoots?.length ? { shoots } : { ...(shoot ? { shoot_name: shoot } : {}), ...(files ? { files } : {}) };
  await call('start_import', { folder, ...what, raw_only: rawOnly, cull: cullAfter, suggest, auto, provider: chosenProvider(), ...(copy != null ? { copy } : {}) });
  // The page reloads into the first Shoot, so a later failure is read after it ends (`watchImportEnd`).
  store(WATCH_KEY, '1');
  if (addTo != null) {
    showEveryPhoto();
    openShoot(String(addTo), landOn, { warmFirst: false });
    return new Promise(() => {});
  }
  // On fast cards 300 ms can be the whole copy. Look as soon as the
  // first preview can land, then back off for slow or disconnected cards.
  for (let delay = 40; ; delay = Math.min(300, delay * 2)) {
    await new Promise((r) => setTimeout(r, delay));
    const fresh = (await call<ShootRow[]>('list_shoots').catch(() => []))
      .filter((s) => !before.has(s.id) && s.photos > 0)
      .sort((a, b) => a.id - b.id)[0];
    if (fresh) {
      showEveryPhoto();
      openShoot(String(fresh.id), landOn, { warmFirst: false });
      return new Promise(() => {}); // the page reloads
    }
    const r = await call<{ running: boolean; report?: ImportReport; error?: string }>('import_result').catch(() => ({ running: true }) as { running: boolean; report?: ImportReport; error?: string });
    if (r.running) continue;
    if (r.error) {
      store(WATCH_KEY, '');
      throw new Error(r.error);
    }
    if (r.report?.shoot_id != null) {
      showEveryPhoto();
      openShoot(String(r.report.shoot_id), landOn, { warmFirst: false });
      return new Promise(() => {});
    }
    if (r.report) {
      store(WATCH_KEY, '');
      return r.report;
    }
  }
}

const WATCH_KEY = 'argus:import-watch';

/**
 * A just-imported Shoot opens showing every Photo. The grid's filters are remembered, so one
 * left on Picks made a finished Import read "No Picks yet" over 73 new Photos (Greg, 2026-11-27).
 */
export function showEveryPhoto() {
  try {
    for (const [key, v] of [['grid-filter', 'all'], ['grid-min-stars', '0'], ['grid-min-round', '0'], ['grid-ai-filter', 'any']]) localStorage.setItem(`argus-pref-${key}`, v);
  } catch {
    /* no storage: the filters were never remembered */
  }
}

/** How an Import this viewer started ended: what failed, and what the whole of it brought in. */
export interface ImportEnd {
  failed: { file: string; error: string }[];
  /** Null when the Import stopped on an error before it could count. */
  all: { shoots: number; found: number; imported: number; duplicates: number } | null;
}

/** "Imported 84 Photos into 3 Shoots", "Imported 12 Photos · 3 already in the Library". */
export function importDoneText(all: NonNullable<ImportEnd['all']>): string {
  const n = (count: number, word: string) => `${count.toLocaleString()} ${word}${count === 1 ? '' : 's'}`;
  if (all.imported === 0) return `Nothing new: all ${n(all.duplicates, 'Photo')} already in the Library`;
  const into = all.shoots > 1 ? ` into ${n(all.shoots, 'Shoot')}` : '';
  const dupes = all.duplicates > 0 ? ` · ${all.duplicates.toLocaleString()} already in the Library` : '';
  return `Imported ${n(all.imported, 'Photo')}${into}${dupes}`;
}

/** "16 photos couldn't be imported: damaged file … (DSC08300.ARW and 15 more)". */
export function importFailureText(failed: { file: string; error: string }[]): string {
  // A full disk stops the Import with one failure that says what to do (engine DISK_FULL).
  const full = failed.find((f) => f.error.startsWith("The Library's disk is full"));
  if (full) {
    const rest = failed.filter((f) => f !== full);
    return `${full.error}.${rest.length ? ` ${importFailureText(rest)}` : ''}`;
  }
  const n = failed.length;
  const more = n > 1 ? ` and ${n - 1} more` : '';
  return `${n} photo${n > 1 ? 's' : ''} couldn't be imported: ${errorText(failed[0].error)} (${failed[0].file.split('/').pop()}${more})`;
}

/**
 * Once an Import this viewer started has ended, how it ended (across every split Shoot), or
 * null. Resolves null at once when none is being watched; polls while it runs.
 */
export async function watchImportEnd(isLive: () => boolean): Promise<ImportEnd | null> {
  while (stored(WATCH_KEY) && isLive()) {
    const r = await call<{ running: boolean; report?: ImportReport & { all?: ImportEnd['all'] }; error?: string }>('import_result').catch(() => ({ running: true }) as { running: boolean; report?: ImportReport & { all?: ImportEnd['all'] }; error?: string });
    if (!r.running) {
      store(WATCH_KEY, '');
      if (r.error) return { failed: [{ file: 'Import', error: r.error }], all: null };
      return r.report ? { failed: r.report.failed, all: r.report.all ?? null } : null;
    }
    await new Promise((res) => setTimeout(res, 2000));
  }
  return null;
}

// How long an Import takes, learned from the last one on this Mac: seconds per byte of
// originals, copying or reading in place. Before any, Greg's Mac baseline (2026-10-18):
// 266 A7R V RAWs (about 16.8 GB) copied with previews in 3 min 48 s.
const RATE_KEY = 'argus:import-rate:';
const STARTED_KEY = 'argus:import-started';
const DEFAULT_RATE = { copy: 228 / 16.8e9, add: 90 / 16.8e9 };

/** Seconds an Import of `bytes` of originals should take. */
export function importSeconds(bytes: number, copy: boolean): number {
  const mode = copy ? 'copy' : 'add';
  return bytes * (Number(stored(RATE_KEY + mode)) || DEFAULT_RATE[mode]);
}

function noteImportStarted(bytes: number, copy: boolean) {
  store(STARTED_KEY, JSON.stringify({ bytes, copy, at: Date.now() }));
}

/** Bytes of originals the running Import reads, as the dialog estimated them, or null. */
export function importingBytes(): number | null {
  const raw = stored(STARTED_KEY);
  return raw ? (JSON.parse(raw) as { bytes: number }).bytes : null;
}

/** The Import this page followed has ended: remember how fast it went. */
export function noteImportFinished() {
  const raw = stored(STARTED_KEY);
  store(STARTED_KEY, '');
  if (!raw) return;
  const { bytes, copy, at } = JSON.parse(raw) as { bytes: number; copy: boolean; at: number };
  const took = (Date.now() - at) / 1000;
  if (bytes > 1e8 && took > 5) store(RATE_KEY + (copy ? 'copy' : 'add'), String(took / bytes));
}

/** The running Import's progress, if one is filling the open Shoot. */
export async function runningImport(): Promise<{ label: string; done: number; total: number; eta_s: number | null } | null> {
  const r = await call<{ tasks: { kind: string; label: string; done: number; total: number; eta_s: number | null }[] }>('progress').catch(() => null);
  // Auto on import runs right after the last Photo lands.
  const t = r?.tasks.find((t) => t.kind === 'import') ?? r?.tasks.find((t) => t.kind === 'auto');
  return t ? { ...t, label: t.kind === 'import' ? 'Importing · photos appear as they land' : t.label } : null;
}

/** A memory card: a mounted volume with a DCIM folder. */
export interface Card {
  name: string;
  path: string;
}

export interface ScannedPhoto {
  path: string;
  file_name: string;
  kind: string;
  bytes: number;
  captured_at: string | null;
  camera: string | null;
  imported: boolean;
  /** The camera's JPEG of the same frame (RAW+JPEG); the RAW is the Photo. */
  jpeg: string | null;
  /** Why the file can't be imported (a scrambled card file); such Photos are never in `Scan.new` or `shoots`. */
  damaged?: string;
}

/** A Shoot the engine proposes for a card's new photos (a Split at each long gap). */
export interface ScanShoot {
  name: string;
  first: string;
  last: string;
  count: number;
  gap_before_minutes: number | null;
  /** Indexes into `Scan.photos`, in capture order. */
  photos: number[];
}

export interface Scan {
  folder: string;
  photos: ScannedPhoto[];
  new: number;
  imported: number;
  /** Files that are damaged and not already imported. */
  damaged: number;
  shoots: ScanShoot[];
}

export interface NameSuggestion {
  name: string;
  by: 'ai' | 'date';
  note: string | null;
}

export interface ImportEstimate {
  photos: number;
  original_bytes: number;
  copy: boolean;
  copy_bytes: number;
  preview_bytes: number;
  needed_bytes: number;
  free_bytes: number;
}

export const estimateImport = (folder: string, files: string[], copy: boolean, rawOnly: boolean) => call<ImportEstimate>('estimate_import', { folder, files, copy, raw_only: rawOnly });

/** A Shoot name as it will be saved (`2026-10-18_Boat-Trip`), per the engine's naming rules. */
export const formatShootName = (title: string, capturedAt: string | null) =>
  call<{ shoot_name: string }>('shoot_name', { title, ...(capturedAt ? { captured_at: capturedAt } : {}) }).then((r) => r.shoot_name);

export const findCards = () => call<Card[]>('find_cards');
export const scanFolder = (folder: string) => call<Scan>('scan_folder', { folder });
export const thumbnail = (path: string) => call<{ images: string[] }>('thumbnail', { path, long_edge: 240 }).then((r) => r.images[0]);

/** Ask the default Provider to name a Shoot from a few of its photos, spread across it. */
export function suggestName(photos: ScannedPhoto[]): Promise<NameSuggestion> {
  const n = Math.min(4, photos.length);
  const paths = Array.from({ length: n }, (_, i) => photos[Math.floor(((i + 0.5) * photos.length) / n)].path);
  return call<NameSuggestion>('suggest_name', { paths, captured_at: photos.find((p) => p.captured_at)?.captured_at ?? null, provider: chosenProvider() });
}
