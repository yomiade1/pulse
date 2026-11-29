import { describe, expect, it } from 'vitest';
import { compare, filterRows, nextSort, reconcile, sortRows } from '../../src/lib/table';

interface R { id: string; cpu: number | null; name: string }
const rows: R[] = [
  { id: 'a', cpu: 5, name: 'node' },
  { id: 'b', cpu: null, name: 'Chrome' },
  { id: 'c', cpu: 12, name: 'code' },
  { id: 'd', cpu: 5, name: 'app10' },
  { id: 'e', cpu: 1, name: 'app9' },
];

describe('sorting', () => {
  it('puts unknown values last in both directions', () => {
    const desc = sortRows(rows, (r) => r.cpu, -1, (r) => r.id).map((r) => r.id);
    const asc = sortRows(rows, (r) => r.cpu, 1, (r) => r.id).map((r) => r.id);
    expect(desc).toEqual(['c', 'a', 'd', 'e', 'b']);
    expect(asc).toEqual(['e', 'a', 'd', 'c', 'b']);
  });

  it('sorts text case-insensitively and numerically', () => {
    const byName = sortRows(rows, (r) => r.name, 1, (r) => r.id).map((r) => r.name);
    expect(byName).toEqual(['app9', 'app10', 'Chrome', 'code', 'node']);
    expect(compare('a', 'B', 1)).toBeLessThan(0);
    expect(compare(false, true, 1)).toBeLessThan(0);
  });

  it('flips the same column and starts numbers descending', () => {
    expect(nextSort({ key: 'cpu', dir: -1 }, 'cpu', true)).toEqual({ key: 'cpu', dir: 1 });
    expect(nextSort({ key: 'cpu', dir: -1 }, 'name', false)).toEqual({ key: 'name', dir: 1 });
    expect(nextSort({ key: 'name', dir: 1 }, 'mem', true)).toEqual({ key: 'mem', dir: -1 });
  });
});

describe('filtering', () => {
  it('matches any text column, case-insensitively', () => {
    expect(filterRows(rows, 'CO', [(r) => r.name]).map((r) => r.id)).toEqual(['c']);
    expect(filterRows(rows, '  ', [(r) => r.name])).toHaveLength(5);
  });
});

describe('reconcile (order pauses while interacting)', () => {
  it('uses the sorted order when not paused', () => {
    expect(reconcile(['a', 'b'], ['b', 'a'], false)).toEqual(['b', 'a']);
  });

  it('keeps previous positions while paused, drops gone rows and appends new ones', () => {
    expect(reconcile(['a', 'b', 'c'], ['c', 'x', 'a'], true)).toEqual(['a', 'c', 'x']);
  });

  it('uses the sorted order for the first render even when paused', () => {
    expect(reconcile([], ['b', 'a'], true)).toEqual(['b', 'a']);
  });
});
