// Workspace QA helper; the static page does not depend on Node or Playwright.
const { chromium } = require('../../../.rea-runtime/node_modules/playwright-core');
const { pathToFileURL } = require('node:url');
const path = require('node:path');
const fs = require('node:fs');
(async () => {
  const browser = await chromium.launch({ executablePath: 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', headless: true });
  try {
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(pathToFileURL(path.join(__dirname, 'index.html')).href);
    await page.locator('img').evaluateAll(images => images.forEach(img => img.loading = 'eager'));
    await page.waitForFunction(() => [...document.images].every(img => img.complete && img.naturalWidth));
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.screenshot({ path: path.join(__dirname, 'preview-desktop.png'), fullPage: true });
    await page.locator('#dark-view').click();
    if (await page.locator('#dark-view').getAttribute('aria-pressed') !== 'true') throw Error('Dark view not selected');
    if (!await page.locator('#overview-image img').getAttribute('src').then(src => src.endsWith('pulse-dark.png'))) throw Error('Dark image not selected');
    await page.locator('#overview-image').click();
    if (!await page.locator('#image-dialog').isVisible()) throw Error('Image viewer not visible');
    if (!await page.locator('#image-dialog img').getAttribute('src').then(src => src.endsWith('pulse-dark.png'))) throw Error('Dialog image mismatch');
    await page.keyboard.press('Escape');
    if (await page.locator('#image-dialog').isVisible()) throw Error('Image viewer failed to close');
    await page.locator('#light-view').click();
    if (await page.locator('#light-view').getAttribute('aria-pressed') !== 'true') throw Error('Light view not restored');
    await page.locator('#price-button').click();
    if (!await page.locator('#purchase-status').isVisible()) throw Error('Price preview missing');
    const copy = page.locator('[data-copy="install-example"]');
    await copy.click();
    await page.waitForFunction(() => document.querySelector('[data-copy="install-example"]').textContent !== 'Copy', null, { timeout: 3000 }).catch(() => { throw Error('Copy button gave no feedback'); });
    if (await page.locator('img:not([alt])').count()) throw Error('Image without alt attribute');
    if (await page.locator('h1').count() !== 1) throw Error('Expected exactly one h1');
    const badAnchors = await page.locator('a[href^="#"]').evaluateAll(links => links.filter(link => link.hash && !document.getElementById(link.hash.slice(1))).map(link => link.hash));
    if (badAnchors.length) throw Error(`Broken anchors ${badAnchors}`);
    for (const width of [360, 390, 768, 1024, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      if (await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)) throw Error(`Overflow at ${width}`);
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await page.screenshot({ path: path.join(__dirname, 'preview-mobile.png'), fullPage: true });
    if (errors.length) throw Error(errors.join('\n'));
    fs.writeFileSync(path.join(__dirname, 'VALIDATION.txt'), 'Local headless Microsoft Edge checks passed: light/dark screenshots, matching enlarged image, dialog and Escape, pricing notice, copy feedback, image alt attributes, single h1, anchor targets, image loading, no page errors, no horizontal overflow at 360/390/768/1024/1440px. Desktop and mobile screenshots saved.\n');
    console.log('Pulse marketing checks passed.');
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
