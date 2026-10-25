import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('a trigger added in the Triggers pane is saved as a sentence', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  await page.getByRole('button', { name: 'Add a button' }).click();
  await page.getByRole('button', { name: /Triggers: make the slide react/ }).click();
  await page.getByRole('button', { name: /New trigger/ }).click();
  const dialog = page.getByRole('dialog', { name: 'New trigger' });
  await expect(dialog.getByText('Go to the next slide — when the user clicks')).toBeVisible();
  await dialog.getByRole('button', { name: 'OK' }).click();
  await waitSaved(page);
  const slide = (await savedCourse(id)).course.scenes[0].slides[1];
  expect(slide.triggers.length).toBeGreaterThan(0);
  // The pane reads it back as a sentence.
  await expect(page.locator('.triggers-pane, aside').filter({ hasText: /When|when/ }).first()).toBeVisible();
});
