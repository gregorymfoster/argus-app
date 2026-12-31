/** Long edge of the open Photo's view render; the engine caps it at 1536. */
export const VIEW_EDGE = 1536;
/** Long edge of the small Drag preview (GLOSSARY.md), a quarter of the pixels. */
export const DRAG_PREVIEW_EDGE = 768;
/** A view-size render this quick keeps up with a drag: 30 photo updates a second. */
const KEEPS_UP_MS = 33;
/** Once a drag is sharp it gets some slack, so it doesn't flicker between the two sizes. */
const FALLS_BEHIND_MS = 50;

/**
 * Which size the next Drag preview is drawn at: view size while this Mac draws this Recipe
 * fast enough, the small one otherwise. Judged by the quickest of the last three renders, so
 * one slow render (a RAW's first, a busy moment) changes nothing.
 */
export function dragPace() {
  let costs: number[] = [];
  let edge = DRAG_PREVIEW_EDGE;
  return {
    /** A render at `size` took `ms`, there and back. */
    took(size: number, ms: number) {
      costs = [...costs.slice(-2), ms * (VIEW_EDGE / size) ** 2];
      edge = Math.min(...costs) <= (edge === VIEW_EDGE ? FALLS_BEHIND_MS : KEEPS_UP_MS) ? VIEW_EDGE : DRAG_PREVIEW_EDGE;
    },
    edge: () => edge,
  };
}
