// Blend modes as Deep mode's Layers name them; the engine's `Blend` enum, W3C formulas.
import type { BlendMode } from './types';

export const BLENDS: { value: BlendMode; label: string; short: string }[] = [
  { value: 'normal', label: 'Normal', short: '' },
  { value: 'multiply', label: 'Multiply', short: 'Mult' },
  { value: 'screen', label: 'Screen', short: 'Scrn' },
  { value: 'overlay', label: 'Overlay', short: 'Ovly' },
  { value: 'softLight', label: 'Soft Light', short: 'Soft' },
  { value: 'luminosity', label: 'Luminosity', short: 'Lum' },
  { value: 'color', label: 'Color', short: 'Col' },
];
