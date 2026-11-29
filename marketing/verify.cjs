// Checks the static page in headless Chromium. Run from the repository root after `npm ci` in
// crates/pulse-app/ui (it borrows that Playwright install; the page itself has no dependencies):
//   node marketing/verify.cjs
const path = require('node:path');
const fs = require('node:fs');
const http = require('node:http');
const { createRequire } = require('node:module');
const { chromium } = createRequire(path.join(__dirname, '..', 'crates', 'pulse-app', 'ui', 'package.json'))('playwright');

const types = { '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'text/javascript', '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2' };
const server = http.createServer((req, res) => {
  const file = path.join(__dirname, path.normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname)).replace(/^([/\\]*\.\.)+/, ''));
  fs.readFile(file, (err, body) => {
    if (err) {
      res.writeHead(404);
      return res.end();
    }
    res.writeHead(200, { 'Content-Type': types[path.extname(file)] ?? 'application/octet-stream' });
    res.end(body);
  });
});

(async () => {
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('requestfailed', (request) => errors.push(`Failed to load ${request.url()}`));
    page.on('request', (request) => {
      if (!request.url().startsWith(origin)) errors.push(`External request ${request.url()}`);
    });
    await page.goto(`${origin}/index.html`);
    await page.locator('img').evaluateAll((images) => images.forEach((img) => (img.loading = 'eager')));
    await page.waitForFunction(() => [...document.images].every((img) => img.complete && img.naturalWidth));
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.screenshot({ path: path.join(__dirname, 'preview-desktop.png'), fullPage: true });

    await page.locator('#dark-view').click();
    if ((await page.locator('#dark-view').getAttribute('aria-pressed')) !== 'true') throw Error('Dark view not selected');
    if (!(await page.locator('#overview-image img').getAttribute('src')).endsWith('pulse-dark.png')) throw Error('Dark image not selected');
    await page.locator('#overview-image').click();
    if (!(await page.locator('#image-dialog').isVisible())) throw Error('Image viewer not visible');
    if (!(await page.locator('#image-dialog img').getAttribute('src')).endsWith('pulse-dark.png')) throw Error('Dialog image mismatch');
    await page.keyboard.press('Escape');
    if (await page.locator('#image-dialog').isVisible()) throw Error('Image viewer failed to close');
    await page.locator('#light-view').click();
    if ((await page.locator('#light-view').getAttribute('aria-pressed')) !== 'true') throw Error('Light view not restored');

    await page.locator('#price-button').click();
    if (!(await page.locator('#purchase-status').isVisible())) throw Error('Availability notice missing');
    await page.locator('[data-copy="install-example"]').click();
    await page
      .waitForFunction(() => document.querySelector('[data-copy="install-example"]').textContent !== 'Copy', null, { timeout: 3000 })
      .catch(() => {
        throw Error('Copy button gave no feedback');
      });

    if (await page.locator('img:not([alt])').count()) throw Error('Image without alt attribute');
    if ((await page.locator('h1').count()) !== 1) throw Error('Expected exactly one h1');
    const badAnchors = await page
      .locator('a[href^="#"]')
      .evaluateAll((links) => links.filter((link) => link.hash && !document.getElementById(link.hash.slice(1))).map((link) => link.hash));
    if (badAnchors.length) throw Error(`Broken anchors ${badAnchors}`);
    const missing = await page
      .locator('[data-image]')
      .evaluateAll((buttons) => buttons.map((b) => b.dataset.image));
    for (const file of missing) if (!fs.existsSync(path.join(__dirname, file))) throw Error(`Missing ${file}`);

    for (const width of [360, 390, 768, 1024, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      if (await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)) throw Error(`Overflow at ${width}`);
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await page.screenshot({ path: path.join(__dirname, 'preview-mobile.png'), fullPage: true });
    if (errors.length) throw Error(errors.join('\n'));
    fs.writeFileSync(
      path.join(__dirname, 'VALIDATION.txt'),
      'Headless Chromium checks passed: theme switch, enlarged image, dialog and Escape, availability notice, copy feedback, image alt attributes, single h1, anchor targets, screenshot files present, no external requests, no page errors, no horizontal overflow at 360/390/768/1024/1440 px.\n',
    );
    console.log('Pulse marketing checks passed.');
  } finally {
    await browser.close();
    server.close();
  }
})().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
