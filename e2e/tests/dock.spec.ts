import { test, expect, openCourse, panelMenu } from './helpers';
import type { Page } from '@playwright/test';

// The panels around the slide: docked, stacked, sharing a place as tabs, or
// floating (apps/studio/src/editor/dock).

test.use({ skin: 'classic' });

const side = (page: Page, name: string) => page.getByRole('group', { name, exact: true });
const tab = (page: Page, key: string) => page.locator(`#dock-tab-${key}`);

/** Pull a panel by its tab to a place in the window, and let go there. */
async function pull(page: Page, key: string, x: number, y: number) {
  const t = (await tab(page, key).boundingBox())!;
  await page.mouse.move(t.x + 12, t.y + 12);
  await page.mouse.down();
  await page.mouse.move(x, y, { steps: 5 });
  await expect(page.locator('.dock-drop')).toBeVisible();
  await page.mouse.up();
}

test('a panel can be pulled off its side to float, onto another as a tab, and back to an edge', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  const main = (await page.locator('.editor-main').boundingBox())!;
  await pull(page, 'notes', main.x + main.width / 2, main.y + main.height / 2);
  await expect(page.locator('.dock-float').getByRole('tab', { name: 'Notes' })).toBeVisible();
  await expect(page.getByRole('status').filter({ hasText: 'Notes now floats over the slide.' })).toHaveCount(1);

  const slides = (await page.locator('.dock-group[data-panel=slides]').boundingBox())!;
  await pull(page, 'notes', slides.x + slides.width / 2, slides.y + slides.height / 2);
  await expect(side(page, 'Panels on the left').getByRole('tab')).toHaveText(['Slides', 'Notes']);
  // A click on a tab shows its panel.
  await tab(page, 'slides').click();
  await expect(page.locator('.thumbs')).toBeVisible();
  await expect(tab(page, 'slides')).toHaveAttribute('aria-selected', 'true');

  await pull(page, 'notes', main.x + main.width - 4, main.y + main.height / 2);
  await expect(side(page, 'Panels on the right').getByRole('tab', { name: 'Notes' })).toBeVisible();
});

test('Escape gives up a drag', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  const t = (await tab(page, 'slides').boundingBox())!;
  await page.mouse.move(t.x + 12, t.y + 12);
  await page.mouse.down();
  await page.mouse.move(700, 500, { steps: 3 });
  await expect(page.locator('.dock-drop')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.dock-drop')).toHaveCount(0);
  await page.mouse.up();
  await expect(side(page, 'Panels on the left').getByRole('tab')).toHaveText(['Slides']);
});

test('the panel menu does the same from the keyboard, and the layout is there after a reload', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await panelMenu(page, 'Notes', 'Tab with Triggers');
  await expect(tab(page, 'notes')).toBeFocused();
  await page.keyboard.press('ArrowLeft');
  await expect(tab(page, 'triggers')).toBeFocused();
  await expect(tab(page, 'triggers')).toHaveAttribute('aria-selected', 'true');
  await panelMenu(page, 'Format', 'Move above the slide');
  const edge = page.getByRole('separator', { name: 'Format height' });
  const before = Number(await edge.getAttribute('aria-valuenow'));
  await edge.focus();
  await page.keyboard.press('ArrowDown');
  await expect(edge).toHaveAttribute('aria-valuenow', String(before + 16));
  await page.getByRole('button', { name: 'Close Slides' }).click();

  await page.reload();
  await expect(side(page, 'Panels above the slide').getByRole('tab')).toHaveText(['Format']);
  await expect(edge).toHaveAttribute('aria-valuenow', String(before + 16));
  await expect(side(page, 'Panels on the right').getByRole('tab')).toHaveText(['Triggers', 'Notes']);
  await expect(side(page, 'Panels on the left')).toHaveCount(0);

  await page.getByRole('tab', { name: 'View', exact: true }).click();
  await page.getByRole('button', { name: /^Reset panels/ }).click();
  await expect(side(page, 'Panels on the left').getByRole('tab')).toHaveText(['Slides']);
  await expect(side(page, 'Panels on the right').getByRole('tab')).toHaveText(['Triggers', 'Format']);
  await expect(side(page, 'Panels below the slide').getByRole('tab')).toHaveText(['Notes']);
});

test('opening a panel that is behind another brings it to the front', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await panelMenu(page, 'Notes', 'Tab with Format');
  const notes = page.locator('.statusbar').getByRole('button', { name: 'Format', exact: true });
  await notes.click();
  await expect(tab(page, 'format')).toHaveAttribute('aria-selected', 'true');
  // Pressed again, it closes.
  await notes.click();
  await expect(tab(page, 'format')).toHaveCount(0);
  await expect(tab(page, 'notes')).toHaveAttribute('aria-selected', 'true');
});
