import { describe, expect, it } from 'vitest';
import { ago, baseName, bytes, clock, count, duration, pct, plural, rate, ticksToDate } from '../../src/lib/format';

describe('format', () => {
  it('shows unknown values as a dash, never zero', () => {
    for (const f of [bytes, rate, pct, duration, count]) {
      expect(f(null)).toBe('—');
      expect(f(undefined)).toBe('—');
    }
    expect(bytes(Number.NaN)).toBe('—');
    expect(clock('not a date')).toBe('—');
  });

  it('formats bytes in binary units', () => {
    expect(bytes(0)).toBe('0 B');
    expect(bytes(1023)).toBe('1023 B');
    expect(bytes(1536)).toBe('2 KB');
    expect(bytes(5.5 * 1024 ** 2)).toBe('5.5 MB');
    expect(bytes(32 * 1024 ** 3)).toBe('32.0 GB');
    expect(bytes(953 * 1024 ** 3)).toBe('953 GB');
    expect(bytes(2 * 1024 ** 4)).toBe('2.0 TB');
    expect(rate(420 * 1024)).toBe('420 KB/s');
  });

  it('formats percentages with one decimal below ten', () => {
    expect(pct(0)).toBe('0.0%');
    expect(pct(9.94)).toBe('9.9%');
    expect(pct(18.4)).toBe('18%');
    expect(pct(100)).toBe('100%');
  });

  it('formats durations and counts', () => {
    expect(duration(40)).toBe('40 s');
    expect(duration(12 * 60 + 5)).toBe('12 min');
    expect(duration(5 * 3600 + 2 * 60)).toBe('5 h 2 min');
    expect(duration(3 * 86400 + 4 * 3600)).toBe('3 d 4 h');
    expect(duration(86400)).toBe('1 d');
    expect(count(3912)).toBe('3,912');
    expect(plural(1, 'process', 'processes')).toBe('1 process');
    expect(plural(2, 'app')).toBe('2 apps');
    expect(ago(Date.now() - 12_000, Date.now())).toBe('12 s ago');
  });

  it('converts string ticks beyond 2^53 to dates', () => {
    // 2026-01-01T00:00:00Z
    expect(ticksToDate('639028224000000000')?.toISOString()).toBe('2026-01-01T00:00:00.000Z');
    expect(ticksToDate('abc')).toBeNull();
    expect(ticksToDate(null)).toBeNull();
  });

  it('takes the base name of Windows paths', () => {
    expect(baseName('C:\\Program Files\\nodejs\\node.exe')).toBe('node.exe');
    expect(baseName(null)).toBe('');
  });
});
