// The order Shoots are listed in: newest first by when their first Photo was taken, like
// a date-sorted folder list. Sorting by name (names start with a date) put same-day Shoots
// Z to A and trusted a date in the name over the Photos' own (Greg, 2026-12-30). A Shoot
// with no capture time (empty, or the demo) falls back to its name. Two Shoots can share a
// name and time (two Imports on the same afternoon), so ties fall back to the Shoot id,
// newest Import first; without it same-named Shoots swapped places when one was opened.

interface Listed {
  id: string | number;
  name: string;
  /** When the Shoot's first Photo was taken (ISO 8601 local time), if known. */
  taken?: string | null;
}

/** The date a Shoot sorts by: its first capture time, else the date its name starts with. */
function sortDate(s: Listed): string {
  return s.taken || s.name;
}

/** Shoot ids grow with each Import; compare them as numbers when they are numbers. */
function compareIds(a: string | number, b: string | number): number {
  const [x, y] = [Number(a), Number(b)];
  return Number.isFinite(x) && Number.isFinite(y) ? x - y : String(a).localeCompare(String(b));
}

/** Sort comparator for the sidebar and Move to Shoot: newest taken first, then newest id. */
export function newestShootFirst(a: Listed, b: Listed): number {
  return sortDate(b).localeCompare(sortDate(a)) || b.name.localeCompare(a.name) || compareIds(b.id, a.id);
}

/** The Shoot the others join when Combining: the earliest name, then the biggest, then the oldest Import. */
export function earliestShoot<T extends Listed & { count: number }>(shoots: T[]): T {
  return shoots.slice().sort((a, b) => a.name.localeCompare(b.name) || b.count - a.count || compareIds(a.id, b.id))[0];
}
