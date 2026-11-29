// Which images this page has already painted. Opening another Shoot draws the UI afresh
// (data/live.ts openShoot), so every <img> is new; without this each one replayed its fade-in
// from black and the whole grid blinked on every sidebar click (Greg, 2026-11-27: "clicking
// across stuff causes full screen flicker"). An image painted before shows at once; only a
// Photo seen for the first time fades in.

const shown = new Set<string>();
const LIMIT = 6000;

export const wasShown = (url: string): boolean => shown.has(url);

export function markShown(url: string) {
  if (shown.has(url)) return;
  shown.add(url);
  if (shown.size > LIMIT) shown.delete(shown.values().next().value!);
}

/**
 * Load and decode `urls` before the next screen draws, for at most `budgetMs`, so a Shoot
 * opens with its first rows already painted instead of a grid of empty wells. Anything still
 * loading at the deadline carries on in the background and fades in as usual.
 */
export async function warmImages(urls: string[], budgetMs: number): Promise<void> {
  if (typeof Image === 'undefined') return;
  const loads = [...new Set(urls)]
    .filter((u) => !shown.has(u))
    .map((u) => {
      const img = new Image();
      img.decoding = 'async';
      img.src = u;
      return img.decode().then(
        () => markShown(u),
        () => {}, // a preview still being made: the tile asks again on its own
      );
    });
  if (!loads.length) return;
  let timer: ReturnType<typeof setTimeout> | undefined;
  await Promise.race([Promise.all(loads), new Promise<void>((r) => (timer = setTimeout(r, budgetMs)))]);
  clearTimeout(timer);
}
