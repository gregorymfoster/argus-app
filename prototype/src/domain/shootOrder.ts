// The order Shoots are listed in: newest first by name (names start with their date).
// Two Shoots can share a name (two Imports on the same afternoon), so ties fall back to
// the Shoot id, newest Import first. Without it the order of same-named Shoots depended on
// where the open Shoot sat in the input, and they swapped places when one was opened.

interface Listed {
  id: string;
  name: string;
}

/** Shoot ids grow with each Import; compare them as numbers when they are numbers. */
function compareIds(a: string, b: string): number {
  const [x, y] = [Number(a), Number(b)];
  return Number.isFinite(x) && Number.isFinite(y) ? x - y : a.localeCompare(b);
}

/** Sort comparator for the sidebar and Move to Shoot: newest name first, then newest id. */
export function newestShootFirst(a: Listed, b: Listed): number {
  return b.name.localeCompare(a.name) || compareIds(b.id, a.id);
}

/** The Shoot the others join when Combining: the earliest name, then the biggest, then the oldest Import. */
export function earliestShoot<T extends Listed & { count: number }>(shoots: T[]): T {
  return shoots.slice().sort((a, b) => a.name.localeCompare(b.name) || b.count - a.count || compareIds(a.id, b.id))[0];
}
