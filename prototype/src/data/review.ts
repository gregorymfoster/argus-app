import { selectionClipboard } from './shell';
import { toast } from 'sonner';
import { call } from './backend';
import { LIVE, liveShootId, openShoot } from './live';
import { conflicts } from './liveEdit';
import { editsSaved } from '../store/library';
import { PHOTO_BY_ID } from './shoot';
import { go } from '../router';
import type { Photo } from '../domain/types';
import { errorText } from './errors';

type Review = { selection: string; photo_ids: number[]; revisions: Record<string, string> };
export async function review(ids: string[], { picksOf, short }: { picksOf?: number; short?: boolean } = {}) {
  if (!ids.length) throw new Error('Select Photos first.');
  await editsSaved(ids);
  const dirty = ids.filter((id) => conflicts.has(id));
  if (dirty.length) throw new Error('Resolve unsaved edits on Photos ' + dirty.join(', '));
  const source = picksOf ? { picks_of: picksOf } : { photo_ids: ids.map(Number) };
  const reviewed = await call<Review>('review_selection', { ...source, short });
  // The handoff must describe the same Picks, in the same order, as the window.
  if (picksOf && (reviewed.photo_ids.length !== ids.length || reviewed.photo_ids.some((id, i) => id !== Number(ids[i])))) {
    throw new Error('Picks changed. Review them again before copying.');
  }
  return reviewed;
}

async function copy(ids: string[], picksOf?: number) {
  const { selection } = await review(ids, { picksOf, short: !!picksOf || ids.length > 8 });
  await selectionClipboard(selection);
  toast('Copied selection · ' + ids.length);
}

async function open() {
  const selection = await selectionClipboard();
  const result = await call<Review>('review_selection', { selection });
  await openReview(result.photo_ids);
}

async function takeOver(picks: Photo[]) {
  const shoot = liveShootId();
  if (!shoot) throw new Error('Open a Shoot to review its remaining Picks.');
  await editsSaved(picks.map((p) => p.id));
  const status = await call<{ shoot: { remaining_ids: number[] } }>('agent_status', { shoot_id: shoot });
  if (liveShootId() !== shoot) return;
  const ids = status.shoot.remaining_ids;
  if (!ids.length) return void toast('No Picks left to review.');
  await openReview(ids);
}

async function openReview(photoIds: number[]) {
  const ids = photoIds.map(String);
  const route = ids.length === 1 ? '#/edit/' + ids[0] : '#/moments/sel/' + ids.join(',');
  if (ids.every((id) => PHOTO_BY_ID[id])) location.hash = route;
  else await openShoot('all', route);
}

export function reviewCommands(selected: () => string[], picks: Photo[]) {
  const groups = new Map<string, Photo[]>();
  for (const p of picks) {
    if (!p.stackId) continue;
    const key = [p.shootId, p.stackId].join('/');
    groups.set(key, [...(groups.get(key) ?? []), p]);
  }
  const failure = (e: unknown) => toast.error(errorText(e));
  const pairs = [...groups.values()].filter((group) => group.length > 1);
  return [
    ...(LIVE ? [
      { label: 'Copy selection for assistant', run: () => void copy(selected()).catch(failure) },
      { label: 'Copy Picks for assistant', run: () => void copy(picks.map((p) => p.id), liveShootId()).catch(failure) },
      { label: 'Open selection from clipboard', run: () => void open().catch(failure) },
      { label: 'Take over remaining Picks', run: () => void takeOver(picks).catch(failure) },
    ] : []),
    ...pairs.map((group) => ({
      label: 'Compare Picks · ' + group.map((p) => p.file).join(', '),
      run: () => go({ name: 'moments', ids: group.map((p) => p.id) }),
    })),
  ];
}
