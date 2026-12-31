// Settings › Storage and backup › Space on this Mac: which originals stay on the Mac once a
// Google Drive place holds them (ADR 0022), like Lightroom's local storage. Mockup approved
// by Greg 2026-12-12 (artifact "Originals in Drive mockup", screen 1).

import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Slider } from '@/components/ui/slider';
import { bytes } from '../data/libraries';
import { LIMITS, downloadOriginals, freeUpSpace, setKeepOriginals, useCloudSummary, type Keep } from '../data/cloud';
import { Seg } from '../ui/kit';
import { errorText } from '../data/errors';

const GB = 1e9;
type Mode = Keep['keep'];
// Three plain answers; counting previews and caches too is a tick under the limit, not a fourth
// mode (Greg, 2026-12-30, design details review E).
const MODES: { value: 'all' | 'limit' | 'previews'; label: string; title: string }[] = [
  { value: 'all', label: 'Keep all', title: 'Every original stays on this Mac' },
  { value: 'limit', label: 'Up to a limit', title: 'Keep recent Picks first, then other recent originals; the rest stay only in Drive' },
  { value: 'previews', label: 'Only previews', title: 'Keep previews here after Drive verifies the originals' },
];
const fail = (e: unknown) => toast(errorText(e), { id: 'argus' });

/** `hasDrive`: a Google Drive place copies originals. Without one, this says how to start. */
export function SpaceOnMac({ hasDrive, onChange }: { hasDrive: boolean; onChange: () => void }) {
  const { cloud: c, changed } = useCloudSummary();
  if (!c) return null;
  const mode = c.keep.keep;
  const limitGb = 'limit_bytes' in c.keep ? Math.round(c.keep.limit_bytes / GB) : 20;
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
        {!hasDrive && <span className="faint">add a Google Drive backup to keep originals only in Drive</span>}
      </h3>
      <div className="lib-row">
        <span>Originals</span>
        <span className="grow" />
        <Seg label="Which originals stay on this Mac" value={mode === 'working' ? 'limit' : mode} onChange={(v: Mode) => v !== (mode === 'working' ? 'limit' : mode) && set(v === 'limit' ? { keep: v, limit_bytes: limitGb * GB } : { keep: v } as Keep)} items={MODES} />
      </div>
      {(mode === 'limit' || mode === 'working') && (
        <div className="lib-row">
          <span className="muted nowrap">Limit</span>
          <Slider
            className="store-limit"
            aria-label="Space for originals on this Mac"
            min={0}
            max={LIMITS.length - 1}
            step={1}
            value={[stop]}
            onValueCommit={([i]) => set({ keep: mode, limit_bytes: LIMITS[i] * GB })}
          />
          <span className="mono nowrap" data-testid="keep-limit">{LIMITS[stop]} GB</span>
          <span className="faint">Recent Picks stay first</span>
        </div>
      )}
      {(mode === 'limit' || mode === 'working') && (
        <label className="lib-row" title="Active Photos and offline previews can still go over the limit">
          <Checkbox checked={mode === 'working'} onCheckedChange={(c) => set({ keep: c === true ? 'working' : 'limit', limit_bytes: limitGb * GB })} data-testid="keep-count-all" />
          Count previews and caches in the limit too
        </label>
      )}
      <div className="store-stats">
        <div className="store-stat">
          <span className="faint">Freed</span>
          <span className="store-big" data-testid="cloud-freed">{bytes(c.bytes)}</span>
          <span className="faint">{c.photos.toLocaleString()} originals only in Drive</span>
        </div>
        <div className="store-stat">
          <span className="faint">Ready to free</span>
          <span className="store-big muted">{bytes(here)}</span>
          <span className="faint">{c.can_free.toLocaleString()} on this Mac and checked in Drive</span>
        </div>
        <div className="store-stat grow">
          <span className="faint">After offloading</span>
          <span className="faint">Drive may hold the only copy. Argus checks each file before freeing space and again when it downloads. Referenced files stay put.</span>
        </div>
      </div>
      {/* Only what there is to do: "Free up 0 KB now" and "Download all originals · 0 KB" were dead buttons (2026-12-30). */}
      {(c.photos > 0 || (hasDrive && c.can_free > 0)) && (
        <div className="lib-row">
          <span className="grow" />
          {c.photos > 0 && (
            <Button size="sm" variant="ghost" onClick={() => void downloadOriginals().then(() => toast('Downloading originals on the Queue'), fail)}>
              Download all originals · {bytes(c.bytes)}
            </Button>
          )}
          {hasDrive && c.can_free > 0 && (
            <Button size="sm" variant="outline" onClick={() => void freeUpSpace().then(() => toast('Freeing space on the Queue'), fail)} data-testid="free-up-space">
              Free up {bytes(here)} now
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
