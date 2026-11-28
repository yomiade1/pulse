import { describe, expect, it } from 'vitest';
import { clamp, densify, MIN_SPAN, pan, selection, zoom } from '../../src/lib/history';
import type { HistoryPoint } from '../../src/lib/types';

const H = 3_600_000;
const p = (At: number, Cpu: number | null): HistoryPoint => ({ At, Cpu, Memory: null, Download: null, Upload: null, ObservedSeconds: 60 });

describe('history helpers', () => {
  it('densify places points on a time axis with gaps as null', () => {
    const data = densify([p(0, 1), p(2 * 60_000, 3)], { from: 0, to: 4 * 60_000 }, 1, (x) => x.Cpu);
    expect(data).toEqual([1, null, 3, null, null]);
  });

  it('selection maps chart fractions to time and ignores tiny drags', () => {
    const r = { from: 0, to: 24 * H };
    expect(selection(0.75, 0.25, r)).toEqual({ from: 6 * H, to: 18 * H });
    expect(selection(0.5, 0.505, r)).toBeNull();
    const narrow = selection(0.5, 0.52, { from: 0, to: H })!;
    expect(narrow.to - narrow.from).toBe(MIN_SPAN);
  });

  it('zoom and pan stay inside retention and never past now', () => {
    const now = 100 * H;
    const r = { from: now - 24 * H, to: now };
    expect(zoom(r, 0.5, now, 30)).toEqual({ from: now - 18 * H, to: now - 6 * H });
    expect(zoom(r, 100, now, 7)).toEqual({ from: now - 7 * 24 * H, to: now });
    expect(pan(r, 0.5, now, 30)).toEqual(r);
    expect(pan(r, -0.5, now, 30)).toEqual({ from: now - 36 * H, to: now - 12 * H });
    expect(clamp({ from: now - 1000, to: now - 500 }, now, 30).to - clamp({ from: now - 1000, to: now - 500 }, now, 30).from).toBe(MIN_SPAN);
  });
});
