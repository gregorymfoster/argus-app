// A moment is named by when it was shot ("2:14 PM"), not by its place in the list ("Moment 7"):
// the time tells moments apart and matches what the person remembers (Greg, 2026-11-29).
// Pure: the camera's own clock as written, no time zone maths.

/** "2:14 PM" from "2026-10-12 14:14:05" or "2026-10-12T14:14:05"; null when there is no time in it. */
export function clockOf(captured: string | null | undefined): string | null {
  const m = captured?.match(/[T ](\d{1,2}):(\d{2})/);
  if (!m) return null;
  const h = Number(m[1]);
  if (h > 23 || Number(m[2]) > 59) return null;
  return `${h % 12 || 12}:${m[2]} ${h < 12 ? 'AM' : 'PM'}`;
}

/** The demo Shoot has no capture times: one frame about every 47 s from 2:14 PM, by its place in the Shoot. */
export function demoCaptured(index: number): string {
  const s = 14 * 3600 + 14 * 60 + index * 47;
  const two = (n: number) => String(n).padStart(2, '0');
  return `2026-10-12 ${two(Math.floor(s / 3600) % 24)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
}
