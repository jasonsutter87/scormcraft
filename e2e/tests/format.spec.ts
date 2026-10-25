import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('the Format pane edits the selected text and the change is saved', async ({ page }) => {
  const id = await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  // Select the slide's title on the canvas.
  await page.locator('.canvas-overlay [aria-label="Title"], .canvas-overlay [title="Title"]').first().click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  const size = page.getByRole('spinbutton', { name: 'Size' });
  await expect(size).toBeVisible();
  await size.fill('50');
  await size.press('Enter');
  await waitSaved(page);
  const json = JSON.stringify((await savedCourse(id)).course.scenes[0].slides[2]);
  expect(json).toContain('"fontSize":50');
});
