// Photos whose RAW data turns to noise or another photo partway down (a failing card),
// from the engine's `damaged_photos`. Filled when a RAW's preview is rendered, so it is
// polled while a Shoot is open. The grid badges them; the open Shoot warns until dismissed.

import { useEffect, useMemo } from 'react';
import { toast } from 'sonner';
import { usePoll } from './poll';
import { LIVE, liveShootId } from './live';
import { PHOTOS } from './shoot';
import { STRESS } from './demo';

export interface DamagedPhoto {
  photo_id: number;
  file_name: string;
  /** How far down the sensor it starts, 0..1. */
  from: number;
  /** The share of rows lost, 0..1. */
  share: number;
}

const pct = (d: DamagedPhoto) => Math.round(d.share * 100);
const stem = (n: string) => n.replace(/\.[^.]+$/, '');

/** The tile badge's tooltip. */
export const damagedTitle = (d: DamagedPhoto) => `Damaged: bottom ${pct(d)}% isn't the photo (failing card?)`;

/** The warning for a Shoot's damaged Photos. */
export function damagedText(list: DamagedPhoto[]): string {
  const advice = 'The card they came from may be failing. Keep the card and don\'t format it until you\'ve checked them on the camera.';
  if (list.length === 1) {
    const d = list[0];
    return `${stem(d.file_name)} is damaged: its bottom ${pct(d)}% isn't the photo. The card it came from may be failing. Keep the card and don't format it until you've checked it on the camera.`;
  }
  const names = list.slice(0, 3).map((d) => stem(d.file_name)).join(', ');
  return `${list.length} photos in this Shoot are damaged (${names}${list.length > 3 ? ', …' : ''}). ${advice}`;
}

// `?stress=1`'s one damaged Photo, so the badge shows in the layout check's screenshots.
const DEMO: DamagedPhoto[] = LIVE || !STRESS ? [] : [{ photo_id: 0, file_name: PHOTOS[0]?.file ?? 'DSC08001.ARW', from: 0.56, share: 0.44 }];

function useDamagedList(): DamagedPhoto[] | undefined {
  const rows = usePoll<DamagedPhoto[]>(LIVE ? 'damaged_photos' : null, { shoot_id: liveShootId() || undefined }, 30000);
  return LIVE ? rows : DEMO;
}

/** Damaged Photos of the open Shoot, by Photo id, for the grid's badges. */
export function useDamaged(): (id: string) => DamagedPhoto | null {
  const rows = useDamagedList();
  const by = useMemo(() => new Map((rows ?? []).map((d) => [LIVE ? String(d.photo_id) : `p${d.photo_id}`, d])), [rows]);
  return (id: string) => by.get(id) ?? null;
}

const seenKey = (shoot: number) => `argus:damaged-seen:${shoot}`;

function seen(shoot: number): Set<number> {
  try {
    return new Set(JSON.parse(localStorage.getItem(seenKey(shoot)) ?? '[]') as number[]);
  } catch {
    return new Set();
  }
}

function remember(shoot: number, ids: number[]) {
  try {
    localStorage.setItem(seenKey(shoot), JSON.stringify(ids));
  } catch {
    // No storage: it shows again after a reload.
  }
}

/** Live: a persistent warning while the open Shoot has damaged Photos. Dismissing it is
 *  remembered per Shoot; a Photo found damaged later shows it again. */
export function useDamagedWarning() {
  const rows = useDamagedList();
  const shoot = liveShootId();
  useEffect(() => {
    if (!LIVE || !shoot || !rows?.length) return;
    const dismissed = seen(shoot);
    if (rows.every((d) => dismissed.has(d.photo_id))) return;
    toast.warning(damagedText(rows), {
      id: `damaged-${shoot}`,
      duration: Infinity,
      closeButton: true,
      onDismiss: () => remember(shoot, rows.map((d) => d.photo_id)),
    });
  }, [rows, shoot]);
}
