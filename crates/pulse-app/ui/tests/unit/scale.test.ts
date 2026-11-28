import { describe, expect, it } from 'vitest';
import { geometry, niceCeil, StableScale, summarise } from '../../src/lib/scale';

const KB = 1024;
const MB = 1024 * KB;

describe('niceCeil', () => {
  it('rounds up to 16 KB × 2^k with a floor', () => {
    expect(niceCeil(0)).toBe(16 * KB);
    expect(niceCeil(10 * KB)).toBe(16 * KB);
    expect(niceCeil(16 * KB)).toBe(16 * KB);
    expect(niceCeil(17 * KB)).toBe(32 * KB);
    expect(niceCeil(1 * MB)).toBe(1 * MB);
    expect(niceCeil(1.2 * MB)).toBe(2 * MB);
  });
});

describe('StableScale', () => {
  it('grows at once and shrinks only after sustained low values', () => {
    const s = new StableScale(16 * KB, 3);
    expect(s.update([10 * KB])).toBe(16 * KB);
    expect(s.update([10 * KB, 3 * MB])).toBe(4 * MB);
    // A single quiet sample does not shrink the axis.
    expect(s.update([20 * KB])).toBe(4 * MB);
    expect(s.update([20 * KB])).toBe(4 * MB);
    expect(s.update([20 * KB])).toBe(32 * KB);
  });

  it('does not shrink while values stay above a quarter of the scale', () => {
    const s = new StableScale(16 * KB, 2);
    s.update([4 * MB]);
    for (let i = 0; i < 10; i++) expect(s.update([1.5 * MB])).toBe(4 * MB);
  });

  it('ignores unknown values', () => {
    const s = new StableScale();
    expect(s.update([null, undefined, Number.NaN])).toBe(16 * KB);
  });
});

describe('geometry', () => {
  it('right-aligns a short series so the newest value is at the right edge (B14)', () => {
    const g = geometry([50, 50], 100, 60, 100, 40);
    const points = g.line.slice(1).split('L');
    expect(points).toHaveLength(2);
    expect(points[1].startsWith('100.00,')).toBe(true);
    expect(Number(points[0].split(',')[0])).toBeCloseTo(100 - 100 / 59, 1);
  });

  it('maps values against the given scale and clamps above it', () => {
    const g = geometry([0, 100, 200], 100, 3, 100, 40);
    expect(g.line).toBe('M0.00,39.00L50.00,1.00L100.00,1.00');
    expect(g.area.endsWith('L100.00,40Z')).toBe(true);
  });

  it('breaks the line at unknown values instead of drawing zero', () => {
    const g = geometry([10, null, 20, 30], 100, 4, 30, 40);
    expect(g.line.match(/M/g)).toHaveLength(2);
    expect(g.area.match(/Z/g)).toHaveLength(2);
    expect(geometry([null, null], 100).line).toBe('');
  });

  it('keeps only the newest slots', () => {
    const data = Array.from({ length: 100 }, (_, i) => i);
    expect(geometry(data, 100, 60).line.split('L')).toHaveLength(60);
  });
});

describe('summarise', () => {
  it('reports now, average, peak and low over known values', () => {
    expect(summarise([10, null, 30])).toEqual({ now: 30, average: 20, peak: 30, low: 10 });
    expect(summarise([10, null])).toEqual({ now: null, average: 10, peak: 10, low: 10 });
    expect(summarise([])).toEqual({ now: null, average: null, peak: null, low: null });
  });
});
