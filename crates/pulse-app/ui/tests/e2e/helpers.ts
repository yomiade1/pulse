import { expect, type Page } from '@playwright/test';

/** 2026-11-28T09:00:30Z: 30 s after the first recorded sample, so ages and durations are stable. */
export const NOW = Date.parse('2026-11-28T09:00:30Z');

export type Theme = 'light' | 'dark' | 'forced';

export async function open(page: Page, view = 'overview', opts: { theme?: Theme; query?: string; ticks?: number } = {}) {
  const theme = opts.theme ?? 'light';
  await page.clock.setFixedTime(NOW);
  await page.emulateMedia({
    colorScheme: theme === 'dark' ? 'dark' : 'light',
    forcedColors: theme === 'forced' ? 'active' : 'none',
    reducedMotion: 'reduce',
  });
  const violations: string[] = [];
  page.on('console', (m) => {
    if (m.type() === 'error') violations.push(m.text());
  });
  page.on('pageerror', (e) => violations.push(e.message));
  await page.goto(`/?manual${opts.query ? `&${opts.query}` : ''}#${view}`);
  await expect(page.locator('main h1')).toBeVisible();
  for (let i = 0; i < (opts.ticks ?? 1); i++) await tick(page);
  await page.evaluate(() => document.fonts.ready);
  return violations;
}

export async function tick(page: Page, n = 1) {
  for (let i = 0; i < n; i++) {
    await page.evaluate(() => window.__pulseMock.tick());
  }
  // Let Svelte flush.
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r(null))));
}

export async function calls(page: Page, cmd: string) {
  return page.evaluate((c) => window.__pulseMock.calls.filter((x) => x.cmd === c), cmd);
}

declare global {
  interface Window {
    __pulseMock: { tick: () => void; emit: (e: string, p: unknown) => void; calls: { cmd: string; args?: Record<string, unknown> }[]; frame: () => number };
  }
}
