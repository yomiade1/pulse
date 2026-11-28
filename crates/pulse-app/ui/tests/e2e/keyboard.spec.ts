// Keyboard-only walkthroughs of the main flows (B4, U1, U5, U6, U8). No mouse is used in these tests.
import { expect, test } from '@playwright/test';
import { calls, open, tick } from './helpers';

test('navigate sections with the keyboard; the current section is announced', async ({ page }) => {
  await open(page);
  // Skip link first, then the top bar, then the rail.
  await page.keyboard.press('Tab');
  await expect(page.getByRole('link', { name: 'Skip to content' })).toBeFocused();
  const ports = page.getByRole('navigation', { name: 'Sections' }).getByRole('button', { name: /^Ports/ });
  for (let i = 0; i < 30 && !(await ports.evaluate((el) => el === document.activeElement)); i++) await page.keyboard.press('Tab');
  await expect(ports).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { level: 1, name: 'Ports' })).toBeFocused();
  await expect(ports).toHaveAttribute('aria-current', 'page');
  await expect(page.getByRole('navigation', { name: 'Sections' }).getByRole('button', { name: /^Overview/ })).not.toHaveAttribute('aria-current', /.*/);
});

test('rows open the inspector with Enter, arrows move between rows, Escape returns focus (B4)', async ({ page }) => {
  await open(page, 'processes');
  const table = page.getByRole('table', { name: 'Apps' });
  const rows = table.locator('tbody tr');
  // Exactly one row is in the tab order (roving focus); reach it with Tab.
  await expect(table.locator('tbody tr[tabindex="0"]')).toHaveCount(1);
  await page.getByRole('searchbox', { name: 'Filter by name' }).focus();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab'); // past the header buttons
  for (let i = 0; i < 6 && !(await rows.first().evaluate((el) => el === document.activeElement)); i++) await page.keyboard.press('Tab');
  await expect(rows.first()).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(rows.nth(1)).toBeFocused();
  const name = (await rows.nth(1).locator('td').first().innerText()).trim();
  await page.keyboard.press('Enter');
  const inspector = page.getByRole('complementary', { name });
  await expect(inspector).toBeVisible();
  await expect(inspector.getByRole('heading', { name })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(inspector).toBeHidden();
  await expect(rows.nth(1)).toBeFocused();
});

test('force-ending a process needs the exact name typed, inline in the inspector', async ({ page }) => {
  await open(page, 'processes');
  await page.getByRole('group', { name: 'Show' }).getByRole('button', { name: 'Processes' }).press('Enter');
  await page.getByRole('searchbox', { name: 'Filter by name' }).fill('python');
  const row = page.getByRole('table', { name: 'Processes' }).locator('tbody tr').first();
  await row.focus();
  await page.keyboard.press('Enter');
  const inspector = page.getByRole('complementary', { name: 'python.exe' });
  const end = inspector.getByRole('button', { name: 'End process…' });
  await expect(end).toBeVisible();
  await end.focus();
  await page.keyboard.press('Enter');
  const confirm = inspector.getByRole('alertdialog', { name: 'End python.exe now?' });
  await expect(confirm).toBeVisible();
  const input = confirm.getByRole('textbox', { name: 'Type python.exe to confirm' });
  await expect(input).toBeFocused();
  const go = confirm.getByRole('button', { name: 'End python.exe' });
  await expect(go).toHaveAttribute('aria-disabled', 'true');
  await page.keyboard.type('Python.exe'); // wrong case is not accepted
  await page.keyboard.press('Enter');
  expect(await calls(page, 'end_process')).toHaveLength(0);
  await input.fill('');
  await page.keyboard.type('python.exe');
  await expect(go).toHaveAttribute('aria-disabled', 'false');
  await page.keyboard.press('Enter');
  await expect.poll(() => calls(page, 'end_process')).toHaveLength(1);
  const [c] = await calls(page, 'end_process');
  expect(c.args).toMatchObject({ force: true, confirmation: 'python.exe' });
  await expect(page.getByRole('status').filter({ hasText: 'Termination requested' })).toBeVisible();
});

test('graceful close needs one confirmation; Escape cancels it first', async ({ page }) => {
  await open(page, 'processes');
  await page.getByRole('group', { name: 'Show' }).getByRole('button', { name: 'Processes' }).press('Enter');
  await page.getByRole('searchbox', { name: 'Filter by name' }).fill('slack');
  await page.getByRole('table', { name: 'Processes' }).locator('tbody tr').first().focus();
  await page.keyboard.press('Enter');
  const inspector = page.getByRole('complementary', { name: 'slack.exe' });
  await inspector.getByRole('button', { name: 'Close window' }).focus();
  await page.keyboard.press('Enter');
  const confirm = inspector.getByRole('alertdialog', { name: 'Ask slack.exe to close?' });
  await expect(confirm.getByRole('button', { name: 'Keep running' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(confirm).toBeHidden();
  await expect(inspector).toBeVisible();
  await inspector.getByRole('button', { name: 'Close window' }).focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Enter');
  await expect.poll(() => calls(page, 'end_process')).toHaveLength(1);
  expect((await calls(page, 'end_process'))[0].args).toMatchObject({ force: false, confirmation: null });
});

test('protected processes explain why they cannot be ended', async ({ page }) => {
  await open(page, 'processes');
  await page.getByRole('group', { name: 'Show' }).getByRole('button', { name: 'Processes' }).press('Enter');
  await page.getByRole('searchbox', { name: 'Filter by name' }).fill('explorer');
  await page.getByRole('table', { name: 'Processes' }).locator('tbody tr').first().focus();
  await page.keyboard.press('Enter');
  const inspector = page.getByRole('complementary', { name: 'explorer.exe' });
  await expect(inspector.getByText('Pulse won’t end this process.')).toBeVisible();
  await expect(inspector.getByText('Windows system executables are protected')).toBeVisible();
  await expect(inspector.getByRole('button', { name: /End process/ })).toHaveCount(0);
});

test('command line is shown only on request and is redacted (S3)', async ({ page }) => {
  await open(page, 'processes');
  await page.getByRole('group', { name: 'Show' }).getByRole('button', { name: 'Processes' }).press('Enter');
  await page.getByRole('searchbox', { name: 'Filter by name' }).fill('node');
  await page.getByRole('table', { name: 'Processes' }).locator('tbody tr').first().focus();
  await page.keyboard.press('Enter');
  expect((await calls(page, 'inspect')).every((c) => c.args?.arguments === false)).toBe(true);
  const show = page.getByRole('button', { name: 'Show command line' });
  await show.focus();
  await page.keyboard.press('Enter');
  await expect(page.getByText('--token=[redacted]')).toBeVisible();
  expect((await calls(page, 'inspect')).some((c) => c.args?.arguments === true)).toBe(true);
});

test('Ctrl+K palette finds a section and returns focus on Escape', async ({ page }) => {
  await open(page);
  const search = page.getByRole('button', { name: 'Search and commands (Ctrl+K)' });
  await search.focus();
  await page.keyboard.press('Control+k');
  const box = page.getByRole('combobox', { name: 'Search apps, ports and commands' });
  await expect(box).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(box).toBeHidden();
  await expect(search).toBeFocused();
  await page.keyboard.press('Control+k');
  await page.keyboard.type('go to ports');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { level: 1, name: 'Ports' })).toBeVisible();
  await page.keyboard.press('Control+k');
  await page.keyboard.type('inspect node');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('complementary', { name: 'node.exe' })).toBeVisible();
});

test('settings apply instantly with switches and show inline validation (U5)', async ({ page }) => {
  await open(page, 'settings');
  const sw = page.getByRole('switch', { name: 'Command line and MCP access' });
  await expect(sw).toHaveAttribute('aria-checked', 'false');
  await sw.focus();
  await page.keyboard.press('Space');
  await expect(sw).toHaveAttribute('aria-checked', 'true');
  expect((await calls(page, 'configure')).at(-1)?.args).toEqual({ patch: { Integrations: true } });

  const input = page.getByRole('textbox', { name: 'Project folder path' });
  await input.focus();
  await page.keyboard.type('src\\relative');
  await page.keyboard.press('Enter');
  await expect(input).toHaveAttribute('aria-invalid', 'true');
  await expect(page.getByRole('alert').filter({ hasText: 'is not a full folder path' })).toBeVisible();
  await input.fill('D:\\code\\site');
  await page.keyboard.press('Enter');
  await expect(input).toHaveAttribute('aria-invalid', 'false');
  await expect(page.getByRole('list', { name: 'Project folders' }).getByText('D:\\code\\site')).toBeVisible();

  const dark = page.getByRole('group', { name: 'Appearance' }).getByRole('button', { name: 'Dark' });
  await dark.focus();
  await page.keyboard.press('Enter');
  await expect(dark).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  // No dialog of any kind appeared.
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('the first close explains the tray once (U8)', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.__pulseMock.emit('pulse://close-requested', null));
  const sheet = page.getByRole('alertdialog', { name: 'Pulse keeps running in the notification area' });
  await expect(sheet).toBeVisible();
  await expect(sheet.getByRole('button', { name: 'Close to the notification area' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(sheet).toBeHidden();
  expect(await calls(page, 'close_to_tray')).toHaveLength(1);
});

test('values update while a row keeps keyboard focus (B1)', async ({ page }) => {
  await open(page, 'processes');
  const row = page.getByRole('table', { name: 'Apps' }).locator('tbody tr').nth(2);
  await row.focus();
  const key = await row.getAttribute('data-key');
  await tick(page, 3);
  await expect(page.locator(`tr[data-key="${key!.replace(/\\/g, "\\\\")}"]`)).toBeFocused();
});
