// Renders the marketing screenshots from the desktop frontend with its recorded bridge (example data, fixed
// clock), so they always show the current interface. Run from the repository root after `npm ci` in
// crates/pulse-app/ui:
//   node marketing/capture.mjs
import { spawn, execSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const ui = join(here, '..', 'crates', 'pulse-app', 'ui');
const { chromium } = createRequire(join(ui, 'package.json'))('playwright');
const port = 4183;
const base = `http://127.0.0.1:${port}`;
const NOW = Date.parse('2026-11-28T09:00:30Z');

execSync('npm run build:mock', { cwd: ui, stdio: 'inherit' });
const server = spawn(process.execPath, ['tests/serve.mjs', 'dist-mock', String(port)], { cwd: ui, stdio: 'ignore' });

async function waitForServer() {
  for (let i = 0; i < 100; i++) {
    try {
      if ((await fetch(`${base}/index.html`)).ok) return;
    } catch {}
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('frontend server did not start');
}

async function tick(page, n) {
  for (let i = 0; i < n; i++) await page.evaluate(() => window.__pulseMock.tick());
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r(null))));
}

async function shoot(browser, { file, view, theme = 'light', width = 1440, height = 900, flyout = false, prepare }) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  await page.clock.setFixedTime(NOW);
  await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
  await page.goto(flyout ? `${base}/flyout.html?manual` : `${base}/?manual#${view}`);
  if (!flyout) await page.locator('main h1').waitFor();
  await tick(page, 3);
  if (prepare) await prepare(page);
  await page.evaluate(() => document.fonts.ready);
  await page.mouse.move(width - 1, height - 1);
  const target = flyout ? page.locator('.flyout') : page;
  await target.screenshot({ path: join(here, 'assets', file) });
  await page.close();
  console.log(`assets/${file}`);
}

const inspectTop = async (page) => {
  await page.getByRole('table', { name: 'Apps' }).locator('tbody tr').first().click();
  await page.getByRole('complementary').waitFor();
};

const turnOnAgents = async (page) => {
  await page.getByRole('button', { name: 'Turn on agent sessions' }).click();
  await tick(page, 2);
  await page.getByRole('button', { name: 'Dismiss' }).click();
};

try {
  await waitForServer();
  const browser = await chromium.launch();
  try {
    await shoot(browser, { file: 'pulse-overview.png', view: 'overview' });
    await shoot(browser, { file: 'pulse-dark.png', view: 'overview', theme: 'dark' });
    await shoot(browser, { file: 'pulse-inspector.png', view: 'processes', width: 1600, height: 900, prepare: inspectTop });
    await shoot(browser, { file: 'pulse-ports.png', view: 'ports', theme: 'dark', width: 1280, height: 800 });
    await shoot(browser, { file: 'pulse-agents.png', view: 'agents', width: 1280, height: 800, prepare: turnOnAgents });
    await shoot(browser, { file: 'pulse-history.png', view: 'history', width: 1280, height: 800 });
    await shoot(browser, { file: 'pulse-flyout.png', flyout: true, width: 360, height: 460 });
  } finally {
    await browser.close();
  }
} finally {
  server.kill();
}
