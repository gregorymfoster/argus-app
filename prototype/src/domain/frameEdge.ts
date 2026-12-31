import type { Crop } from './types';

/** The biggest render the open Photo gets at Fit: twice the view render, so it is cheap and stays in the engine's cache. */
export const FIT_EDGE = 3072;

interface Shown {
  /** Long edge the photo covers on screen, in device pixels. */
  covers: number;
  zoomed: boolean;
  crop?: Crop;
  /** Width over height of the upright, uncropped photo. */
  aspect: number;
  /** AI Denoise is on and only its view-size base is made. */
  viewBaseOnly: boolean;
}

/**
 * The long edge to render the open Photo's whole frame at, so that it looks sharp on this
 * screen; 0 when the view render is all it should get. The engine crops after it renders,
 * so a crop needs a bigger frame to cover the same pixels.
 */
export function frameEdge({ covers, zoomed, crop, aspect, viewBaseOnly }: Shown): number {
  // A render past the view size queues the bigger Denoise bases; only a zoom should (GLOSSARY "AI Denoise").
  if (!zoomed && viewBaseOnly) return 0;
  const a = (crop?.turns ?? 0) % 2 ? 1 / aspect : aspect;
  const kept = crop ? Math.max(crop.w * a, crop.h) / Math.max(a, 1) : 1;
  const edge = Math.round(covers / kept);
  return zoomed ? edge : Math.min(edge, FIT_EDGE);
}
