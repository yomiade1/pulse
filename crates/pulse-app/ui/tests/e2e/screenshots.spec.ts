// Screenshot baselines: light, dark and forced colours at 100/150/200% of a 1440×900 window, a 400 px narrow
// window, and the tray flyout. Captured with the recorded bridge (manual ticks, fixed clock).
import { expect, test, type Page } from '@playwright/test';
import { open, tick, type Theme } from './helpers';

const PHYSICAL = { width: 1440, height: 900 };
const THEMES: Theme[] = ['light', 'dark', 'forced'];
const SCALES = [1, 1.5, 2];

async function inspectTop(page: Page) {
  await page.getByRole('table', { name: 'Apps' }).locator('tbody tr').first().click();
  await expect(page.getByRole('complementary')).toBeVisible();
  await page.getByRole('complementary').locator('.members button').first().click();
  await expect(page.getByRole('button', { name: /End process|Close window/ }).first()).toBeVisible();
  await page.mouse.move(0, 0);
}

for (const theme of THEMES) {
  for (const scale of SCALES) {
    test.describe(`${theme} ${scale * 100}%`, () => {
      test.use({
        viewport: { width: Math.round(PHYSICAL.width / scale), height: Math.round(PHYSICAL.height / scale) },
        deviceScaleFactor: scale,
      });
      test('overview', async ({ page }) => {
        await open(page, 'overview', { theme, ticks: 3 });
        await expect(page).toHaveScreenshot(`overview-${theme}-${scale * 100}.png`);
      });
      test('apps with inspector', async ({ page }) => {
        await open(page, 'processes', { theme, ticks: 3 });
        await inspectTop(page);
        await expect(page).toHaveScreenshot(`inspector-${theme}-${scale * 100}.png`);
      });
    });
  }

  test.describe(`${theme} narrow`, () => {
    test.use({ viewport: { width: 400, height: 860 }, deviceScaleFactor: 1 });
    test('overview', async ({ page }) => {
      await open(page, 'overview', { theme, ticks: 3 });
      await expect(page).toHaveScreenshot(`narrow-overview-${theme}.png`);
    });
    test('inspector', async ({ page }) => {
      await open(page, 'processes', { theme, ticks: 3 });
      await inspectTop(page);
      await expect(page).toHaveScreenshot(`narrow-inspector-${theme}.png`);
    });
  });

  test.describe(`${theme} views`, () => {
    test.use({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
    for (const v of ['ports', 'settings', 'history', 'cpu', 'network']) {
      test(v, async ({ page }) => {
        await open(page, v, { theme, ticks: 3 });
        await page.mouse.move(0, 0);
        await expect(page).toHaveScreenshot(`${v}-${theme}.png`);
      });
    }
    test('flyout', async ({ page }) => {
      await page.setViewportSize({ width: 360, height: 460 });
      await page.clock.setFixedTime(Date.parse('2026-11-28T09:00:30Z'));
      await page.emulateMedia({ colorScheme: theme === 'dark' ? 'dark' : 'light', forcedColors: theme === 'forced' ? 'active' : 'none' });
      await page.goto('/flyout.html?manual');
      await tick(page, 3);
      await page.evaluate(() => document.fonts.ready);
      await page.mouse.move(359, 459);
      await expect(page).toHaveScreenshot(`flyout-${theme}.png`);
    });
  });
}
