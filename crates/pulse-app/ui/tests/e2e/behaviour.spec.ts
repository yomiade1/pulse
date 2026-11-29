// Behaviour that must not regress: in-place updates, paused ordering, honest absent hardware,
// right-aligned stable charts, the strict CSP, toasts instead of dialogs, layout at narrow widths.
import { expect, test } from '@playwright/test';
import { open, tick } from './helpers';

const VIEWS = ['overview', 'processes', 'cpu', 'memory', 'gpu', 'storage', 'network', 'ports', 'projects', 'containers', 'agents', 'devices', 'history', 'settings', 'about'];

test('samples update existing elements instead of rebuilding the view', async ({ page }) => {
  await open(page, 'overview');
  const tile = page.locator('.tile').first();
  const value = tile.locator('.v');
  await page.evaluate(() => {
    (window as unknown as { marks: Element[] }).marks = [
      document.querySelector('.tile .v')!, document.querySelector('.spark path.l')!, document.querySelector('tbody tr')!, document.querySelector('nav.rail')!,
    ];
  });
  const before = await value.innerText();
  const d0 = await tile.locator('path.l').getAttribute('d');
  await tick(page, 4);
  const same = await page.evaluate(() => (window as unknown as { marks: Element[] }).marks.map((m) => m.isConnected));
  expect(same).toEqual([true, true, true, true]);
  expect(await tile.locator('path.l').getAttribute('d')).not.toBe(d0);
  expect(await value.innerText()).not.toBe(before);
});

test('row order pauses while the pointer is over the table and resumes after', async ({ page }) => {
  await open(page, 'processes');
  const table = page.getByRole('table', { name: 'Apps' });
  const order = () => table.locator('tbody tr').evaluateAll((rows) => rows.map((r) => r.getAttribute('data-key')));
  await table.locator('tbody tr').nth(3).hover();
  const held = await order();
  let changed = false;
  for (let i = 0; i < 6; i++) {
    await tick(page);
    expect(await order()).toEqual(held);
  }
  await page.mouse.move(5, 5);
  // Blur any focus inside the table as well.
  await page.locator('main h1').focus();
  for (let i = 0; i < 6 && !changed; i++) {
    await tick(page);
    changed = JSON.stringify(await order()) !== JSON.stringify(held);
  }
  expect(changed).toBe(true);
});

test('absent hardware is hidden or explained, never faked', async ({ page }) => {
  await open(page, 'overview', { query: 'scenario=desktop' });
  const rail = page.getByRole('navigation', { name: 'Sections' });
  await expect(rail.getByRole('button', { name: /^GPU/ })).toHaveCount(0);
  await expect(page.locator('.tile', { hasText: 'GPU' })).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Battery' })).toHaveCount(0);
  await page.goto('/?manual&scenario=desktop#gpu');
  await tick(page);
  await expect(page.getByRole('heading', { name: 'No GPU reading on this PC' })).toBeVisible();
  await expect(page.getByText('no GPU engine counters')).toBeVisible();
  await expect(page.locator('.big')).toHaveCount(0);
  await page.goto('/?manual&scenario=desktop#devices');
  await expect(page.getByText('No battery was found.')).toBeVisible();
});

test('a reading that is still warming up shows a dash, not zero', async ({ page }) => {
  await page.goto('/?manual#cpu');
  await expect(page.locator('.big b')).toHaveText('—');
});

test('live charts are right-aligned, keep a fixed percent scale and have a text equivalent', async ({ page }) => {
  await open(page, 'cpu', { ticks: 2 });
  const chart = page.getByRole('img', { name: /^CPU use over the last/ });
  await expect(chart).toHaveAttribute('aria-label', /now .*%, average .*%, peak .*%/);
  const d = await chart.locator('path.l').getAttribute('d');
  expect(d?.split('L').at(-1)?.startsWith('100.00,')).toBe(true);
  await expect(page.locator('.yl').first()).toContainText('100%');
});

test('every view renders under the app CSP without errors', async ({ page }) => {
  const errors = await open(page, 'overview');
  for (const v of VIEWS) {
    await page.evaluate((id) => (location.hash = id), v);
    await expect(page.locator('main h1')).toBeVisible();
    await tick(page);
  }
  await page.goto('/flyout.html?manual');
  await expect(page.getByRole('dialog', { name: 'Pulse quick view' })).toBeVisible();
  expect(errors.filter((e) => /Content Security Policy|Refused/.test(e))).toEqual([]);
  expect(errors).toEqual([]);
});

test('feedback is toasts in a live region, de-duplicated and capped', async ({ page }) => {
  await open(page);
  for (let i = 0; i < 6; i++) await page.evaluate((n) => window.__pulseMock.emit('pulse://notice', `Notice ${n % 4}`), i);
  const region = page.getByRole('status').filter({ has: page.locator('.toast') });
  await expect(region.locator('.toast')).toHaveCount(3);
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByRole('alertdialog')).toHaveCount(0);
});

test('a blocked engine is explained with a way to retry', async ({ page }) => {
  await page.goto('/?scenario=blocked#overview');
  await expect(page.getByRole('heading', { name: 'Pulse is not monitoring' })).toBeVisible();
  await page.getByRole('button', { name: 'Try again' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'still running' })).toBeVisible();
});

test('opt-in views start with an honest empty state', async ({ page }) => {
  await open(page, 'agents');
  await expect(page.getByRole('heading', { name: 'See which coding agents have sessions here' })).toBeVisible();
  await page.getByRole('button', { name: 'Turn on agent sessions' }).click();
  await expect(page.getByText('C:\\src\\web-app')).toBeVisible();
  await page.evaluate(() => (location.hash = 'containers'));
  await page.getByRole('button', { name: 'Turn on Docker containers' }).click();
  await expect(page.getByRole('table', { name: 'Containers' }).getByText('api-worker')).toBeVisible();
});

for (const [w, scale] of [[400, 1], [720, 2]] as const) {
  test(`no horizontal page scroll at ${w}px (${scale * 100}%) on any view`, async ({ browser }) => {
    const ctx = await browser.newContext({ viewport: { width: w, height: 800 }, deviceScaleFactor: scale });
    const page = await ctx.newPage();
    await open(page, 'overview');
    for (const v of VIEWS) {
      await page.evaluate((id) => (location.hash = id), v);
      await expect(page.locator('main h1')).toBeVisible();
      const overflow = await page.evaluate(() => {
        const m = document.querySelector('main')!;
        return { main: m.scrollWidth - m.clientWidth, doc: document.documentElement.scrollWidth - document.documentElement.clientWidth };
      });
      expect(overflow.doc, v).toBeLessThanOrEqual(0);
      expect(overflow.main, v).toBeLessThanOrEqual(0);
    }
    await ctx.close();
  });
}

test('the navigation becomes a menu at narrow widths', async ({ browser }) => {
  const ctx = await browser.newContext({ viewport: { width: 400, height: 800 } });
  const page = await ctx.newPage();
  await open(page);
  const menu = page.getByRole('button', { name: 'Sections' });
  await expect(menu).toHaveAttribute('aria-expanded', 'false');
  await menu.click();
  await expect(menu).toHaveAttribute('aria-expanded', 'true');
  await page.getByRole('navigation', { name: 'Sections' }).getByRole('button', { name: /^History/ }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'History' })).toBeVisible();
  await expect(page.getByRole('navigation', { name: 'Sections' })).toBeHidden();
  await ctx.close();
});

test('history exports CSV with a toast that can show the file', async ({ page }) => {
  await open(page, 'history');
  await page.getByRole('group', { name: 'Period' }).getByRole('button', { name: '7 days' }).click();
  await expect(page.getByRole('img', { name: /for the last 7 days/ })).toBeVisible();
  await page.getByRole('button', { name: 'Export CSV' }).click();
  const toast = page.getByRole('status').locator('.toast', { hasText: 'pulse-history-168h' });
  await expect(toast).toBeVisible();
  await expect(toast.getByRole('button', { name: 'Show in folder' })).toBeVisible();
});

test('the flyout reports its height before it is shown', async ({ page }) => {
  await page.goto('/flyout.html?manual');
  await expect.poll(() => page.evaluate(() => window.__pulseMock.calls.filter((c) => c.cmd === 'flyout_ready').length)).toBe(1);
  const h = await page.evaluate(() => window.__pulseMock.calls.find((c) => c.cmd === 'flyout_ready')!.args!.height as number);
  expect(h).toBeGreaterThan(200);
  expect(h).toBeLessThan(600);
  await page.keyboard.press('Escape');
  await expect.poll(() => page.evaluate(() => window.__pulseMock.calls.filter((c) => c.cmd === 'hide_flyout').length)).toBe(1);
});

test('flyout sparklines are a tinted area under a coloured line, not a filled shape', async ({ page }) => {
  await page.goto('/flyout.html?manual');
  await tick(page, 3);
  const spark = page.locator('.frow svg').first();
  await expect(spark).toBeVisible();
  const style = await spark.evaluate((svg) => {
    const area = getComputedStyle(svg.querySelector('.a')!);
    const line = getComputedStyle(svg.querySelector('.l')!);
    return { areaOpacity: Number(area.opacity), lineFill: line.fill, lineStroke: line.stroke };
  });
  expect(style.areaOpacity).toBeLessThan(0.5);
  expect(style.lineFill).toBe('none');
  expect(style.lineStroke).not.toBe('none');
});
