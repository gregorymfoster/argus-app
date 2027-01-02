import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { useHotkeys } from '@/ui/hotkeys';
import { useOpenPhotos } from './data/openPhotos';
import { useKeyEcho } from './ui/motion';
import { toast } from 'sonner';
import { EmptyState, SavedTray } from './ui/Empty';
import { Button } from './components/ui/button';
import { PHOTOS, PHOTO_BY_ID, SHOOT } from './data/shoot';
import { lastRemovalAt, takeRemovedToast, undoRemoval } from './data/remove';
import { RemoveDialog, askRemove, showRemoved } from './ui/Remove';
import { MergeDialog } from './ui/Merge';
import { PasteSettingsDialog } from './ui/PasteSettings';
import { ApplyEditHost, askAuto } from './ui/ApplyEdit';
import { CreatePresetDialog } from './ui/CreatePreset';
import { AiGuideDialog, openAiGuide } from './ui/AiGuide';
import { useDamagedWarning } from './data/damaged';
import { LIVE, isOpenedSet, inCollection, exportAfterLoad, takeNoteAfterLoad, refreshLivePhotos, takeCullAfterLoad, noteAnalyzeJobs, type AnalyzeJob } from './data/live';
import { noteImportFinished, watchImportEnd, importFailureText, importDoneText, runningImport } from './data/import';
import { useJobs } from './data/jobs';
import { zoom } from './ui/zoom';
import { runDemoCull, runLiveCull } from './ui/CullRun';
import { recipeOf, useLibrary } from './store/library';
import { runAuto } from './data/auto';
import { usePref, type Screen } from './store/variants';
import { go, routeNow, useRoute } from './router';
import { openHandToAi } from './ui/HandToAi';
import { useDeliveries } from './data/exportRun';
import { reviewCommands } from './data/review';
import { refreshEditStamps } from './data/editedThumbs';
import { Sidebar } from './ui/Sidebar';
import { Palette, VariantsPanel, type Command } from './ui/Overlays';
import { exportDraft, forgetExport } from './data/exportDraft';
import { exportWithPrevious } from './ui/Export';
import { editPhotos, picksOf } from './data/modes';
import { TipProvider } from './ui/kit';
import { Toaster } from '@/components/ui/sonner';
import { SlowCalls } from './ui/SlowCalls';
import { ImportDialog } from './screens/Import';
import { CullScreen, gridSelection } from './screens/Cull';
import { LoupeScreen } from './screens/Loupe';
import { PeopleScreen } from './screens/People';
import { CullModeScreen } from './screens/CullMode';
import { ExportScreen } from './screens/ExportMode';
import { WorkScreen } from './screens/WorkMode';
import { AskScreen } from './screens/Ask';
import { useAskArrives } from './ui/AiWork';
import { runAll, stopPrepare, usePrepare, useReadyNotice } from './data/prepare';
import { goMode } from './ui/ViewBar';
import type { Mode } from './data/modes';
import { EditScreen } from './screens/Edit';
import { SettingsDialog, openSettings } from './settings/Settings';
import { useUpdateToasts } from './ui/Updates';
import { StatusBar, StatusSlotProvider } from './ui/StatusBar';
import { checkForUpdates } from './data/updates';

/** The shortest gap between two store toasts (see the toast effect in App). */
const TOAST_GAP = 150;

export function App() {
  const route = useRoute();
  useKeyEcho();
  useOpenPhotos();
  const { state, dispatch } = useLibrary();
  useDeliveries();
  const [palette, setPalette] = useState(false);
  // Greg: click Import and walk away; the cull runs after it, at the Compute setting.
  const [cullPref, setCullPref] = usePref<'1' | '0'>('import-cull', '1');
  const autoCull = cullPref === '1';
  const setAutoCull = (v: boolean) => setCullPref(v ? '1' : '0');
  // Check for Updates… by hand says what it found; the background check stays quiet.
  const askedUpdate = useRef(false);
  useUpdateToasts(askedUpdate);

  // Kick off the AI cull once previews are ready, like the real app would.
  useEffect(() => {
    if (LIVE) return;
    const ready = state.imported === PHOTOS.length && !state.importing;
    if (ready && autoCull && !state.culling && Object.keys(state.aiVerdicts).length === 0) {
      runDemoCull(state, dispatch);
    }
  }, [state, autoCull, dispatch]);

  // Live: an Import opened its Shoot early; Photos pop into the grid as they land.
  useEffect(() => {
    if (!LIVE) return;
    let live = true;
    let t: ReturnType<typeof setTimeout>;
    const follow = async (first: boolean) => {
      const task = await runningImport();
      if (!live) return;
      // An Import that ended while the page loaded may have landed more Photos since.
      const had = PHOTOS.length;
      const n = await refreshLivePhotos().catch(() => had);
      if (!live || (first && !task && n === had)) return;
      // While Auto tones the new Photos, the bar counts those instead.
      const auto = !!task && !task.label.startsWith('Importing');
      dispatch({ type: 'import/live', n, done: auto ? task.done : n, total: auto ? task.total : Math.max(n, task?.total ?? n), eta: task?.eta_s ?? null, importing: !!task, label: task?.label });
      if (task) t = setTimeout(() => follow(false), 700);
      else noteImportFinished();
    };
    void follow(true);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [dispatch]);

  // Live: bursts Stacked after the grid opened (the analyze job) show without a reload.
  const analyze = useJobs<AnalyzeJob[]>(LIVE, { kind: 'analyze', limit: 5 });
  useEffect(() => {
    if (analyze) void noteAnalyzeJobs(analyze, () => dispatch({ type: 'stacks/changed' }));
  }, [analyze, dispatch]);

  // Live: an Import ended: say what came in, and keep saying what failed (say, a split Shoot's damaged files).
  useEffect(() => {
    if (!LIVE) return;
    let live = true;
    void watchImportEnd(() => live).then((end) => {
      if (!live || !end) return;
      if (end.failed.length) {
        toast.error(importFailureText(end.failed), {
          id: 'import-failed', duration: Infinity, closeButton: true,
          description: end.all?.imported ? importDoneText(end.all) : undefined,
        });
        return;
      }
      // The finish line: without it a split card landed in its first, smallest Shoot and nothing
      // said the other 80 Photos had come in too (Greg, 2026-11-27).
      // The whole flow is the default next step (Greg, 2027-01-01): one click hands it over.
      if (end.all) toast(importDoneText(end.all), {
        id: 'import-done', duration: 12000, closeButton: true,
        icon: end.all.imported > 0 ? <SavedTray /> : undefined,
        description: end.all.imported > 0 ? 'Next: your AI picks the best, shows you three styles, edits every one and exports them.' : undefined,
        action: end.all.imported > 0 ? { label: 'Hand to AI', onClick: () => { go({ name: 'cull' }); openHandToAi(); } } : undefined,
      });
    });
    return () => {
      live = false;
    };
  }, []);

  useDamagedWarning();
  useAskArrives();

  // Live: a real import asked to cull the Shoot it just opened.
  useEffect(() => {
    if (LIVE && takeCullAfterLoad()) void runLiveCull();
  }, []);

  // Live: removing a Shoot reloaded the page; say so, with Undo.
  useEffect(() => {
    const r = LIVE ? takeRemovedToast() : null;
    if (r) showRemoved(r, () => void undoRemoval());
  }, []);

  // Live: Photos moved to another Shoot reloaded the UI; say where they went.
  useEffect(() => {
    const note = LIVE ? takeNoteAfterLoad() : null;
    if (note) toast(note, { id: 'argus' });
  }, []);

  // Live: Export… from another Shoot's menu reloaded into that Shoot.
  useEffect(() => {
    if (LIVE && exportAfterLoad()) go({ name: 'export' });
  }, []);

  // The store raises toasts; Sonner shows them, with Undo for batch changes. At most one every
  // TOAST_GAP ms, the newest: Sonner commits each toast under flushSync, and a toast per key
  // while ⌘Z is held piled up past React's nested-update limit ("Maximum update depth
  // exceeded", fuzz 2026-10-22). One per animation frame wasn't enough: 200 flags then 400
  // quick ⌘Zs still hit it (fuzz 2026-11-30, scripts/fuzz.mjs on 121 Photos).
  const toastFrame = useRef<{ timer: number; last: number; t: typeof state.toast }>({ timer: 0, last: 0, t: null });
  useEffect(() => {
    const f = toastFrame.current;
    f.t = state.toast;
    if (!f.t || f.timer) return;
    const show = () => {
      f.timer = 0;
      f.last = Date.now();
      const t = f.t;
      if (!t) return;
      const action = t.undo ? { label: 'Undo', onClick: () => dispatch({ type: 'undo' }) } : t.redo ? { label: 'Redo', onClick: () => dispatch({ type: 'redo' }) } : undefined;
      const showToast = t.success ? toast.success : toast;
      showToast(t.text, { id: 'argus', action });
    };
    f.timer = window.setTimeout(show, Math.max(0, f.last + TOAST_GAP - Date.now()));
  }, [state.toast, dispatch]);
  useEffect(() => {
    const f = toastFrame.current;
    return () => {
      clearTimeout(f.timer);
      f.timer = 0;
    };
  }, []);

  // Live: once a change reaches the Library (edits, Auto, undo), thumbnails show it.
  const lastBatch = state.past[state.past.length - 1]?.batch;
  useEffect(() => {
    if (!LIVE) return;
    let timer: ReturnType<typeof setTimeout>;
    const refresh = () => {
      clearTimeout(timer);
      timer = setTimeout(() => void refreshEditStamps(), 200);
    };
    window.addEventListener('argus:versions', refresh);
    let active = true;
    void Promise.resolve(lastBatch).then(() => { if (active) refresh(); }, () => {});
    return () => {
      active = false;
      clearTimeout(timer);
      window.removeEventListener('argus:versions', refresh);
    };
  }, [state.past.length, state.future.length, lastBatch, route]);

  useHotkeys('mod+k', () => setPalette((p) => !p), { preventDefault: true, enableOnFormTags: true });
  // ⌘Z undoes a Remove from Library when that was the last thing done.
  useHotkeys(
    'mod+z',
    () => {
      if (lastRemovalAt() > (state.past[state.past.length - 1]?.at ?? 0)) void undoRemoval().then((n) => n != null && dispatch({ type: 'photos/changed', imported: n }));
      else dispatch({ type: 'undo' });
    },
    { preventDefault: true },
    [state.past],
  );
  useHotkeys('mod+shift+z', () => dispatch({ type: 'redo' }), { preventDefault: true });

  // Lightroom's Auto on every Photo of the open Shoot, as one undoable batch.
  const autoShoot = () => askAuto(null, (ids) => runAuto(ids, (id) => recipeOf(state, id), dispatch));
  // The AI cull of the whole open Shoot: Verdicts, stars, Stacks and Best Photos.
  const cullShoot = () => {
    if (inCollection()) return void toast('Open a Shoot to cull it', { id: 'argus', description: 'The AI cull compares the Photos of one Shoot.' });
    if (LIVE) return void runLiveCull();
    if (state.culling) return;
    runDemoCull(state, dispatch);
  };

  const prep = usePrepare();
  const preparing = !!prep?.prepare && prep.prepare.state !== 'done';
  const commands: Command[] = useMemo(() => [
      ...reviewCommands(() => {
        const r = routeNow();
        if (r.name === 'edit' || r.name === 'loupe') return [r.id];
        if ((r.name === 'moments' || r.name === 'export') && r.ids) return r.ids;
        return gridSelection.review.length ? gridSelection.review : picksOf(state).map((p) => p.id);
      }, picksOf(state)),
      // Left Work's Stages card (Greg, 2026-11-29): rare, so it lives here.
      ...(preparing ? [{ label: 'Stop preparing the Shoot', run: () => void stopPrepare() }] : []),
      { label: isOpenedSet() ? 'Export opened photos with Previous' : 'Export Picks with Previous', hint: '⌥⇧⌘E', run: () => exportWithPrevious(editPhotos(state)) },
      { label: 'How the AI helps', run: openAiGuide },
      { label: 'Settings…', hint: '⌘,', run: () => openSettings() },
      { label: 'Keyboard shortcuts', hint: '⌘/', run: () => openSettings('keys') },
      {
        label: 'Check for Updates…',
        run: () => {
          askedUpdate.current = true;
          void checkForUpdates();
        },
      },
      { label: 'Run it all: every waiting job now, at Full', hint: '⇧⌘R', run: () => void runAll().then(() => toast('Running it all: every waiting job, at Full', { id: 'argus' })) },
      { label: 'Zoom In', hint: '⌘+', run: () => void zoom('in') },
      { label: 'Zoom Out', hint: '⌘−', run: () => void zoom('out') },
      { label: 'Actual Size', hint: '⌘0', run: () => void zoom('reset') },
      {
        label: 'Auto every Photo in the Shoot',
        hint: '⇧A',
        run: autoShoot,
      },
      ...(SHOOT.id !== 'none' && !inCollection() ? [{ label: `Remove ${SHOOT.name} from Library…`, run: () => askRemove({ shoot: { id: SHOOT.id, name: SHOOT.name, count: state.imported } }) }] : []),
    ], [state, dispatch, preparing]);
  // One Export (Greg, 2026-11-29): ⌘E opens Export mode on the grid's selection, else on the Picks; ⇧⌘E always the Picks.
  useHotkeys('mod+e', () => {
    const from = routeNow().name;
    if (from === 'export') return;
    const ids = from === 'cull' && gridSelection.ids.length ? gridSelection.ids : from === 'edit' ? exportDraft()?.ids : undefined;
    go({ name: 'export', ids });
  }, { preventDefault: true });
  useHotkeys('mod+shift+e', () => { forgetExport(); go({ name: 'export' }); }, { preventDefault: true, enabled: route.name !== 'export' });
  // Lightroom's Export with Previous: last settings, no dialog.
  useHotkeys('mod+alt+shift+e', () => exportWithPrevious(editPhotos(state)), { preventDefault: true }, [state]);
  useHotkeys('mod+shift+i', () => go({ name: 'import' }), { preventDefault: true });
  // Run it all: every held job now at Full, from anywhere (Greg, 2026-11-02: "a big 'run all the hard work' button").
  useHotkeys('mod+shift+r', () => void runAll().then(() => toast('Running it all: every waiting job, at Full', { id: 'argus' })), { preventDefault: true });
  useReadyNotice(prep, (text) => toast(text, { id: 'argus-ready', action: { label: 'Cull', onClick: () => goMode('cull', state, dispatch) } }));
  // In the app the menu's Settings… item owns ⌘,; in a browser this does.
  useHotkeys('mod+comma', () => openSettings(), { preventDefault: true, enableOnFormTags: true });
  // ⌘/ lists every shortcut, as Lightroom's Help › Keyboard Shortcuts does; ? as in Linear and Gmail.
  useHotkeys(['mod+slash', 'shift+slash'], () => openSettings('keys'), { preventDefault: true });
  // Modes, as Lightroom Classic's ⌥⌘1 Library, ⌥⌘2 Develop: ⌘1 Library, ⌘2 Cull, ⌘3 Edit, ⌘4 Export, ⌘5 Work.
  const MODES: Mode[] = ['library', 'cull', 'edit', 'export', 'work'];
  const inHand = route.name === 'loupe' || route.name === 'edit' ? route.id : undefined;
  useHotkeys(['mod+1', 'mod+2', 'mod+3', 'mod+4', 'mod+5'], (e) => goMode(MODES[Number(e.key) - 1], state, dispatch, inHand), { preventDefault: true }, [state, inHand]);
  const screen: Screen = route.name;
  const sidebar = route.name === 'import' || route.name === 'cull' || route.name === 'people';

  // Resolve explicit requests before mounting an editor or its keyboard shortcuts.
  const requested = route.name === 'export' || route.name === 'moments' ? route.ids : inHand === undefined ? undefined : [inHand];
  const missing = requested?.filter(id => !Object.hasOwn(PHOTO_BY_ID, id));
  let body;
  if (missing?.length || requested?.length === 0) {
    body = <EmptyState art="tray" testId="missing-selection" title="Selection unavailable">
      {missing?.filter(Boolean).length ? 'Missing from this view: ' + missing.join(', ') : 'No Photos selected.'}
      <Button size="sm" onClick={() => go({ name: 'cull' })}>Back to Library</Button>
    </EmptyState>;
  } else switch (route.name) {
    case 'import':
    case 'cull':
      body = (
        <CullScreen
          onCull={cullShoot}
          onExport={(ids) => go(ids?.length ? { name: 'export', ids } : { name: 'export' })}
        />
      );
      break;
    case 'loupe':
      body = <LoupeScreen id={route.id} />;
      break;
    case 'moments':
      body = <CullModeScreen key={`${route.pass ?? 1}:${route.id ?? ''}:${route.ids?.join() ?? ''}`} start={route.id} pass={route.pass} only={route.ids} />;
      break;
    case 'export':
      body = <ExportScreen key={route.ids?.join() ?? ''} only={route.ids} />;
      break;
    case 'work':
      body = <WorkScreen />;
      break;
    case 'ask':
      body = <AskScreen />;
      break;
    case 'edit':
      body = <EditScreen key={route.id} id={route.id} />;
      break;
    case 'people':
      body = <PeopleScreen key={route.id ?? ''} id={route.id} />;
      break;
  }

  return (
    <TipProvider>
      <StatusSlotProvider>
        {(slot) => (
      <div className="app" style={{ ['--left' as string]: sidebar ? '232px' : '0px' } as CSSProperties}>
        <div className="app-main">
          {sidebar && <Sidebar route={route} onPalette={() => setPalette(true)} onExport={() => go({ name: 'export' })} onAuto={autoShoot} onCull={cullShoot} />}
          <div className={`workspace ${sidebar ? '' : 'full'}`}>
            {body}
          </div>
        </div>
        <StatusBar slot={slot} />
        <ImportDialog open={route.name === 'import'} autoCull={autoCull} setAutoCull={setAutoCull} />
        <SettingsDialog />
        <RemoveDialog />
        <MergeDialog onMerged={(text) => dispatch({ type: 'toast', text })} />
        <PasteSettingsDialog />
        <ApplyEditHost />
        <AiGuideDialog onCull={cullShoot} />
        <CreatePresetDialog onSaved={(text) => dispatch({ type: 'toast', text })} />
        <Palette open={palette} onOpenChange={setPalette} extra={commands} />
        <VariantsPanel screen={screen} />
        <Toaster />
        <SlowCalls />
      </div>
        )}
      </StatusSlotProvider>
    </TipProvider>
  );
}
