import type { SeriesPoint } from './types';

export function seriesOf(points: readonly SeriesPoint[], pick: (p: SeriesPoint) => number | null): (number | null)[] {
  return points.map(pick);
}

export function memoryPercent(p: SeriesPoint, total: number | null): number | null {
  const t = p.memoryTotal ?? total;
  return p.memoryUsed != null && t ? (p.memoryUsed / t) * 100 : null;
}

/** "2 min ago" for the left edge of a live chart, from the sample interval. */
export function spanLabel(points: readonly SeriesPoint[]): string {
  if (points.length < 2) return '';
  const first = points[Math.max(0, points.length - 60)].at;
  const last = points[points.length - 1].at;
  const s = Math.round((last - first) / 1000);
  return s >= 90 ? `${Math.round(s / 60)} min ago` : `${s} s ago`;
}
