// Fonts ship with the app (no Google Fonts request), so the Mac app looks the same offline.
import '@fontsource-variable/geist/wght.css';
import '@fontsource-variable/geist-mono/wght.css';
import './fonts/nordwand-mono/nordwand-mono.css';
import { installMacChrome } from './ui/macChrome';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { LIVE, loadLive, setRedraw, setWarm } from './data/live';
import { peekEdited } from './data/editedThumbs';
import { warmImages } from './data/shownImages';
import { tileSources } from './ui/PhotoView';
import { IN_APP, call } from './data/backend';
import { appVersion } from './data/shell';
import { startAnalytics, trackReady } from './analytics/analytics';
import { initZoom } from './ui/zoom';
import { initEditMenu } from './ui/editMenu';
import { libraryInfo } from './data/libraries';
import { errorText } from './data/errors';
import { FirstRun } from './settings/FirstRun';
import { LibraryProvider } from './store/library';
import { VariantsProvider } from './store/variants';
import './styles.css';
import './views.css';

installMacChrome();
// Usage, errors and replays from the released app only (ADR 0018); never awaited, so it never slows launch.
void startAnalytics(IN_APP, appVersion, () => call('list_jobs', { limit: 50 }));

// ?demo=culled skips Import and starts with AI Verdicts written, for
// screenshots and for jumping straight to the cull. Live mode (the desktop app, or
// ?library=live against `argus serve`, see README) shows the real Library and also
// skips Import, unless the Library is still empty.
const skipImport = LIVE || new URLSearchParams(location.search).get('demo') === 'culled' || (location.hash !== '' && !location.hash.startsWith('#/import'));
initZoom();
initEditMenu();
const root = createRoot(document.getElementById('root')!);

async function start() {
  if (LIVE) {
    // No Library yet (first launch), or its disk isn't connected: ask before anything else.
    try {
      const info = await libraryInfo();
      if (!info.current || !info.exists) {
        root.render(<FirstRun info={info} />);
        trackReady({ library: false, first_run: true });
        return;
      }
    } catch {
      // An older `argus serve` without Library commands: carry on with its Library.
    }
    try {
      const any = await loadLive();
      if (!any) location.hash = '#/import';
    } catch (e) {
      root.render(<pre style={{ color: 'var(--reject)', padding: 24, whiteSpace: 'pre-wrap' }}>Argus couldn’t open the Library: {errorText(e)}</pre>);
      return;
    }
  }
  // Opening another Shoot loads its Photos while this UI stays up, then draws a fresh one
  // (a new key) in a single commit, so no screen ever goes blank between Shoots.
  let generation = 0;
  const draw = () =>
    root.render(
      <StrictMode>
        <VariantsProvider>
          <LibraryProvider key={generation} skipImport={skipImport}>
            <App />
          </LibraryProvider>
        </VariantsProvider>
      </StrictMode>,
    );
  // The next Shoot's first rows load (up to 350 ms) while this screen stays up, so it opens
  // painted rather than as a grid of empty wells fading in.
  setWarm((photos) => warmImages(photos.slice(0, 40).flatMap((p) => tileSources(p, peekEdited(p))), 350));
  setRedraw(() => {
    generation++;
    draw();
  });
  draw();
  trackReady({ library: LIVE, first_run: false });
}
void start();
