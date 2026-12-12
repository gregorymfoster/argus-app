// Settings › Storage and backup › Space on this Mac: which originals stay on the Mac once a
// Google Drive place holds them (ADR 0022), like Lightroom's local storage. Mockup approved
// by Greg 2026-12-12 (artifact "Originals in Drive mockup", screen 1).

import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Slider } from '@/components/ui/slider';
import { bytes } from '../data/libraries';
import { LIMITS, downloadOriginals, freeUpSpace, setKeepOriginals, useCloudSummary, type Keep } from '../data/cloud';
import { Seg } from '../ui/kit';
import { errorText } from '../data/errors';

const GB = 1e9;
type Mode = Keep['keep'];
const MODES: { value: Mode; label: string; title: string }[] = [
  { value: 'all', label: 'Keep all', title: 'Every original stays on this Mac' },
  { value: 'limit', label: 'Up to a limit', title: 'The originals you used most recently stay; the rest live only in Drive' },
  { value: 'previews', label: 'Only previews', title: 'Every original Drive holds leaves this Mac' },
];
const fail = (e: unknown) => toast(errorText(e), { id: 'argus' });

/** `hasDrive`: a Google Drive place copies originals. Without one, this says how to start. */
export function SpaceOnMac({ hasDrive, onChange }: { hasDrive: boolean; onChange: () => void }) {
  const { cloud: c, changed } = useCloudSummary();
  if (!c) return null;
  const mode = c.keep.keep;
  const limitGb = c.keep.keep === 'limit' ? Math.round(c.keep.limit_bytes / GB) : 20;
  const stop = Math.max(0, LIMITS.findIndex((g) => g >= limitGb));
  const set = (k: Keep) =>
    void setKeepOriginals(k).then((r) => {
      changed();
      if (r.queued) toast(`Moving ${r.queued.toLocaleString()} originals to Drive only, on the Queue`);
      onChange();
    }, fail);
  const here = c.can_free_bytes;
  return (
    <div className="store-space" data-testid="space-on-mac">
      <h3 className="store-h">
        Space on this Mac
        <span className="faint">{hasDrive ? 'originals Google Drive holds can live only there' : 'add a Google Drive backup to keep originals only in Drive'}</span>
      </h3>
      <div className="lib-row">
        <span>Originals on this Mac</span>
        <span className="grow" />
        <Seg label="Which originals stay on this Mac" value={mode} onChange={(v: Mode) => set(v === 'limit' ? { keep: 'limit', limit_bytes: limitGb * GB } : { keep: v } as Keep)} items={MODES} />
      </div>
      {mode === 'limit' && (
        <div className="lib-row">
          <span className="muted nowrap">Keep up to</span>
          <Slider
            className="store-limit"
            aria-label="Space for originals on this Mac"
            min={0}
            max={LIMITS.length - 1}
            step={1}
            value={[stop]}
            onValueCommit={([i]) => set({ keep: 'limit', limit_bytes: LIMITS[i] * GB })}
          />
          <span className="mono nowrap" data-testid="keep-limit">{LIMITS[stop]} GB</span>
          <span className="faint">of recently used originals</span>
        </div>
      )}
      <div className="store-stats">
        <div className="store-stat">
          <span className="faint">Freed</span>
          <span className="store-big" data-testid="cloud-freed">{bytes(c.bytes)}</span>
          <span className="faint">{c.photos.toLocaleString()} originals only in Drive</span>
        </div>
        <div className="store-stat">
          <span className="faint">Could leave now</span>
          <span className="store-big muted">{bytes(here)}</span>
          <span className="faint">{c.can_free.toLocaleString()} on this Mac and checked in Drive</span>
        </div>
        <div className="store-stat grow">
          <span className="faint">Safe by design</span>
          <span className="faint">An original leaves only after Drive confirms its copy, and comes back checked. Files Argus reads from your own disks are never removed. Nothing in Drive changes.</span>
        </div>
      </div>
      <div className="lib-row">
        <span className="grow" />
        <Button size="sm" variant="ghost" disabled={!c.photos} onClick={() => void downloadOriginals().then(() => toast('Downloading originals on the Queue'), fail)}>
          Download all originals · {bytes(c.bytes)}
        </Button>
        <Button size="sm" variant="outline" disabled={!hasDrive || !c.can_free} onClick={() => void freeUpSpace().then(() => toast('Freeing space on the Queue'), fail)} data-testid="free-up-space">
          Free up {bytes(here)} now
        </Button>
      </div>
    </div>
  );
}
