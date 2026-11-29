// Column sets shared by the app and process tables.
import type { Column } from '../components/DataTable.svelte';
import { bytes, count, pct, rate } from './format';
import type { AppRow, ProcessRow } from './types';

const GB = 1024 ** 3;

export const appKey = (a: AppRow) => a.Identity;
export const processRowKey = (p: ProcessRow) => `${p.Pid}:${p.Created}`;

const cpuText = (a: AppRow) => (a.CpuPartial && a.Cpu != null ? `≥ ${pct(a.Cpu)}` : pct(a.Cpu));

export const appColumns = {
  name: { key: 'name', label: 'App', cls: 'name', value: (a) => a.Name, text: (a) => a.Name } as Column<AppRow>,
  cpu: { key: 'cpu', label: 'CPU', numeric: true, value: (a) => a.Cpu, text: cpuText, bar: { value: (a) => a.Cpu, max: 50, color: 'cpu' } } as Column<AppRow>,
  memory: { key: 'memory', label: 'Memory', numeric: true, value: (a) => a.PrivateBytes, text: (a) => bytes(a.PrivateBytes), bar: { value: (a) => a.PrivateBytes, max: 4 * GB, color: 'mem' } } as Column<AppRow>,
  processes: { key: 'processes', label: 'Processes', numeric: true, value: (a) => a.Processes, text: (a) => count(a.Processes) } as Column<AppRow>,
};

export const processColumns: Column<ProcessRow>[] = [
  { key: 'name', label: 'Process', cls: 'name', value: (p) => p.Name, text: (p) => p.Name },
  { key: 'pid', label: 'PID', numeric: true, value: (p) => p.Pid, text: (p) => String(p.Pid) },
  { key: 'cpu', label: 'CPU', numeric: true, value: (p) => p.Cpu, text: (p) => pct(p.Cpu), bar: { value: (p) => p.Cpu, max: 50, color: 'cpu' } },
  { key: 'memory', label: 'Memory', numeric: true, value: (p) => p.PrivateBytes, text: (p) => bytes(p.PrivateBytes), bar: { value: (p) => p.PrivateBytes, max: 4 * GB, color: 'mem' } },
  { key: 'io', label: 'I/O', numeric: true, value: (p) => p.IoRate, text: (p) => rate(p.IoRate) },
  { key: 'threads', label: 'Threads', numeric: true, value: (p) => p.Threads, text: (p) => count(p.Threads) },
];
