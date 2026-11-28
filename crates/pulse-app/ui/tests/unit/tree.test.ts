import { describe, expect, it } from 'vitest';
import { descendantCount, flatten } from '../../src/lib/tree';
import type { ProcessRow, TreeLink } from '../../src/lib/types';

const p = (Pid: number, Created: string, Name: string): ProcessRow => ({ Pid, Created, Name, Path: null, Cpu: null, WorkingSet: null, PrivateBytes: null, Threads: null, Status: 'running', ReadBytes: null, WriteBytes: null, IoRate: null });
const l = (pid: number, created: string, parentPid: number | null = null, parentCreated: string | null = null): TreeLink => ({ pid, created, parentPid, parentCreated });

describe('process tree', () => {
  const procs = [p(20, '200', 'node'), p(10, '100', 'pwsh'), p(30, '300', 'esbuild'), p(40, '250', 'worker'), p(50, '50', 'svc')];
  const links = [l(20, '200', 10, '100'), l(10, '100'), l(30, '300', 20, '200'), l(40, '250', 20, '200'), l(50, '50'), l(60, '1', 10, '100')];

  it('lists roots oldest first with children under them', () => {
    const rows = flatten(procs, links);
    expect(rows.map((r) => `${'-'.repeat(r.depth)}${r.row.Name}`)).toEqual(['svc', 'pwsh', '-node', '--worker', '--esbuild']);
    expect(rows.find((r) => r.row.Name === 'node')!.children).toBe(2);
    expect(descendantCount(rows, 10, '100')).toBe(3);
    expect(descendantCount(rows, 30, '300')).toBe(0);
  });

  it('a link to a parent that is not in the snapshot makes a root', () => {
    const rows = flatten([p(1, '5', 'a')], [l(1, '5', 9, '1')]);
    expect(rows).toEqual([{ row: p(1, '5', 'a'), depth: 0, children: 0, order: 0 }]);
  });
});
