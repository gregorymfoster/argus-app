/**
 * Where Esc in the Loupe returns to when a mode opened it (Cull mode's Space), instead of the grid.
 * Kept only while the person stays in the Loupe (or its Edit): any other screen forgets it, so a
 * later Loupe opened from the grid doesn't send Esc back to a Cull mode moment long since left
 * (fuzz, 2026-12-01: Space in Cull mode, ⌘1, then Esc in a Loupe opened from the grid).
 */
export function loupeBack<R>() {
  let back: R | null = null;
  return {
    open: (from: R) => void (back = from),
    /** Every route change: leaving the Loupe and Edit drops the way back. */
    moved: (screen: string) => void (screen === 'loupe' || screen === 'edit' || (back = null)),
    /** The Route to return to, once; null means the grid. */
    take: (): R | null => {
      const r = back;
      back = null;
      return r;
    },
  };
}
