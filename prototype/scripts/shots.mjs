// Screenshots every screen and runs smoke checks through the real UI, so an agent can verify UI
// changes without a human. Each screen's checks live in their own file under shots/; the browser,
// pool and helpers are shots/lib.mjs.
//
//   node scripts/shots.mjs              all shots
//   node scripts/shots.mjs cull look    only names containing these words
//   SHOTS_JOBS=1 node scripts/shots.mjs  one at a time (default: up to 4 side by side)

import { finish } from './shots/lib.mjs';
await import('./shots/screens.mjs');
await import('./shots/cull.mjs');
await import('./shots/edit.mjs');
await import('./shots/app.mjs');
await import('./shots/ai.mjs');
await finish();
