// axe-core on every view, the inspector, the palette, the close explanation and the flyout, in light and dark:
// no serious or critical violations (includes colour contrast, U3).
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { open, type Theme } from './helpers';

const VIEWS = ['overview', 'processes', 'cpu', 'memory', 'gpu', 'storage', 'network', 'ports', 'projects', 'containers', 'agents', 'devices', 'history', 'settings', 'about'];

async function audit(page: Page, label: string) {
  const r = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice']).analyze();
  // The audit really ran: many rules were checked and passed.
  expect(r.passes.length).toBeGreaterThan(15);
  const bad = r.violations.filter((v) => v.impact === 'serious' || v.impact === 'critical');
  expect(
    bad.map((v) => `${label}: ${v.id} (${v.impact}) ${v.nodes.slice(0, 3).map((n) => n.target.join(' ')).join(' | ')}`),
  ).toEqual([]);
}

for (const theme of ['light', 'dark'] as Theme[]) {
  test.describe(`${theme} theme`, () => {
    for (const v of VIEWS) {
      test(`${v}`, async ({ page }) => {
        await open(page, v, { theme, ticks: 2 });
        await audit(page, `${theme} ${v}`);
      });
    }

    test('inspector with confirmation', async ({ page }) => {
      await open(page, 'processes', { theme });
      await page.getByRole('group', { name: 'Show' }).getByRole('button', { name: 'Processes' }).click();
      await page.getByRole('searchbox', { name: 'Filter by name' }).fill('python');
      await page.getByRole('table', { name: 'Processes' }).locator('tbody tr').first().click();
      await page.getByRole('button', { name: 'End process…' }).click();
      await expect(page.getByRole('alertdialog')).toBeVisible();
      await audit(page, `${theme} inspector`);
    });

    test('app inspector', async ({ page }) => {
      await open(page, 'overview', { theme });
      await page.getByRole('table', { name: 'Busiest apps' }).locator('tbody tr').first().click();
      await expect(page.getByRole('complementary')).toBeVisible();
      await audit(page, `${theme} app inspector`);
    });

    test('command palette', async ({ page }) => {
      await open(page, 'overview', { theme });
      await page.keyboard.press('Control+k');
      await page.keyboard.type('po');
      await audit(page, `${theme} palette`);
    });

    test('close explanation', async ({ page }) => {
      await open(page, 'overview', { theme });
      await page.evaluate(() => window.__pulseMock.emit('pulse://close-requested', null));
      await expect(page.getByRole('alertdialog')).toBeVisible();
      await audit(page, `${theme} close sheet`);
    });

    test('flyout', async ({ page }) => {
      await page.emulateMedia({ colorScheme: theme === 'dark' ? 'dark' : 'light' });
      await page.goto('/flyout.html?manual');
      await page.evaluate(() => window.__pulseMock.tick());
      await expect(page.getByRole('dialog', { name: 'Pulse quick view' })).toBeVisible();
      await audit(page, `${theme} flyout`);
    });

    test('absent GPU and blocked engine', async ({ page }) => {
      await open(page, 'gpu', { theme, query: 'scenario=desktop' });
      await audit(page, `${theme} gpu empty`);
      await page.goto('/?scenario=blocked#overview');
      await expect(page.getByRole('heading', { name: 'Pulse is not monitoring' })).toBeVisible();
      await audit(page, `${theme} blocked`);
    });

    test('narrow window with the menu open', async ({ browser }) => {
      const ctx = await browser.newContext({ viewport: { width: 400, height: 800 } });
      const page = await ctx.newPage();
      await open(page, 'overview', { theme });
      await page.getByRole('button', { name: 'Sections' }).click();
      await audit(page, `${theme} narrow menu`);
      await ctx.close();
    });
  });
}

test('forced colours keep focus and selection visible', async ({ page }) => {
  await open(page, 'processes', { theme: 'forced' });
  const nav = page.getByRole('navigation', { name: 'Sections' }).getByRole('button', { name: /^Apps & processes/ });
  const bg = await nav.evaluate((el) => getComputedStyle(el).backgroundColor);
  const plain = await page.getByRole('navigation', { name: 'Sections' }).getByRole('button', { name: /^Overview/ }).evaluate((el) => getComputedStyle(el).backgroundColor);
  expect(bg).not.toBe(plain);
  const row = page.getByRole('table', { name: 'Apps' }).locator('tbody tr').first();
  await row.focus();
  const outline = await row.evaluate((el) => getComputedStyle(el).outlineStyle);
  expect(outline).not.toBe('none');
});
