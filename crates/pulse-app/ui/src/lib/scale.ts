// Chart scales and geometry. Percent charts use a fixed 0–100 scale. Byte-rate charts use a "nice" scale
// (powers of two over 16 KB/s) that grows at once when exceeded but shrinks only after the data has stayed
// well below it for a while, so a single spike does not flatten the chart and the axis does not jitter (B14).

export const SLOTS = 60;
const FLOOR = 16 * 1024;

/** The smallest nice value (FLOOR × 2^k) that is at least `v`. */
export function niceCeil(v: number, floor = FLOOR): number {
  if (!Number.isFinite(v) || v <= floor) return floor;
  return floor * 2 ** Math.ceil(Math.log2(v / floor) - 1e-9);
}

export class StableScale {
  max: number;
  private below = 0;
  constructor(
    private floor = FLOOR,
    /** Updates the data must stay under a quarter of the scale before it shrinks. */
    private patience = 15,
  ) {
    this.max = floor;
  }

  update(values: Iterable<number | null | undefined>): number {
    let peak = 0;
    for (const v of values) if (v != null && Number.isFinite(v) && v > peak) peak = v;
    const target = niceCeil(peak, this.floor);
    if (target > this.max) {
      this.max = target;
      this.below = 0;
    } else if (target <= this.max / 4) {
      this.below++;
      if (this.below >= this.patience) {
        this.max = Math.max(target, this.floor);
        this.below = 0;
      }
    } else {
      this.below = 0;
    }
    return this.max;
  }
}

export interface Geometry {
  line: string;
  area: string;
}

/**
 * Line and area paths in a `w`×`h` box for the newest `slots` values, right-aligned so the latest value is at
 * the right edge. Unknown values break the line instead of being drawn as zero.
 */
export function geometry(
  data: readonly (number | null | undefined)[],
  max: number,
  slots = SLOTS,
  w = 100,
  h = 40,
): Geometry {
  const values = data.slice(-slots);
  const step = w / (slots - 1);
  const x0 = w - (values.length - 1) * step;
  const top = 1;
  const usable = h - 2;
  let line = '';
  let area = '';
  let run: string[] = [];
  let runStart = 0;
  const flush = (endX: number) => {
    if (run.length === 0) return;
    line += 'M' + run.join('L');
    area += `M${runStart.toFixed(2)},${h}L` + run.join('L') + `L${endX.toFixed(2)},${h}Z`;
    run = [];
  };
  let lastX = 0;
  values.forEach((v, i) => {
    const x = x0 + i * step;
    if (v == null || !Number.isFinite(v)) {
      flush(lastX);
      return;
    }
    const ratio = max > 0 ? Math.min(1, Math.max(0, v / max)) : 0;
    const y = top + (1 - ratio) * usable;
    if (run.length === 0) runStart = x;
    run.push(`${x.toFixed(2)},${y.toFixed(2)}`);
    lastX = x;
  });
  flush(lastX);
  return { line, area };
}

export interface Summary {
  now: number | null;
  average: number | null;
  peak: number | null;
  low: number | null;
}

export function summarise(data: readonly (number | null | undefined)[]): Summary {
  const known = data.filter((v): v is number => v != null && Number.isFinite(v));
  if (known.length === 0) return { now: null, average: null, peak: null, low: null };
  const last = data[data.length - 1];
  return {
    now: last == null ? null : last,
    average: known.reduce((a, b) => a + b, 0) / known.length,
    peak: Math.max(...known),
    low: Math.min(...known),
  };
}
