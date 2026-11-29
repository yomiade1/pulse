// Table logic shared by every list: filtering, sorting with unknown values last, and an order that pauses
// while the person points at or focuses the table so rows never move under the pointer.

export type SortDir = 1 | -1;
export type Sortable = string | number | boolean | null | undefined;

export interface SortState {
  key: string;
  dir: SortDir;
}

export function compare(a: Sortable, b: Sortable, dir: SortDir): number {
  const an = a == null || (typeof a === 'number' && Number.isNaN(a));
  const bn = b == null || (typeof b === 'number' && Number.isNaN(b));
  if (an || bn) return an === bn ? 0 : an ? 1 : -1; // unknown values always last
  if (typeof a === 'string' && typeof b === 'string') {
    return a.localeCompare(b, 'en', { sensitivity: 'base', numeric: true }) * dir;
  }
  return (a < b ? -1 : a > b ? 1 : 0) * dir;
}

export function sortRows<T>(
  rows: readonly T[],
  value: (row: T) => Sortable,
  dir: SortDir,
  key: (row: T) => string,
): T[] {
  // Ties are broken by key so equal rows keep a stable, deterministic order.
  return [...rows].sort((a, b) => compare(value(a), value(b), dir) || key(a).localeCompare(key(b)));
}

export function filterRows<T>(rows: readonly T[], query: string, texts: ((row: T) => string)[]): T[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...rows];
  return rows.filter((r) => texts.some((t) => t(r).toLowerCase().includes(q)));
}

/**
 * The displayed key order. While `paused`, rows keep their previous positions; rows that disappeared are
 * removed and new rows are appended in sorted order. Otherwise the sorted order is used.
 */
export function reconcile(previous: readonly string[], sorted: readonly string[], paused: boolean): string[] {
  if (!paused || previous.length === 0) return [...sorted];
  const present = new Set(sorted);
  const kept = previous.filter((k) => present.has(k));
  const keptSet = new Set(kept);
  return kept.concat(sorted.filter((k) => !keptSet.has(k)));
}

/** The next sort after a header is chosen: the same column flips, a new one starts descending for numbers. */
export function nextSort(current: SortState, key: string, numeric: boolean): SortState {
  if (current.key === key) return { key, dir: current.dir === 1 ? -1 : 1 };
  return { key, dir: numeric ? -1 : 1 };
}
