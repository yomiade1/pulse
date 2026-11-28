// Session 4 features: layout polish, managed (policy) settings, updates, diagnostics, zoomable history.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { calls, open, tick } from './helpers';

async function audit(page: Page, label: string) {
  const r = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice']).analyze();
  expect(r.passes.length).toBeGreaterThan(15);
  const bad = r.violations.filter((v) => v.impact === 'serious' || v.impact === 'critical');
  expect(bad.map((v) => `${label}: ${v.id} ${v.nodes.slice(0, 3).map((n) => n.target.join(' ')).join(' | ')}`)).toEqual([]);
}

test('a unit after a value keeps its space ("28.1 GB free")', async ({ page }) => {
  await open(page, 'overview');
  const v = page.locator('.tile.c-disk .v');
  await expect(v).toHaveText(/\d GB free$/);
});

test.describe('short window (958×701, the size Windows CI opens)', () => {
  test.use({ viewport: { width: 958, height: 701 } });
  test('Settings and About are reachable without scrolling the rail', async ({ page }) => {
    await open(page, 'overview');
    const groups = page.locator('nav.rail .groups');
    const fits = await groups.evaluate((el) => el.scrollHeight <= el.clientHeight);
    expect(fits).toBe(true);
    for (const name of ['Settings', 'About & health']) {
      await expect(page.getByRole('navigation', { name: 'Sections' }).getByRole('button', { name })).toBeInViewport({ ratio: 1 });
    }
    await expect(page).toHaveScreenshot('rail-701.png');
  });
});

test.describe('managed by policy', () => {
  test('locked switches are disabled, labelled and never sent', async ({ page }) => {
    await open(page, 'settings', { query: 'scenario=managed' });
    const sw = page.getByRole('switch', { name: /Command line and MCP access/ });
    await expect(sw).toBeDisabled();
    await expect(sw).toHaveAccessibleName(/Managed by your organization/);
    await expect(page.getByRole('switch', { name: /Docker Desktop containers/ })).toBeEnabled();
    await expect(page.getByRole('group', { name: 'Update channel' }).getByRole('button', { name: 'Beta' })).toBeDisabled();
    await sw.click({ force: true });
    expect(await calls(page, 'configure')).toEqual([]);
    await audit(page, 'managed settings');
  });

  test('About & health lists the managed settings', async ({ page }) => {
    await open(page, 'about', { query: 'scenario=managed' });
    const panel = page.getByRole('region', { name: 'Managed settings' });
    await expect(panel.getByText('Command line and MCP access')).toBeVisible();
    await expect(panel.getByText('Update channel')).toBeVisible();
    await expect(panel.getByText('Computer policy').first()).toBeVisible();
  });
});

test.describe('updates', () => {
  test('check now reports the result', async ({ page }) => {
    await open(page, 'settings');
    await page.getByRole('button', { name: 'Check now' }).click();
    await expect(page.getByRole('status').filter({ hasText: 'up to date' })).toBeVisible();
    expect((await calls(page, 'check_updates')).length).toBe(1);
  });

  test('an available update installs only on request', async ({ page }) => {
    await open(page, 'settings', { query: 'update=available' });
    await expect(page.getByText('Pulse 1.0.0 is available.')).toBeVisible();
    expect(await calls(page, 'install_update')).toEqual([]);
    await page.getByRole('button', { name: 'Install and restart' }).click();
    await expect(page.getByText(/Downloading and verifying/)).toBeVisible();
    expect((await calls(page, 'install_update')).length).toBe(1);
    await audit(page, 'update available');
  });

  test('turning updates off disables checking', async ({ page }) => {
    await open(page, 'settings');
    await page.getByRole('switch', { name: 'Check for updates' }).click();
    await expect(page.getByRole('button', { name: 'Check now' })).toBeDisabled();
    expect((await calls(page, 'configure')).at(-1)?.args).toEqual({ patch: { UpdatesEnabled: false } });
  });
});

test('diagnostics are saved from About & health', async ({ page }) => {
  await open(page, 'about');
  await page.getByRole('button', { name: 'Save diagnostics' }).click();
  await expect(page.getByText(/Diagnostics saved to .*pulse-diagnostics-/)).toBeVisible();
  expect((await calls(page, 'diagnostics_bundle')).length).toBe(1);
});

test.describe('history zoom', () => {
  test.use({ viewport: { width: 1280, height: 800 } });

  test('dragging across the chart zooms into that span and the apps follow it', async ({ page }) => {
    await open(page, 'history');
    const plot = page.locator('.chartbox .plot').first();
    const box = (await plot.boundingBox())!;
    await page.mouse.move(box.x + box.width * 0.5, box.y + box.height / 2);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width * 0.75, box.y + box.height / 2, { steps: 4 });
    await page.mouse.up();
    const r = await calls(page, 'history_range');
    expect(r.length).toBe(1);
    const { from, to } = r[0].args as { from: number; to: number };
    expect(Math.round((to - from) / 3_600_000)).toBe(6);
    await expect(page.getByText(/^Showing /)).toBeVisible();
    await expect(page.getByRole('table', { name: 'Apps by average CPU' }).locator('tbody tr').first()).toBeVisible();
    await page.mouse.move(0, 0);
    await expect(page).toHaveScreenshot('history-zoomed.png');
    await page.getByRole('button', { name: 'Reset' }).click();
    await expect(page.getByText('Drag across the chart to zoom in.')).toBeVisible();
  });

  test('zoom and pan work from the keyboard, and an app shows its hourly history', async ({ page }) => {
    await open(page, 'history');
    await page.getByRole('button', { name: 'Zoom in' }).focus();
    await page.keyboard.press('Enter');
    await expect(page.getByText(/^Showing /)).toBeVisible();
    await page.getByRole('button', { name: 'Earlier' }).focus();
    await page.keyboard.press('Enter');
    const ranges = await calls(page, 'history_range');
    expect(ranges.length).toBe(2);
    const [a, b] = ranges.map((c) => c.args as { from: number; to: number });
    expect(b.to).toBeLessThan(a.to);
    expect(b.to - b.from).toBe(a.to - a.from);
    const row = page.getByRole('table', { name: 'Apps by average CPU' }).locator('tbody tr').first();
    await row.focus();
    await page.keyboard.press('Enter');
    await expect(page.getByRole('region', { name: /hourly history/ })).toBeVisible();
    expect((await calls(page, 'app_history')).length).toBeGreaterThan(0);
    await audit(page, 'history zoomed with app');
  });

  test('samples do not reset the zoom', async ({ page }) => {
    await open(page, 'history');
    await page.getByRole('button', { name: 'Zoom in' }).click();
    await tick(page, 3);
    await expect(page.getByText(/^Showing /)).toBeVisible();
  });
});

test.describe('alert rules', () => {
  test('thresholds, app rules and volume overrides save as one rule set', async ({ page }) => {
    await open(page, 'settings');
    const cpu = page.getByRole('group', { name: 'Machine CPU' });
    await cpu.getByRole('spinbutton').fill('70');
    await cpu.getByRole('spinbutton').press('Tab');
    let last = (await calls(page, 'configure')).at(-1)?.args as { patch: { AlertRules: { Cpu: { Threshold: number } } } };
    expect(last.patch.AlertRules.Cpu.Threshold).toBe(70);
    await cpu.getByRole('combobox').selectOption({ label: '5 minutes' });
    await page.getByRole('textbox', { name: 'Program file' }).fill('chrome.exe');
    await page.getByRole('button', { name: 'Add rule' }).click();
    await expect(page.getByRole('list', { name: 'App rules' }).getByText('chrome.exe')).toBeVisible();
    await page.getByRole('combobox', { name: 'Rule for D:\\' }).selectOption('off');
    last = (await calls(page, 'configure')).at(-1)?.args as never;
    const rules = (last as unknown as { patch: { AlertRules: { Cpu: { Seconds: number }; Apps: { Name: string }[]; VolumeOverrides: { Root: string; Enabled: boolean }[] } } }).patch.AlertRules;
    expect(rules.Cpu.Seconds).toBe(300);
    expect(rules.Apps.map((a) => a.Name)).toEqual(['node.exe', 'chrome.exe']);
    expect(rules.VolumeOverrides).toEqual([{ Root: 'D:\\', Enabled: false, FreeGb: 10 }]);
    await audit(page, 'alert rules');
  });

  test('an out-of-range threshold is explained next to the rules', async ({ page }) => {
    await open(page, 'settings');
    const cpu = page.getByRole('group', { name: 'Machine CPU' }).getByRole('spinbutton');
    await cpu.fill('150');
    await cpu.press('Tab');
    await expect(page.getByRole('alert').filter({ hasText: 'between 1 and 100' })).toBeVisible();
  });
});

test.describe('port safety', () => {
  test.use({ permissions: ['clipboard-read', 'clipboard-write'] });

  test('firewall verdicts and row actions', async ({ page }) => {
    await open(page, 'ports');
    const table = page.getByRole('table', { name: 'Listening ports' });
    const row = table.locator('tbody tr').filter({ hasText: '3000' }).first();
    await expect(row).toContainText('Allowed');
    await expect(table.locator('tbody tr').filter({ hasText: '49664' })).toContainText('Blocked');
    await row.focus();
    await page.keyboard.press('Enter');
    const actions = page.getByRole('region', { name: 'Port 3000 actions' });
    await expect(actions).toContainText('“Node.js JavaScript Runtime”');
    await actions.getByRole('button', { name: 'Copy address' }).click();
    await expect(page.getByText('Copied localhost:3000.')).toBeVisible();
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('localhost:3000');
    await actions.getByRole('button', { name: 'Open http://localhost:3000' }).click();
    expect((await calls(page, 'open_local_port')).map((c) => c.args)).toEqual([{ port: 3000 }]);
    await audit(page, 'port actions');
    await actions.getByRole('button', { name: 'Inspect process' }).click();
    await expect(page.getByRole('complementary')).toContainText('node.exe');
  });

  test('UDP ports offer no browser action', async ({ page }) => {
    await open(page, 'ports');
    await page.getByRole('table', { name: 'Listening ports' }).locator('tbody tr').filter({ hasText: '5353' }).click();
    const actions = page.getByRole('region', { name: 'Port 5353 actions' });
    await expect(actions.getByRole('button', { name: 'Copy address' })).toBeVisible();
    await expect(actions.getByRole('button', { name: /Open http/ })).toHaveCount(0);
  });
});

test.describe('process tree', () => {
  test.use({ viewport: { width: 1280, height: 800 } });

  test('Tree lists children under their parents', async ({ page }) => {
    await open(page, 'processes');
    await page.getByRole('group', { name: 'Show' }).getByRole('button', { name: 'Tree' }).click();
    const table = page.getByRole('table', { name: 'Process tree' });
    await expect(table.locator('tbody tr').first()).toBeVisible();
    const names = await table.locator('tbody tr td.name').allInnerTexts();
    const chrome = names.findIndex((n) => n.trim() === '↳ chrome.exe');
    expect(chrome).toBeGreaterThan(0);
    expect(names[chrome + 1]).toContain('↳ chrome.exe');
    expect((await calls(page, 'process_tree')).length).toBeGreaterThan(0);
    await audit(page, 'process tree');
  });

  test('End tree confirms with the root name and lists the members', async ({ page }) => {
    await open(page, 'processes');
    await page.getByRole('group', { name: 'Show' }).getByRole('button', { name: 'Tree' }).click();
    const table = page.getByRole('table', { name: 'Process tree' });
    await table.locator('tbody tr').filter({ has: page.locator('td.name', { hasText: /^\s*chrome\.exe\s*$/ }) }).first().click();
    await page.getByRole('button', { name: 'End process tree…' }).click();
    const dialog = page.getByRole('alertdialog');
    await expect(dialog).toContainText('End chrome.exe and the 5 processes it started?');
    const confirm = dialog.getByRole('button', { name: 'End all 6' });
    await expect(confirm).toHaveAttribute('aria-disabled', 'true');
    await dialog.getByRole('textbox').fill('chrome.exe');
    await audit(page, 'end tree confirmation');
    await confirm.click();
    await expect(page.getByText(/all 6 processes in the tree/)).toBeVisible();
    expect((await calls(page, 'end_tree')).map((c) => c.args?.confirmation)).toEqual(['chrome.exe']);
  });

  test('a protected member blocks the whole tree and is named', async ({ page }) => {
    await open(page, 'processes');
    await page.getByRole('group', { name: 'Show' }).getByRole('button', { name: 'Tree' }).click();
    await page.getByRole('table', { name: 'Process tree' }).locator('tbody tr').filter({ hasText: 'WindowsTerminal.exe' }).first().click();
    await page.getByRole('button', { name: 'End process tree…' }).click();
    await expect(page.getByRole('status').filter({ hasText: 'Pulse won’t end this tree.' })).toContainText('pulse-app.exe');
    await expect(page.getByRole('alertdialog')).toHaveCount(0);
    expect(await calls(page, 'end_tree')).toEqual([]);
  });
});

test('matching projects by working folder is opt-in and locked by command-line policy', async ({ page }) => {
  await open(page, 'settings');
  const sw = page.getByRole('switch', { name: 'Also match by working folder' });
  await expect(sw).toHaveAttribute('aria-checked', 'false');
  await sw.click();
  expect((await calls(page, 'configure')).at(-1)?.args).toEqual({ patch: { ProjectWorkingDirectories: true } });
  await open(page, 'settings', { query: 'scenario=managed' });
  await expect(page.getByRole('switch', { name: /Also match by working folder/ })).toBeDisabled();
});

test('agent sessions show running and idle; containers show CPU, memory and Compose projects', async ({ page }) => {
  await open(page, 'agents');
  await page.getByRole('button', { name: 'Turn on agent sessions' }).click();
  const sessions = page.getByRole('region', { name: 'Agent sessions' });
  await expect(sessions.getByText('Running', { exact: true })).toBeVisible();
  await expect(sessions.getByText('Idle', { exact: true })).toBeVisible();
  await expect(page.locator('main h1 + p, main .sub').first()).toContainText('1 running · 1 idle');
  await audit(page, 'agents with state');
  await page.getByRole('navigation', { name: 'Sections' }).getByRole('button', { name: 'Containers' }).click();
  await page.getByRole('button', { name: 'Turn on Docker containers' }).click();
  const compose = page.getByRole('region', { name: 'Compose projects' });
  await expect(compose.getByText('web-app')).toBeVisible();
  await expect(compose.getByText('2 of 2 running')).toBeVisible();
  const row = page.getByRole('table', { name: 'Containers' }).locator('tbody tr').filter({ hasText: 'web-app-db' });
  await expect(row).toContainText('web-app / db');
  await expect(row).toContainText('1.8%');
  await expect(row).toContainText('182 MB of 8 GB');
  await audit(page, 'containers with stats');
});

test.describe('screenshots of 1.0 views', () => {
  test.use({ viewport: { width: 1280, height: 800 } });

  test('managed settings', async ({ page }) => {
    await open(page, 'settings', { query: 'scenario=managed', ticks: 2 });
    await page.getByRole('region', { name: 'Privacy and integrations' }).scrollIntoViewIfNeeded();
    await page.mouse.move(0, 0);
    await expect(page).toHaveScreenshot('settings-managed.png');
  });

  test('process tree', async ({ page }) => {
    await open(page, 'processes', { ticks: 2 });
    await page.getByRole('group', { name: 'Show' }).getByRole('button', { name: 'Tree' }).click();
    await expect(page.getByRole('table', { name: 'Process tree' }).locator('tbody tr td.name').filter({ hasText: '↳' }).first()).toBeVisible();
    await page.mouse.move(0, 0);
    await expect(page).toHaveScreenshot('processes-tree.png');
  });
});
