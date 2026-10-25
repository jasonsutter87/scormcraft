import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('a new layer is added, holds a block, and is saved', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Layers', exact: true }).first().click();
  const pane = page.locator('aside, section').filter({ hasText: 'Base layer' }).first();
  await expect(pane).toBeVisible();
  await pane.getByRole('button', { name: /new layer|add a layer|\+/i }).first().click();
  await expect(pane.getByText(/Layer 1|New layer/)).toBeVisible();
  // While a layer is being edited, inserted blocks go on it.
  await page.getByRole('button', { name: 'Add a text box' }).click();
  await waitSaved(page);
  const c = await savedCourse(id);
  const slide = c.course.scenes[0].slides[0];
  expect(slide.layers?.length).toBe(1);
  expect(slide.layers[0].blocks.some((b: any) => b.type === 'text')).toBe(true);
});
