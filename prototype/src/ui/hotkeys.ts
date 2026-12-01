// The app's only door to react-hotkeys-hook (scripts/design-lint.mjs fails a direct import).
//
// The library counts a bare modifier keydown as a match for any one-key hotkey whose key it
// thinks is still held. After ⌘Z on a Mac it does think Z is held (macOS sends no keyup for a
// key pressed with ⌘), so the next ⌘ alone fired Z (Pick) with no Verdict: an error toast
// and a Photo set to Unflagged (2026-11-30). Here a bare Meta, Control, Shift or Alt keydown
// never fires a hotkey; combos like ⌘Z still do, on the Z keydown.

import { useHotkeys as useLibraryHotkeys, type Options } from 'react-hotkeys-hook';

type Keys = Parameters<typeof useLibraryHotkeys>[0];
type Callback = Parameters<typeof useLibraryHotkeys>[1];
type Deps = readonly unknown[];

const MODIFIERS = new Set(['Meta', 'Control', 'Shift', 'Alt', 'AltGraph', 'OS', 'Fn']);

/** A keydown or keyup of a modifier key on its own. */
export const isBareModifier = (e: KeyboardEvent) => MODIFIERS.has(e.key);

// One wrapper per caller's ignoreEventWhen, so the options stay equal from render to render
// (the library compares them deeply and re-subscribes when a function changes).
const wrapped = new WeakMap<NonNullable<Options['ignoreEventWhen']>, NonNullable<Options['ignoreEventWhen']>>();
const ignoreBare: NonNullable<Options['ignoreEventWhen']> = (e) => isBareModifier(e);
const ignoring = (own: Options['ignoreEventWhen']) => {
  if (!own) return ignoreBare;
  let w = wrapped.get(own);
  if (!w) {
    w = (e) => isBareModifier(e) || own(e);
    wrapped.set(own, w);
  }
  return w;
};

export function useHotkeys(keys: Keys, callback: Callback, a?: Options | Deps, b?: Options | Deps) {
  const options = (Array.isArray(a) ? b : a) as Options | undefined;
  const deps = (Array.isArray(a) ? a : Array.isArray(b) ? b : undefined) as unknown[] | undefined;
  return useLibraryHotkeys(keys, callback, { ...options, ignoreEventWhen: ignoring(options?.ignoreEventWhen) }, deps);
}
