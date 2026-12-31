// Settings › AI: a model that is a one-time download into the models folder. Search by
// meaning (engine `meaning_model`, 407 MB; until then ⌘K finds Photos by words alone) and
// Deep mode's selection (`deep_models`, SAM, 92 MB; until then select Masks follow colour
// edges). While it downloads the row is a bar with MB and an ETA from the recent rate.

import { useEffect, useRef, useState } from 'react';
import { Check, Download } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { toastFailure } from '@/lib/utils';
import { call } from '../data/backend';
import { LIVE } from '../data/live';
import { bytes } from '../data/libraries';
import { refreshPolls, usePoll } from '../data/poll';
import { ProgressBar } from '../ui/Progress';
import type { ModelStatus } from '../data/models';
import { Row } from './Row';


const MB = 1 << 20;

interface Model {
  tool: 'meaning_model' | 'deep_models';
  title: string;
  /** What the bar says while it downloads. */
  downloading: string;
  installed: string;
  missing: (size: string) => string;
  testId: string;
  progressId: string;
  demoBytes: number;
}

const MEANING: Model = {
  tool: 'meaning_model',
  title: 'Search by meaning',
  downloading: 'Downloading search by meaning',
  installed: 'Installed. ⌘K finds photos that look like your words, even with no Keywords. Runs on this Mac.',
  missing: (size) => `Find photos that look like your words, even with no Keywords. A one-time ${size} download; it runs on this Mac and nothing leaves it.`,
  testId: 'settings-meaning',
  progressId: 'meaning-progress',
  demoBytes: 407_000_000,
};

const DEEP: Model = {
  tool: 'deep_models',
  title: 'Sharper selection',
  downloading: 'Downloading sharper selection',
  installed: 'Installed. In Deep mode, the Select tool (W) finds the whole thing you click or box. Runs on this Mac.',
  missing: (size) => `In Deep mode, the Select tool (W) finds the whole thing you click or box, hair included. Without it, selection follows colour edges. A one-time ${size} download; it runs on this Mac and nothing leaves it.`,
  testId: 'settings-deep-models',
  progressId: 'deep-models-progress',
  demoBytes: 92_154_173,
};

export const MeaningRow = () => <ModelRow m={MEANING} />;
export const DeepModelsRow = () => <ModelRow m={DEEP} />;

function ModelRow({ m }: { m: Model }) {
  const [started, setStarted] = useState(false);
  const [demo, setDemo] = useState<ModelStatus>({ installed: false, bytes: m.demoBytes, have_bytes: 0, folder: '~/Library/Application Support/Argus/models' });
  const live = usePoll<ModelStatus>(LIVE ? m.tool : null, {}, started ? 1000 : 15000);
  const s = LIVE ? live : demo;
  const busy = !!s && !s.installed && (started || (s.have_bytes > 0 && s.have_bytes < s.bytes));
  const eta = useEta(busy ? s?.have_bytes : undefined, s?.bytes);

  // Dummy data: a pretend download, so the prototype shows the bar.
  useEffect(() => {
    if (LIVE || !started || demo.installed) return;
    const t = setInterval(() => setDemo((d) => (d.have_bytes + 9 * MB >= d.bytes ? { ...d, have_bytes: d.bytes, installed: true } : { ...d, have_bytes: d.have_bytes + 9 * MB })), 250);
    return () => clearInterval(t);
  }, [started, demo.installed]);
  useEffect(() => {
    if (s?.installed) setStarted(false);
  }, [s?.installed]);

  const start = async () => {
    setStarted(true);
    if (!LIVE) return;
    try {
      await call(m.tool, { download: true });
      refreshPolls(m.tool);
    } catch (e) {
      setStarted(false);
      toastFailure("Couldn't start the download")(e);
    }
  };

  if (!s) return null;
  if (busy)
    return (
      <div className="set-row" data-testid={m.testId}>
        <div className="set-text">
          <ProgressBar label={`${m.downloading} · ${bytes(s.have_bytes)} of ${bytes(s.bytes)}`} done={Math.floor(s.have_bytes / MB)} total={Math.ceil(s.bytes / MB)} eta={eta} count={false} testId={m.progressId} />
        </div>
      </div>
    );
  return (
    <Row title={m.title} note={s.installed ? m.installed : m.missing(bytes(s.bytes))}>
      {s.installed ? (
        <span className="set-status" data-testid={m.testId}>
          <Check size={13} /> Installed
        </span>
      ) : (
        <Button size="sm" onClick={() => void start()} data-testid={m.testId}>
          <Download size={13} /> Download
        </Button>
      )}
    </Row>
  );
}

/** Seconds left at the rate of the last half minute or so. */
function useEta(have: number | undefined, total: number | undefined): number | null {
  const seen = useRef<[number, number][]>([]);
  if (have == null || !total) {
    seen.current = [];
    return null;
  }
  const now = Date.now();
  const last = seen.current[seen.current.length - 1];
  if (!last || last[1] !== have) seen.current.push([now, have]);
  seen.current = seen.current.filter(([t]) => now - t < 30_000);
  const first = seen.current[0];
  if (!first || first === seen.current[seen.current.length - 1]) return null;
  const rate = (have - first[1]) / ((now - first[0]) / 1000);
  return rate > 0 ? (total - have) / rate : null;
}
