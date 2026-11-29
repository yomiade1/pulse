// The process tree as the page lists it: depth-first from the roots (oldest first), with each row's depth and
// number of direct children. Links come from the engine, already checked by creation time.
import type { ProcessRow, TreeLink } from './types';

export interface TreeRow {
  row: ProcessRow;
  depth: number;
  children: number;
  order: number;
}

const id = (pid: number, created: string) => `${pid}:${created}`;

export function flatten(processes: readonly ProcessRow[], links: readonly TreeLink[]): TreeRow[] {
  const known = new Map(processes.map((p) => [id(p.Pid, p.Created), p]));
  const parentOf = new Map<string, string>();
  for (const l of links) {
    if (l.parentPid != null && l.parentCreated != null && known.has(id(l.parentPid, l.parentCreated))) {
      parentOf.set(id(l.pid, l.created), id(l.parentPid, l.parentCreated));
    }
  }
  const kids = new Map<string, ProcessRow[]>();
  const roots: ProcessRow[] = [];
  for (const p of processes) {
    const parent = parentOf.get(id(p.Pid, p.Created));
    if (parent) kids.set(parent, [...(kids.get(parent) ?? []), p]);
    else roots.push(p);
  }
  const byAge = (a: ProcessRow, b: ProcessRow) => (BigInt(a.Created) < BigInt(b.Created) ? -1 : BigInt(a.Created) > BigInt(b.Created) ? 1 : a.Pid - b.Pid);
  const out: TreeRow[] = [];
  const visit = (p: ProcessRow, depth: number) => {
    const k = id(p.Pid, p.Created);
    const children = (kids.get(k) ?? []).sort(byAge);
    out.push({ row: p, depth, children: children.length, order: out.length });
    if (depth < 64) for (const c of children) visit(c, depth + 1);
  };
  for (const r of roots.sort(byAge)) visit(r, 0);
  return out;
}

/** Number of descendants of a process (all levels). */
export function descendantCount(rows: readonly TreeRow[], pid: number, created: string): number {
  const i = rows.findIndex((r) => r.row.Pid === pid && r.row.Created === created);
  if (i < 0) return 0;
  let n = 0;
  for (let j = i + 1; j < rows.length && rows[j].depth > rows[i].depth; j++) n++;
  return n;
}
