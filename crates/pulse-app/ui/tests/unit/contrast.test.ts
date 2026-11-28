// U3: every text colour in every theme reaches 4.5:1 against each surface it is drawn on. The tokens are read
// from the stylesheet itself so a change to a colour is checked here.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync(new URL('../../src/styles/tokens.css', import.meta.url), 'utf8');

function block(selector: string): Record<string, string> {
  const start = css.indexOf(selector);
  const open = css.indexOf('{', start);
  const close = css.indexOf('}', open);
  const out: Record<string, string> = {};
  for (const m of css.slice(open + 1, close).matchAll(/--([\w-]+):\s*(#[0-9A-Fa-f]{6})/g)) out[m[1]] = m[2];
  return out;
}

function luminance(hex: string): number {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const [r, g, b] = c.map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function ratio(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

const themes = { light: block(':root {'), dark: block(':root[data-theme="dark"]') };

// [foreground, backgrounds it appears on]
const pairs: [string, string[]][] = [
  ['text', ['bg', 'win', 'surface', 'surface2', 'accent-soft']],
  ['muted', ['win', 'surface', 'surface2']],
  ['accent', ['win', 'surface', 'surface2', 'accent-soft']],
  ['on-accent', ['accent']],
  ['cpu', ['surface', 'surface2']],
  ['mem', ['surface', 'surface2']],
  ['gpu', ['surface', 'surface2']],
  ['disk', ['surface', 'surface2']],
  ['net', ['surface', 'surface2']],
  ['batt', ['surface', 'surface2']],
  ['ok', ['ok-soft', 'surface']],
  ['warn', ['warn-soft', 'surface']],
  ['crit', ['crit-soft', 'surface']],
  ['win', ['text']], // toasts
  ['surface', ['crit']], // danger button
];

describe('colour contrast (U3)', () => {
  for (const [name, t] of Object.entries(themes)) {
    it(`${name} theme defines every token`, () => {
      for (const [fg, bgs] of pairs) for (const k of [fg, ...bgs]) expect(t[k], `${name} --${k}`).toMatch(/^#/);
    });
    for (const [fg, bgs] of pairs) {
      for (const bg of bgs) {
        it(`${name}: --${fg} on --${bg} ≥ 4.5:1`, () => {
          expect(ratio(t[fg], t[bg])).toBeGreaterThanOrEqual(4.5);
        });
      }
    }
  }

  it('the dark tokens for System and Dark are identical', () => {
    expect(block(':root:not([data-theme="light"])')).toEqual(themes.dark);
  });
});
