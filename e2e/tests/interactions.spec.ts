import { test, expect, openCourse } from './helpers';
import type { Page } from '@playwright/test';

/** Add a ready-made slide and play it. */
async function play(page: Page, name: string) {
  await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: /Add a chart, slider/ }).click();
  await page.getByRole('menuitem', { name }).click();
  if (/Button|Carousel/.test(name)) await expect(page.getByText(/^Editing layer/)).toBeVisible();
  await shot(page, `${name} editor`);
  await page.getByRole('button', { name: 'Preview', exact: true }).click();
  return page.locator('.scormcraft-player');
}

/** Pictures of each for a person to look at, when asked for. */
async function shot(page: Page, name: string) {
  if (process.env.E2E_SHOTS) await page.screenshot({ path: `${process.env.E2E_SHOTS}/${name}.png` });
}

test('reveal, one at a time: opening a card closes the one before, from the mouse or the keyboard', async ({ page }) => {
  const player = await play(page, 'Reveal, One at a Time');
  const card = (n: number) => player.getByRole('button', { name: `Topic ${n}`, exact: true });
  const text = player.getByText('Add what this card reveals.');
  await expect(card(1)).toHaveAttribute('aria-pressed', 'false');
  await expect(text).toHaveCount(0);
  await card(1).click();
  await expect(card(1)).toHaveAttribute('aria-pressed', 'true');
  await expect(text).toHaveCount(1);
  await card(2).focus();
  await page.keyboard.press('Enter');
  await expect(card(1)).toHaveAttribute('aria-pressed', 'false');
  await expect(card(2)).toHaveAttribute('aria-pressed', 'true');
  await expect(card(2)).toBeFocused();
  await expect(text).toHaveCount(1);
  await shot(page, 'Reveal one');
  await page.keyboard.press('Enter');
  await expect(text).toHaveCount(0);
});

test('reveal, several open: cards open and close on their own', async ({ page }) => {
  const player = await play(page, 'Reveal, Several Open');
  const text = player.getByText('Add what this card reveals.');
  for (const n of [1, 2, 3]) await player.getByRole('button', { name: `Topic ${n}`, exact: true }).click();
  await expect(text).toHaveCount(3);
  await shot(page, 'Reveal many');
  await player.getByRole('button', { name: 'Topic 2', exact: true }).click();
  await expect(text).toHaveCount(2);
});

test('button bar: each button shows its own panel, and stays within reach', async ({ page }) => {
  const player = await play(page, 'Button Bar');
  const panel = player.locator('.scormcraft-layer');
  await expect(panel).toHaveAttribute('aria-label', 'Topic 1');
  for (const n of [3, 2, 4, 1]) {
    await player.getByRole('button', { name: `Topic ${n}`, exact: true }).click();
    await expect(panel).toHaveCount(1);
    await expect(panel).toHaveAttribute('aria-label', `Topic ${n}`);
    await expect(player.locator('[aria-pressed="true"]')).toHaveText(`Topic ${n}`);
    if (n === 2) await shot(page, 'Button bar');
  }
});

test('carousel: Next and Back step through the panels, and the keyboard keeps its place', async ({ page }) => {
  const player = await play(page, 'Carousel');
  const panel = player.locator('.scormcraft-layer');
  await expect(panel).toContainText('1 of 4');
  await expect(panel.getByRole('button', { name: 'Back' })).toHaveCount(0);
  await panel.getByRole('button', { name: 'Next' }).click();
  await expect(panel).toContainText('2 of 4');
  await shot(page, 'Carousel');
  // The panel has focus, so its own buttons come next.
  await page.keyboard.press('Tab');
  await expect(panel.getByRole('button', { name: 'Back' })).toBeFocused();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Enter');
  await expect(panel).toContainText('3 of 4');
  await panel.getByRole('button', { name: 'Back' }).click();
  await expect(panel).toContainText('2 of 4');
});
