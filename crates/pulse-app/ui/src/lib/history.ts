// Pure helpers for the zoomable History charts: a dense time axis (so a chart position is a time), selection to
// range, and keyboard zoom/pan with limits.
import type { HistoryPoint } from './types';

export interface Range {
  from: number;
  to: number;
}

export const MIN_SPAN = 10 * 60_000;
const DAY = 86_400_000;

/** One value per bucket from `from` to `to`, with null where nothing was stored. */
export function densify<T>(points: readonly HistoryPoint[], range: Range, bucketMinutes: number, pick: (p: HistoryPoint) => T | null): (T | null)[] {
  const width = Math.max(1, bucketMinutes) * 60_000;
  const first = Math.floor(range.from / width) * width;
  const n = Math.max(1, Math.min(5000, Math.floor((range.to - first) / width) + 1));
  const out: (T | null)[] = new Array(n).fill(null);
  for (const p of points) {
    const i = Math.round((p.At - first) / width);
    if (i >= 0 && i < n) out[i] = pick(p);
  }
  return out;
}

/** A selection between two fractions of the chart width, as a time range (at least MIN_SPAN wide). */
export function selection(f0: number, f1: number, range: Range): Range | null {
  const a = Math.max(0, Math.min(1, Math.min(f0, f1)));
  const b = Math.max(0, Math.min(1, Math.max(f0, f1)));
  if (b - a < 0.01) return null;
  const span = range.to - range.from;
  const r = { from: Math.round(range.from + a * span), to: Math.round(range.from + b * span) };
  return widen(r, MIN_SPAN);
}

function widen(r: Range, min: number): Range {
  const span = r.to - r.from;
  if (span >= min) return r;
  const mid = (r.from + r.to) / 2;
  return { from: Math.round(mid - min / 2), to: Math.round(mid + min / 2) };
}

/** Keeps a range inside [now − limitDays, now]. */
export function clamp(r: Range, now: number, limitDays: number): Range {
  const earliest = now - limitDays * DAY;
  let { from, to } = widen(r, MIN_SPAN);
  const span = Math.min(to - from, now - earliest);
  if (to > now) { to = now; from = to - span; }
  if (from < earliest) { from = earliest; to = from + span; }
  return { from: Math.round(from), to: Math.round(to) };
}

export function zoom(r: Range, factor: number, now: number, limitDays: number): Range {
  const mid = (r.from + r.to) / 2;
  const half = ((r.to - r.from) * factor) / 2;
  return clamp({ from: mid - half, to: mid + half }, now, limitDays);
}

export function pan(r: Range, fraction: number, now: number, limitDays: number): Range {
  const shift = (r.to - r.from) * fraction;
  return clamp({ from: r.from + shift, to: r.to + shift }, now, limitDays);
}
