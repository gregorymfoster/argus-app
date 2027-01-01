// Export, laid out like Lightroom's Export dialog (Greg: follow modern Lightroom flows):
// presets down the left (built in, plus your own), then Location, File naming, Image and
// Metadata, and a footer saying how much, how long and how much room is left. Export then
// runs in the background with a progress toast and an ETA, so the dialog never blocks.
import { useSending, type Outcome, useExportPlan, useExportReview, writeExport, type ExportReview, type ExportScope } from '../data/exportRun';
import { useEffect, useState, useSyncExternalStore, type ReactNode } from 'react';
import { toast } from 'sonner';
import { useHotkeys } from '@/ui/hotkeys';
import { FolderOpen, Layers, Plus, X } from 'lucide-react';
import { LIVE } from '../data/live';
import { call, pickFolder } from '../data/backend';
import { BUILT_IN, ColorSpace, Corner, DEFAULT_MB, limited, savedPresets, summary, estimate, example, isCustom, exportSettings, rememberSettings, matches, pixelsOf, Preset, PRESET_KEYS, PRESETS_KEY, Settings, shootFolder, Size, write } from '../data/export';

import type { Photo } from '../domain/types';
import { SavedTray } from './Empty';
import { startWork } from '../data/work';
import { useGooglePhotos } from '../data/googlePhotos';
import { openSettings } from '../settings/Settings';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Slider } from '@/components/ui/slider';
import { Select } from '@/components/ui/select';
import { errorText } from '../data/errors';
import { useInDrive } from '../data/cloud';

function bytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${Math.round(n / 1e6)} MB`;
  return `${Math.max(1, Math.round(n / 1e3))} KB`;
}

function duration(secs: number): string {
  const s = Math.max(1, Math.ceil(secs));
  return s < 60 ? `${s} s` : `${Math.ceil(s / 60)} min`;
}

// The running export lives outside the dialog, so closing it doesn't stop anything.
interface Run {
  done: number;
  total: number;
  started: number;
  current?: string;
  failed: { file: string; error: string }[];
  /** The export disk filled up: the Export stopped there, and this says so (engine DISK_FULL). */
  full?: string;
  finished: boolean;
  cancelled: boolean;
  folder?: string;
  sending?: Outcome['sending'];
}

let run: Run | null = null;
let stop = false;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
const subscribe = (l: () => void) => (listeners.add(l), () => listeners.delete(l));
const useRun = () => useSyncExternalStore(subscribe, () => run);

/** What the finished Export says: how many went where, and what failed. */
function ExportDone({ r }: { r: Run }) {
  const pending = useSending(r.sending ?? []);
  const path = r.folder || 'Export folder';
  const folder = path.split('/').filter(Boolean).at(-1) ?? path;
  const ok = r.done - r.failed.length;
  return (
    <div className="export-toast" aria-live="polite">
      <div className="export-done faint" data-testid="export-status">
        {(r.cancelled || r.full || r.failed.length > 0) && <span>{r.cancelled || r.full ? 'Stopped. ' : ''}{ok} of {r.total} saved</span>}
        <span className="trunc" title={path} aria-label={path}>{folder}</span>
      </div>
      {pending.map((label) => <span key={label} title="See Work (⌘5) for delivery progress">{label}</span>)}
      {r.full && (
        <div style={{ fontSize: 11.5, color: 'var(--reject)' }} data-testid="export-full">
          {r.full}.
        </div>
      )}
      {r.failed.slice(0, 3).map((f) => (
        <div key={f.file} className="mono" style={{ fontSize: 11.5, color: 'var(--reject)' }}>
          {f.file}: {f.error}
        </div>
      ))}
      {r.failed.length > 3 && <div className="faint mono">and {r.failed.length - 3} more</div>}
    </div>
  );
}

/** The result, once it ends. While it runs it shows with the rest of the background work. */
function showDone() {
  const r = run!;
  const clean = !r.cancelled && !r.full && !r.failed.length && r.done > 0;
  const title = r.full ? 'The disk is full' : r.failed.length ? `${r.failed.length} ${r.failed.length === 1 ? 'file' : 'files'} failed`
    : r.cancelled ? 'Export stopped' : `${r.done} ${r.done === 1 ? 'file' : 'files'} saved`;
  const folder = r.folder;
  toast(title, {
    id: 'export',
    icon: clean ? <SavedTray /> : undefined,
    description: <ExportDone r={r} />,
    // A failure stays until it is read, as Import's does.
    duration: r.full || r.failed.length ? Infinity : 10000,
    closeButton: true,
    action: LIVE && folder ? { label: 'Show in Finder', onClick: () => void reveal(folder) } : undefined,
  });
}

async function reveal(folder: string) {
  try {
    await call('reveal', { path: folder });
  } catch (e) {
    toast(`Couldn't show the folder: ${errorText(e)}`, { id: 'export-reveal' });
  }
}

async function startExport(photos: Photo[], s: Settings, expected?: ExportReview, sequenceIds?: number[]) {
  if (run && !run.finished) return;
  stop = false;
  const total = photos.length;
  const r: Run = { done: 0, total, started: Date.now(), failed: [], finished: false, cancelled: false, folder: `${s.folder}${s.shootFolder ? `/${shootFolder()}` : ''}` };
  const update = () => {
    run = { ...r };
    emit();
  };
  const work = startWork({ id: 'export', kind: 'export', label: `Exporting ${total}`, total, stop: () => (stop = true) });
  update();
  toast.dismiss('export');
  try {
    const result = await writeExport(photos, s, expected, (done) => {
      r.done = done;
      r.current = photos[done]?.file;
      update();
      work.update({ done, detail: r.current });
    }, () => stop, sequenceIds);
    r.done = result.files.length + result.failed.filter((f) => !f.disk_full).length;
    r.cancelled = result.stopped;
    r.sending = result.sending;
    for (const f of result.failed) {
      if (f.disk_full) r.full = f.error;
      else r.failed.push({ file: photos.find((p) => Number(p.id) === f.photo_id)?.file ?? String(f.photo_id), error: f.error });
    }
    const path = result.files[0]?.path;
    if (path?.includes('/')) r.folder = path.slice(0, path.lastIndexOf('/'));
    if (LIVE && s.reveal && path) void reveal(r.folder!);
  } catch (e) {
    toast.error('Export could not finish', { id: 'export', description: errorText(e), duration: Infinity, closeButton: true });
    return;
  } finally {
    r.finished = true;
    r.current = undefined;
    update();
    work.end();
  }
  showDone();
}

/** Lightroom's Export with Previous: the last settings, straight to the background run. */
export function exportWithPrevious(photos: Photo[]) {
  if (!photos.length) return void toast('No Picks to export', { id: 'export' });
  void startExport(photos, exportSettings());
}

/** What Export mode (⌘4) puts around the same presets and settings. */
export interface ExportMode {
  /** Between the presets and the settings: the Photos that will go out. */
  middle: (changes?: Set<string>) => ReactNode;
  /** The screen's header, given the count, a one-line estimate and the export action. */
  head: (a: { n: number; start: () => void; running: boolean }) => ReactNode;
  /** The Photos to export (the mode's Picks, less any left out). */
  photos: Photo[];
  scope: ExportScope;
}

/** Export mode's body: presets, the Photos, and settings laid out on a screen. */
export function ExportModeBody({ mode }: { mode: ExportMode }) {
  const photos = mode.photos;
  const expected = useExportReview(photos, mode.scope);
  const [s, setS] = useState<Settings>(exportSettings);
  const [mine, setMine] = useState<Preset[]>(savedPresets);
  const [naming, setNaming] = useState<string | null>(null);
  const running = !!useRun() && !run?.finished;
  const plan = useExportPlan(photos, s, expected, running);
  const free = plan.free;
  const changes = plan.changes && new Set(plan.changes.map(String));
  const verifyOrExport = async () => {
    const checked = await plan.verify();
    if (!checked || !changes || !changes.size || !expected) return;
    if (checked.length !== changes.size || checked.some(id => !changes.has(String(id)))) {
      toast('The files changed. Review the updated selection.');
      return;
    }
    void startExport(photos.filter(p => changes.has(p.id)), s, expected, photos.map(p => Number(p.id)));
  };
  const google = useGooglePhotos();
  useEffect(() => {
    setS(exportSettings());
    setNaming(null);
  }, []);

  const set = (patch: Partial<Settings>) =>
    setS((cur) => {
      const next = { ...cur, ...patch };
      rememberSettings(next);
      return next;
    });
  const presets = [...BUILT_IN, ...mine];
  const current = presets.find((p) => matches(p, s))?.id ?? null;
  const savePreset = (label: string) => {
    const set: Partial<Settings> = {};
    for (const k of PRESET_KEYS) (set as Record<string, unknown>)[k] = s[k];
    const next = [...mine.filter((p) => p.label !== label), { id: `mine-${Date.now().toString(36)}`, label, set }];
    setMine(next);
    write(PRESETS_KEY, next);
    setNaming(null);
  };
  const removePreset = (id: string) => {
    const next = mine.filter((p) => p.id !== id);
    setMine(next);
    write(PRESETS_KEY, next);
  };

  const n = photos.length;
  // Summed over the actual Photos (portraits, crops, small JPEGs), not n times one guess.
  const ests = photos.map((p) => estimate(s, pixelsOf(p)));
  const est = { secs: ests.reduce((a, e) => a + e.secs, 0) };
  const total = s.format === 'original' || !n ? null : ests.reduce((a, e) => a + (e.bytes ?? 0), 0);
  const each = total != null && n ? total / n : null;
  const first = ests[0]?.out;
  // Cloud originals (ADR 0022) download from Google Drive before they export.
  const inDrive = useInDrive();
  const fromDrive = photos.filter((p) => inDrive(p.id)).length;
  const timing = plan.denoise ? `${plan.denoise} need${plan.denoise === 1 ? 's' : ''} Denoise`
    : fromDrive ? `${fromDrive} from Drive` : `about ${duration(est.secs)}`;
  const tight = total != null && free != null && total > free * 0.9;
  const where = `${s.folder}${s.shootFolder ? `/${shootFolder()}` : ''}`;
  const go = () => {
    if (!n || running) return;
    if (!expected) return void toast.error('Check the saved selection before exporting.');
    void startExport(photos, s, expected);
  };

  const presetsNav = (
          <nav className="ex-presets" aria-label="Presets">
            <span className="cap">Presets</span>
            {presets.map((p) => (
              <button key={p.id} className={p.id === current ? 'on' : ''} aria-pressed={p.id === current} onClick={() => set(p.set)}>
                <Layers size={12} />
                <span className="grow" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {p.label}
                </span>
                {p.id.startsWith('mine-') && (
                  <X
                    size={11}
                    aria-label={`Delete ${p.label}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      removePreset(p.id);
                    }}
                  />
                )}
              </button>
            ))}
            <span className="grow" />
            {naming != null ? (
              <form
                className="row"
                style={{ gap: 4, padding: '0 4px' }}
                onSubmit={(e) => {
                  e.preventDefault();
                  if (naming.trim()) savePreset(naming.trim());
                }}
              >
                <input className="ex-path" autoFocus value={naming} placeholder="Preset name" onChange={(e) => setNaming(e.target.value)} onKeyDown={(e) => e.key === 'Escape' && (e.stopPropagation(), setNaming(null))} aria-label="Preset name" />
              </form>
            ) : (
              <button onClick={() => setNaming('')} disabled={!!current}>
                <Plus size={12} /> Save as preset
              </button>
            )}
          </nav>
  );
  const settingsForm = (

          <fieldset className="ex-form">
            <section className="ex-sec">
              <h3>Location</h3>
              <div className="ex-row">
                <span className="k">Folder</span>
                <span className="ex-path ex-path-tail mono" title={where}>
                  {`\u200E${where}\u200E`}
                </span>
                <Button
                  size="sm"
                  onClick={async () => {
                    const dir = await pickFolder('Export to…');
                    if (dir) set({ folder: dir });
                  }}
                >
                  <FolderOpen size={12} /> Choose…
                </Button>
              </div>
              <label className="ex-row">
                <span className="k" />
                <Checkbox checked={s.shootFolder} onCheckedChange={(c) => set({ shootFolder: c === true })} />
                Put in a folder named after the Shoot
              </label>
              {LIVE && (
                <label className="ex-row">
                  <span className="k" />
                  <Checkbox checked={s.reveal} onCheckedChange={(c) => set({ reveal: c === true })} />
                  Open in Finder when done
                </label>
              )}
              {plan.available && (
                <div className="ex-row" aria-live="polite">
                  <Button size="sm" variant="outline" onClick={() => void verifyOrExport()} disabled={plan.checking} data-testid="export-changes">
                    {plan.checking ? 'Checking files…' : changes?.size ? `Export ${changes.size} ${changes.size === 1 ? 'change' : 'changes'}` : 'Check for changes'}
                  </Button>
                  {changes && <span className="ex-note">{changes.size ? 'Writes new copies' : 'All files match'}</span>}
                </div>
              )}
            </section>

            {s.format !== 'original' && (
              <section className="ex-sec" data-testid="export-send-to">
                <h3>Send to</h3>
                <div className="ex-row">
                  <span className="k">Apps</span>
                  <label className="ex-app">
                    <Checkbox checked={s.addToPhotos} onCheckedChange={(c) => set({ addToPhotos: c === true })} data-testid="export-to-photos" />
                    Apple Photos
                  </label>
                  <label className="ex-app">
                    <Checkbox
                      checked={s.toGoogle}
                      onCheckedChange={(c) => {
                        set({ toGoogle: c === true });
                        if (c === true && !google?.connected) openSettings('export');
                      }}
                      data-testid="export-to-google"
                    />
                    Google Photos
                  </label>
                </div>
                {(s.addToPhotos || s.toGoogle) && (
                  <div className="ex-row">
                    <span className="k" />
                    {s.toGoogle && google && !google.connected ? (
                      <span className="ex-note trunc">
                        Google Photos isn't connected.{' '}
                        <button className="ex-link" onClick={() => openSettings('export')}>
                          Connect in Settings
                        </button>
                      </span>
                    ) : (
                      <span className="ex-note trunc" title={shootFolder()}>
                        Into the album <span className="mono">{shootFolder()}</span>, in the background
                      </span>
                    )}
                  </div>
                )}
              </section>
            )}

            <details className="ex-details">
              <summary data-testid="export-details">File settings · {summary(s)}</summary>
            <section className="ex-sec">
              <h3>File naming</h3>
              <div className="ex-row">
                <span className="k">Name</span>
                <Select
                  label="File naming"
                  value={s.naming}
                  onValueChange={(naming) => set({ naming })}
                  items={[
                    { value: 'shoot', label: 'Shoot_Original' },
                    { value: 'sequence', label: 'Shoot_Number' },
                    { value: 'original', label: 'Original' },
                  ]}
                  className="w-[180px] shrink-0"
                />
              </div>
              {photos[0] && (
                <div className="ex-row">
                  <span className="k" />
                  <span className="ex-example mono faint" data-testid="export-example" title={example(s, photos[0].file, n)}>
                    {example(s, photos[0].file, n)}
                  </span>
                </div>
              )}
            </section>

            <section className="ex-sec">
              <h3>Image</h3>
              <div className="ex-row">
                <span className="k">Format</span>
                <Select
                  label="Format"
                  value={s.format}
                  onValueChange={(format) => set({ format })}
                  items={[
                    { value: 'jpeg', label: 'JPEG' },
                    { value: 'heic', label: 'HEIC' },
                    { value: 'tiff', label: 'TIFF' },
                    { value: 'original', label: 'Original + XMP' },
                  ]}
                  className="w-[140px]"
                />
                {s.format === 'tiff' && <span className="v-chip">sRGB</span>}
              </div>
              {(s.format === 'jpeg' || s.format === 'heic') && (
                <div className="ex-row">
                  <span className="k">Color</span>
                  <Select
                    label="Color space"
                    value={s.colorSpace}
                    onValueChange={(colorSpace) => set({ colorSpace: colorSpace as ColorSpace })}
                    items={[
                      { value: 'srgb', label: 'sRGB' },
                      { value: 'display_p3', label: 'Display P3' },
                    ]}
                    className="w-[140px] shrink-0"
                  />
                  <span className="ex-note trunc">{s.colorSpace === 'srgb' ? 'Safe everywhere' : 'Wider color on Apple screens'}</span>
                </div>
              )}
              {s.format === 'jpeg' && (
                <div className="ex-row">
                  <span className="k">File size</span>
                  <label className="ex-row shrink-0">
                    <Checkbox data-testid="export-limit-size" checked={limited(s)} onCheckedChange={(c) => set({ maxMb: c === true ? DEFAULT_MB : 0 })} />
                    Limit to
                  </label>
                  <input
                    className="ex-path ex-num mono"
                    style={{ width: 56 }}
                    type="number"
                    min={1}
                    max={500}
                    step={1}
                    key={limited(s) ? 'on' : 'off'}
                    defaultValue={s.maxMb || DEFAULT_MB}
                    disabled={!limited(s)}
                    aria-label="Most megabytes a file may take"
                    data-testid="export-max-mb"
                    onChange={(e) => {
                      const v = Number(e.target.value);
                      if (v >= 1 && v <= 500) set({ maxMb: v });
                    }}
                  />
                  <span className="ex-note trunc">{limited(s) ? 'MB, as good as fits' : 'MB'}</span>
                </div>
              )}
              {(s.format === 'heic' || (s.format === 'jpeg' && !limited(s))) && (
                <div className="ex-row">
                  <span className="k">Quality</span>
                  <Slider className="export-quality" style={{ width: 220 }} min={50} max={100} step={1} value={[s.quality]} onValueChange={([q]) => set({ quality: q })} aria-label="Quality" />
                  <span className="mono" style={{ width: 28, textAlign: 'right' }}>
                    {s.quality}
                  </span>
                </div>
              )}
              {s.format !== 'original' ? (
                <div className="ex-row">
                  <span className="k">Size</span>
                  <Select
                    label="Size"
                    value={isCustom(s.size) ? 'custom' : s.size}
                    onValueChange={(size) => set({ size: size === 'custom' ? (`${s.customEdge}` as Size) : (size as Size) })}
                    items={[
                      { value: 'full', label: 'Full size' },
                      { value: '7680', label: 'Long edge 7680 px (8K)' },
                      { value: '4096', label: 'Long edge 4096 px' },
                      { value: '2048', label: 'Long edge 2048 px' },
                      { value: '1080', label: 'Long edge 1080 px' },
                      { value: 'short-1080', label: 'Short edge 1080 px' },
                      { value: 'mp-12', label: '12 megapixels' },
                      { value: 'custom', label: 'Custom long edge…' },
                    ]}
                    className="w-[180px] shrink-0"
                  />
                </div>
              ) : null}
              {s.format !== 'original' && isCustom(s.size) ? (
                <div className="ex-row">
                  <span className="k">Long edge</span>
                  <input
                    className="ex-path ex-num mono"
                    type="number"
                    min={64}
                    max={20000}
                    step={1}
                    defaultValue={s.customEdge}
                    aria-label="Custom long edge in pixels"
                    data-testid="export-custom-edge"
                    onChange={(e) => {
                      const v = Math.round(Number(e.target.value));
                      if (v >= 64 && v <= 20000) set({ size: `${v}` as Size, customEdge: v });
                    }}
                  />
                  <span className="ex-note">px, never upscaled</span>
                </div>
              ) : null}
              {s.format !== 'original' ? (
                <div className="ex-row">
                  <span className="k">Sharpen</span>
                  <Select
                    label="Output sharpening"
                    value={s.sharpen}
                    onValueChange={(sharpen) => set({ sharpen })}
                    items={[
                      { value: 'off', label: 'Off' },
                      { value: 'low', label: 'Screen, low' },
                      { value: 'standard', label: 'Screen, standard' },
                      { value: 'high', label: 'Screen, high' },
                    ]}
                    className="w-[180px]"
                  />
                </div>
              ) : (
                <div className="ex-row">
                  <span className="k" />
                  <span className="ex-note">The untouched original plus an XMP sidecar with its edits and Rejects, which Lightroom reads when it imports the folder.</span>
                </div>
              )}
            </section>

            {s.format !== 'original' && (
              <section className="ex-sec" data-testid="export-watermark">
                <h3>Watermark</h3>
                <label className="ex-row">
                  <span className="k" />
                  <Checkbox checked={s.watermark.on} onCheckedChange={(c) => set({ watermark: { ...s.watermark, on: c === true } })} data-testid="export-watermark-on" />
                  Add a watermark
                </label>
                {s.watermark.on && (
                  <>
                    <div className="ex-row">
                      <span className="k">Text</span>
                      <input className="ex-path" value={s.watermark.text} placeholder="© Your Name" aria-label="Watermark text" data-testid="export-watermark-text" onChange={(e) => set({ watermark: { ...s.watermark, text: e.target.value } })} />
                    </div>
                    <div className="ex-row">
                      <span className="k">Place</span>
                      <Select
                        label="Watermark place"
                        value={s.watermark.corner}
                        onValueChange={(corner) => set({ watermark: { ...s.watermark, corner: corner as Corner } })}
                        items={[
                          { value: 'bottom_right', label: 'Bottom right' },
                          { value: 'bottom_left', label: 'Bottom left' },
                          { value: 'top_right', label: 'Top right' },
                          { value: 'top_left', label: 'Top left' },
                          { value: 'center', label: 'Center' },
                        ]}
                        className="w-[140px] shrink-0"
                      />
                    </div>
                    <div className="ex-row">
                      <span className="k">Size</span>
                      <Slider style={{ width: 160 }} min={1} max={10} step={0.5} value={[s.watermark.size]} onValueChange={([v]) => set({ watermark: { ...s.watermark, size: v } })} aria-label="Watermark size" />
                      <span className="mono ex-note">{s.watermark.size}%</span>
                    </div>
                    <div className="ex-row">
                      <span className="k">Opacity</span>
                      <Slider style={{ width: 160 }} min={10} max={100} step={5} value={[Math.round(s.watermark.opacity * 100)]} onValueChange={([v]) => set({ watermark: { ...s.watermark, opacity: v / 100 } })} aria-label="Watermark opacity" />
                      <span className="mono ex-note">{Math.round(s.watermark.opacity * 100)}%</span>
                    </div>
                  </>
                )}
              </section>
            )}

            <section className="ex-sec">
              <h3>Metadata</h3>
              {s.format === 'original' ? (
                <div className="ex-row">
                  <span className="k">Include</span>
                  <span>Everything the camera wrote (the original is copied untouched)</span>
                </div>
              ) : (
                <>
                  <div className="ex-row">
                    <span className="k">Include</span>
                    <span>Camera, lens, capture time, Keywords and caption</span>
                  </div>
                  <label className="ex-row">
                    <span className="k" />
                    <Checkbox checked={s.removeLocation} onCheckedChange={(c) => set({ removeLocation: c === true })} data-testid="export-remove-location" />
                    Remove location
                  </label>
                </>
              )}
            </section>

            </details>
            {s.format !== 'original' && (s.watermark.on || !s.removeLocation) && (
              <div className="ex-sec ex-note">
                {[s.watermark.on && s.watermark.text.trim() ? 'Watermark on' : '', !s.removeLocation ? 'Includes location' : ''].filter(Boolean).join(' · ')}
              </div>
            )}
            {mode && (
            <section className="ex-sec" data-testid="export-estimate">
              <h3>Estimate</h3>
              {s.format !== 'original' && first && (
                <div className="ex-row">
                  <span className="k">Each file</span>
                  <span className="mono">
                    {n > 1 && ests.some((e) => e.out[0] !== first[0] || e.out[1] !== first[1]) ? 'up to ' : ''}
                    {Math.max(...ests.map((e) => Math.max(...e.out)))} px{each != null ? ` · about ${bytes(each)}` : ''}
                  </span>
                </div>
              )}
              <div className="ex-row">
                <span className="k">All {n}</span>
                <span className="mono">
                  {total != null ? `about ${bytes(total)} · ` : ''}{timing}
                </span>
              </div>
              {fromDrive > 0 && (
                <div className="ex-row" data-testid="export-from-drive">
                  <span className="k">From Drive</span>
                  <span className="ex-note">{fromDrive.toLocaleString()} {fromDrive === 1 ? 'original downloads' : 'originals download'} from Google Drive first</span>
                </div>
              )}
              {free != null && (
                <div className="ex-row">
                  <span className="k">Free space</span>
                  <span className="mono" style={tight ? { color: 'var(--reject)' } : undefined}>
                    {bytes(free)}
                    {tight ? ' · not enough room' : ''}
                  </span>
                </div>
              )}
            </section>
            )}
          </fieldset>
  );
  useHotkeys('mod+enter', () => go(), { preventDefault: true, enableOnFormTags: true }, [n, running, s, photos]);
  return (
    <div className="export-v2 export-mode" data-testid="export-mode">
      {mode.head({ n, start: go, running })}
      <div className="ex-body">
        {presetsNav}
        {mode.middle(changes)}
        {settingsForm}
      </div>
    </div>
  );
}
