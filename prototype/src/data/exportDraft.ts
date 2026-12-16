import { PHOTO_BY_ID, SHOOT } from './shoot';

// Keep one review per window. A new Library or Shoot cannot inherit the
// previous selection. Settings, including the destination, already persist.
type Draft = { shoot: string; ids: string[]; firstPreview?: string; out: Set<string>; focus: string | null; top: number };
let last: Draft | undefined;
// Only an Edit detour should change what the Export tab opens.
if (typeof window !== 'undefined') window.addEventListener('hashchange', () => {
  if (!/^#\/(edit|export)(\/|$)/.test(location.hash)) forgetExport();
});

export function rememberExport(ids: string[], out: Set<string>, focus: string | null, top: number) {
  last = ids.length ? { shoot: SHOOT.id, ids, firstPreview: PHOTO_BY_ID[ids[0]]?.preview, out, focus, top } : undefined;
}

export function exportDraft(ids?: string[]) {
  const saved = last;
  if (!saved || saved.shoot !== SHOOT.id) return;
  const first = PHOTO_BY_ID[saved.ids[0]];
  if (first && first.preview !== saved.firstPreview) return;
  if (ids && (saved.ids.length !== ids.length || ids.some((id, i) => id !== saved.ids[i]))) return;
  return saved;
}

export function forgetExport() {
  last = undefined;
}
