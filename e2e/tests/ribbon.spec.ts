import { test, expect, openCourse } from './helpers';

// The Classic skin lays the editor out like an Office app: a File button and
// tabs over a ribbon of groups, a strip of open views, and a docked panel.

test.use({ skin: 'classic' });

test('Classic is a ribbon app: File, tabs, groups, open views and a docked panel', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await expect(page.getByRole('button', { name: 'File', exact: true })).toBeVisible();
  const tabs = page.getByRole('tablist', { name: 'Ribbon' }).getByRole('tab');
  await expect(tabs).toHaveText(['Home', 'Insert', 'Slides', 'Design', 'Transitions', 'Animations', 'View', 'Help']);
  await expect(page.getByRole('group', { name: 'Clipboard' })).toBeVisible();
  await expect(page.getByRole('tablist', { name: 'Open views' })).toBeVisible();
  // The side panel is docked, with Triggers and Slide Properties in sections.
  const dock = page.getByRole('complementary', { name: 'Side panel' });
  await expect(dock.getByRole('button', { name: 'Triggers', exact: true })).toHaveAttribute('aria-expanded', 'true');
  await expect(dock.getByRole('button', { name: 'Slide Properties' })).toHaveAttribute('aria-expanded', 'true');
  await dock.getByRole('button', { name: 'Triggers', exact: true }).click();
  await expect(dock.getByRole('button', { name: 'Triggers', exact: true })).toHaveAttribute('aria-expanded', 'false');
});

test('the arrow keys move between tabs, and a button on a tab does its job', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await page.getByRole('tab', { name: 'Home' }).focus();
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('tab', { name: 'Insert' })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('tab', { name: 'Insert' })).toBeFocused();
  await page.keyboard.press('End');
  await expect(page.getByRole('tab', { name: 'Help' })).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('tab', { name: 'Home' })).toBeFocused();
  await page.getByRole('tab', { name: 'Insert' }).click();
  const before = await page.locator('.canvas-hit').count();
  await page.getByRole('button', { name: 'Add a text box' }).click();
  await expect(page.locator('.canvas-hit')).toHaveCount(before + 1);
  // Selecting something brings up the Format tab.
  await expect(page.getByRole('tab', { name: 'Format' })).toBeVisible();
});

test('File opens the backstage, and the view tab switches Story View', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: 'File', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'File' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Recent' })).toBeVisible();
  await page.keyboard.press('Escape');
  await page.getByRole('tab', { name: 'Story View' }).click();
  await expect(page.getByRole('heading', { name: 'Story View' })).toBeVisible();
});
