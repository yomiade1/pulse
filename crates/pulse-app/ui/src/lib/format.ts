// Display formatting. Unknown values render as an em dash, never as zero.

export const DASH = '—';
const UNITS = ['B', 'KB', 'MB', 'GB', 'TB'];

export function bytes(v: number | null | undefined, digits = 1): string {
  if (v == null || !Number.isFinite(v)) return DASH;
  let n = Math.abs(v);
  let i = 0;
  while (n >= 1024 && i < UNITS.length - 1) {
    n /= 1024;
    i++;
  }
  const sign = v < 0 ? '-' : '';
  // Bytes and kilobytes are shown whole; larger units keep one decimal below 100.
  const d = i < 2 || n >= 100 ? 0 : digits;
  return `${sign}${n.toFixed(d)} ${UNITS[i]}`;
}

export function rate(v: number | null | undefined): string {
  return v == null || !Number.isFinite(v) ? DASH : `${bytes(v)}/s`;
}

export function pct(v: number | null | undefined): string {
  if (v == null || !Number.isFinite(v)) return DASH;
  return `${v.toFixed(v < 10 ? 1 : 0)}%`;
}

const grouped = new Intl.NumberFormat('en-US');
export function count(n: number | null | undefined): string {
  return n == null ? DASH : grouped.format(n);
}

export function plural(n: number, one: string, many = `${one}s`): string {
  return `${count(n)} ${n === 1 ? one : many}`;
}

/** .NET ticks (100 ns since 0001-01-01 UTC) as a decimal string, to a Date. */
export function ticksToDate(ticks: string | null | undefined): Date | null {
  if (!ticks || !/^\d+$/.test(ticks)) return null;
  const unixTicks = BigInt(ticks) - 621355968000000000n;
  return new Date(Number(unixTicks / 10000n));
}

export function duration(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return DASH;
  const s = Math.floor(seconds);
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return h ? `${d} d ${h} h` : `${d} d`;
  if (h > 0) return m ? `${h} h ${m} min` : `${h} h`;
  if (m > 0) return `${m} min`;
  return `${s} s`;
}

const two = (n: number) => String(n).padStart(2, '0');

/** Local wall-clock time as HH:MM:SS. */
export function clock(d: Date | string | number | null | undefined): string {
  if (d == null) return DASH;
  const t = d instanceof Date ? d : new Date(d);
  if (Number.isNaN(t.getTime())) return DASH;
  return `${two(t.getHours())}:${two(t.getMinutes())}:${two(t.getSeconds())}`;
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
export function dateTime(d: Date | string | number | null | undefined): string {
  if (d == null) return DASH;
  const t = d instanceof Date ? d : new Date(d);
  if (Number.isNaN(t.getTime())) return DASH;
  return `${t.getDate()} ${MONTHS[t.getMonth()]} ${two(t.getHours())}:${two(t.getMinutes())}`;
}

/** "12 s ago", "3 min ago", "2 h ago", "4 d ago". */
export function ago(then: Date | string | number | null | undefined, now: number = Date.now()): string {
  if (then == null) return DASH;
  const t = then instanceof Date ? then.getTime() : new Date(then).getTime();
  if (Number.isNaN(t)) return DASH;
  return `${duration(Math.max(0, (now - t) / 1000))} ago`;
}

/** The file name part of a Windows or POSIX path. */
export function baseName(path: string | null | undefined): string {
  if (!path) return '';
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

export function capitalise(s: string): string {
  return s ? s[0].toUpperCase() + s.slice(1) : s;
}
