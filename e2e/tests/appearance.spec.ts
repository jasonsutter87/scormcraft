import { test, expect } from './helpers';

// Skins: the default is Classic, a pick sticks across reloads, your own
// skins can be saved, and a hostile skin file is cleaned.

const opener = async (page: import('@playwright/test').Page) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'More' }).click();
  await page.getByRole('button', { name: /Appearance/ }).click();
  await expect(page.getByRole('dialog', { name: 'Appearance' })).toBeVisible();
};
const accent = (page: import('@playwright/test').Page) => page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--accent').trim());
const layout = (page: import('@playwright/test').Page) => page.evaluate(() => document.documentElement.getAttribute('data-layout'));

test.use({ skin: 'classic' });

test.beforeEach(async ({ page }) => {
  // Start clean once per test, not on every reload.
  await page.addInitScript(() => { try { if (!sessionStorage.getItem('fresh')) { localStorage.clear(); sessionStorage.setItem('fresh', '1'); } } catch { /* blocked */ } });
});

test('new and existing users start on Classic, with the ribbon', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Courses' })).toBeVisible();
  expect(await accent(page)).toBe('#1a68d3');
  expect(await layout(page)).toBe('ribbon');
  await opener(page);
  await expect(page.getByRole('radio', { name: /^Classic/ })).toHaveAttribute('aria-checked', 'true');
  await expect(page.getByText('a white ribbon with tabs and a blue accent')).toBeVisible();
});

test('a picked skin is kept, and the editor follows its layout', async ({ page }) => {
  await opener(page);
  await page.getByRole('radio', { name: /^Night Gum/ }).click();
  expect(await accent(page)).toBe('#9fd8c6');
  expect(await layout(page)).toBe('floating');
  await page.keyboard.press('Escape');
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Courses' })).toBeVisible();
  expect(await accent(page)).toBe('#9fd8c6');
  await page.getByRole('link', { name: /Workplace Safety Essentials/ }).first().click();
  await expect(page.getByRole('textbox', { name: 'Course title' })).toBeVisible();
  await expect(page.getByRole('tab', { name: 'Design' })).toHaveCount(0);
  // Back to the ribbon: the docked tabs appear.
  await page.getByRole('link', { name: 'SCORMCraft' }).click();
  await opener(page);
  await page.getByRole('radio', { name: /^Classic/ }).click();
  await page.keyboard.press('Escape');
  await page.getByRole('link', { name: /Workplace Safety Essentials/ }).first().click();
  await expect(page.getByRole('tab', { name: 'Design' })).toBeVisible();
  await page.getByRole('tab', { name: 'Design' }).click();
  await expect(page.locator('#ribbon-panel')).toContainText('Slide Size');
});

test('edit a colour, undo it, and save your own skin', async ({ page }) => {
  await opener(page);
  await page.getByRole('textbox', { name: 'Accent as a hex code', exact: true }).fill('#c0392b');
  await page.getByRole('textbox', { name: 'Accent as a hex code', exact: true }).dispatchEvent('change');
  expect(await accent(page)).toBe('#c0392b');
  await page.getByRole('button', { name: 'Undo changes' }).click();
  expect(await accent(page)).toBe('#1a68d3');
  await page.getByRole('textbox', { name: 'Accent as a hex code', exact: true }).fill('#c0392b');
  await page.getByRole('textbox', { name: 'Accent as a hex code', exact: true }).dispatchEvent('change');
  await page.getByRole('textbox', { name: 'Name for your skin' }).fill('Brick');
  await page.getByRole('button', { name: 'Save as mine' }).click();
  await expect(page.getByRole('radio', { name: /^Brick/ })).toHaveAttribute('aria-checked', 'true');
  await page.keyboard.press('Escape');
  await page.reload();
  expect(await accent(page)).toBe('#c0392b');
});

test('a hostile skin file is cleaned, an oversized one refused', async ({ page }) => {
  await opener(page);
  const file = JSON.stringify({
    format: 'scormskin', version: 1, name: 'Sneaky', layout: 'floating',
    tokens: { accent: '#0a7d5a', bg: 'url(https://evil.example/x.png)', font: 'Arial; } body { display: none' },
  });
  await page.locator('input[type=file][aria-label="Import a skin file"]').setInputFiles({ name: 'sneaky.scormskin', mimeType: 'application/json', buffer: Buffer.from(file) });
  await expect(page.getByText('Imported "Sneaky"')).toBeVisible();
  await expect(page.getByText(/isn't a plain colour/)).toBeVisible();
  expect(await accent(page)).toBe('#0a7d5a');
  const css = await page.evaluate(() => document.getElementById('skin')!.textContent!);
  expect(css).not.toContain('url(');
  expect(css).not.toContain('evil');
  await page.locator('input[type=file][aria-label="Import a skin file"]').setInputFiles({ name: 'big.scormskin', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({ format: 'scormskin', version: 1, name: 'x', pad: 'a'.repeat(20000) })) });
  await expect(page.getByText(/too big/)).toBeVisible();
});
