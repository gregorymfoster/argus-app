import { useEffect } from 'react';
import { toast } from 'sonner';
import { useHotkeys } from '../ui/hotkeys';
import { editsSaved } from '../store/library';
import { call, IN_APP, pickFolder, pickPhotos } from './backend';
import { errorText } from './errors';
import { forgetExport } from './exportDraft';
import { runningImport, showEveryPhoto, type ImportReport } from './import';
import { LIVE, openSelection } from './live';
import { conflicts } from './liveEdit';
import { onAppEvent, onPhotoDrop } from './shell';
import { PHOTOS } from './shoot';
import { startWork } from './work';

type Source = 'files' | 'folder';
type Opened = { photo_ids: number[]; folder: string | null; failed: ImportReport['failed'] };
let busy = false;

export async function openPhotos(source: Source | string[]) {
  if (!LIVE) return void toast('Open photos in the Argus app.');
  if (busy) return;
  busy = true;
  const work = startWork({ id: 'open', kind: 'import', label: 'Opening photos', total: 0 });
  try {
    if ((await call<{ running: boolean }>('import_result')).running) {
      return void toast('Wait for Import to finish before opening photos.');
    }
    const paths = Array.isArray(source) ? source : source === 'files'
      ? await pickPhotos() : [await pickFolder('Open a folder of photos')].filter((p): p is string => !!p);
    if (!paths.length) return;

    const progress = setInterval(() => void runningImport().then(task => {
      if (task) work.update({ done: task.done, total: task.total });
    }), 500);
    try {
      const { photo_ids, folder, failed } = await call<Opened>('open_photos', { paths });
      const problem = failed[0];
      const detail = problem && [problem.file.split('/').pop(), problem.error].join(' · ');
      if (!photo_ids.length) throw new Error(detail || 'Choose JPEG, HEIC, PNG, TIFF or RAW photos, or a folder containing them.');
      // Redrawing the Library unmounts Edit. Never strand a pending slider
      // change or discard a draft that needs a conflict decision.
      await editsSaved(PHOTOS.map(p => p.id));
      if (PHOTOS.some(p => conflicts.has(p.id))) throw new Error('Resolve your unsaved edit before switching photos.');
      forgetExport();
      showEveryPhoto();
      await openSelection(photo_ids, folder);
      if (problem) toast.error(`${failed.length} ${failed.length === 1 ? 'file' : 'files'} couldn’t open`, {
        description: detail, duration: Infinity, closeButton: true,
      });
    } finally {
      clearInterval(progress);
    }
  } catch (e) {
    toast.error('Couldn’t open photos', { description: errorText(e), closeButton: true });
  } finally {
    work.end();
    busy = false;
  }
}

export function useOpenPhotos() {
  // Native accelerators are owned by the File menu. The live browser has
  // the same shortcut and passes paths through its regular prompt adapter.
  useHotkeys('mod+o', () => void openPhotos('files'), { enabled: !IN_APP, preventDefault: true });
  useHotkeys('mod+shift+o', () => void openPhotos('folder'), { enabled: !IN_APP, preventDefault: true });
  useEffect(() => onAppEvent<Source>('open-photos', source => void openPhotos(source)), []);
  useEffect(() => onPhotoDrop(paths => void openPhotos(paths)), []);
}
