// Edit on a cloud original (ADR 0022): the preview shows at once and its RAW downloads from
// Google Drive ahead of other work, with a bar in MB and an ETA; Esc or Cancel stops it.
// The state lives in data/cloud.ts `useDownload`. Mockup approved by Greg 2026-12-12
// ("Originals in Drive mockup", screen 3).

import { CloudDownload } from 'lucide-react';
import { Button } from '@/components/ui/button';
import type { Download } from '../data/cloud';
import { ProgressBar } from './Progress';

export function DriveDownloadBar({ dl, file }: { dl: Download; file: string }) {
  if (dl.state === 'none') return null;
  if (dl.state === 'failed')
    return (
      <div className="drive-dl" data-testid="drive-download" role="alert">
        <span>Couldn't download {file} from Google Drive: {dl.error}</span>
        <Button size="sm" variant="outline" onClick={dl.start}>
          Try again
        </Button>
      </div>
    );
  if (dl.state === 'stopped')
    return (
      <div className="drive-dl" data-testid="drive-download">
        <CloudDownload size={13} />
        <span className="muted">The original is in Google Drive. Edits show once it's here.</span>
        <Button size="sm" variant="outline" onClick={dl.start}>
          Download
        </Button>
      </div>
    );
  const mb = dl.total ? ` · ${dl.done ?? 0} of ${dl.total} MB` : '';
  return (
    <div className="drive-dl" data-testid="drive-download">
      <ProgressBar label={`Downloading ${file} from Google Drive${mb}`} done={dl.done} total={dl.total} eta={dl.left} count={false} onCancel={dl.stop} testId="drive-download-bar" />
    </div>
  );
}
