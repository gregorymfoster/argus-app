// Combine Shoots into one, like Lightroom's Merge: ⌘- or ⇧-click Shoots in the sidebar,
// right-click, Combine. The earliest Shoot keeps its name (editable here); every Photo
// keeps its flags, stars, edits, Keywords and Looks, and originals stay where they are.

import { useEffect, useRef, useState } from 'react';
import { toast } from 'sonner';
import { Merge } from 'lucide-react';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import type { Shoot } from '../domain/types';
import { LIVE, mergeShoots, openShoot } from '../data/live';
import { Kbd } from './kit';
import { earliestShoot } from '../domain/shootOrder';
import { errorText } from '../data/errors';

/** Open the Combine confirm for these Shoots (two or more). */
export function askMerge(shoots: Shoot[]) {
  window.dispatchEvent(new CustomEvent('argus:merge', { detail: shoots }));
}


const plural = (n: number, one: string) => `${n.toLocaleString()} ${one}${n === 1 ? '' : 's'}`;

export function MergeDialog({ onMerged }: { onMerged: (text: string) => void }) {
  const [shoots, setShoots] = useState<Shoot[] | null>(null);
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const on = (e: Event) => {
      const list = (e as CustomEvent<Shoot[]>).detail;
      if (list.length < 2) return;
      setShoots(list);
      setName(earliestShoot(list).name);
    };
    window.addEventListener('argus:merge', on);
    return () => window.removeEventListener('argus:merge', on);
  }, []);

  const target = shoots && earliestShoot(shoots);
  const photos = shoots?.reduce((n, s) => n + s.count, 0) ?? 0;
  const confirm = async () => {
    if (!shoots || !target || busy || !name.trim()) return;
    setBusy(true);
    try {
      const others = shoots.filter((s) => s.id !== target.id).map((s) => s.id);
      const r = await mergeShoots(target, others, name.trim());
      setShoots(null);
      if (!LIVE) onMerged(`Combined ${shoots.length} Shoots into ${r.name}`);
      // Close first, then redraw for the combined Shoot (see openShoot's unblockPointer).
      else requestAnimationFrame(() => void openShoot(r.shoot_id));
    } catch (e) {
      toast(`Not combined: ${errorText(e)}`, { id: 'argus' });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={!!shoots} onOpenChange={(o) => !o && !busy && setShoots(null)}>
      <DialogContent
        className="remove-dialog"
        closable={false}
        data-testid="merge-dialog"
        onOpenAutoFocus={(e) => (e.preventDefault(), input.current?.select())}
        onKeyDown={(e) => e.key === 'Enter' && (e.preventDefault(), void confirm())}
      >
        <DialogTitle className="remove-title">Combine {shoots?.length} Shoots into one?</DialogTitle>
        <DialogDescription className="remove-note">
          All {plural(photos, 'Photo')} move into one Shoot with their flags, stars, edits, Keywords and Looks. The original files stay where they are on disk. To pull Photos out again later, use Move to Shoot.
        </DialogDescription>
        <ul className="merge-list" data-testid="merge-list">
          {shoots?.map((s) => (
            <li key={s.id}>
              <span className="nav-name">{s.name}</span>
              {s.id === target?.id && <span className="merge-keeps">keeps its name</span>}
              <span className="count">{s.count.toLocaleString()}</span>
            </li>
          ))}
        </ul>
        <input
          ref={input}
          className="preset-name mono"
          value={name}
          spellCheck={false}
          aria-label="Name of the combined Shoot"
          onChange={(e) => setName(e.target.value)}
          data-testid="merge-name"
        />
        <div className="remove-foot">
          <button className="import-link" onClick={() => setShoots(null)} disabled={busy}>
            <Kbd>esc</Kbd> cancel
          </button>
          <span className="grow" />
          <Button size="sm" onClick={() => void confirm()} disabled={busy || !name.trim()} data-testid="merge-confirm">
            <Merge size={12} /> {busy ? 'Combining…' : 'Combine'} <Kbd>↵</Kbd>
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
