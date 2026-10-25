import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('an effect added in the Animation pane is saved on the slide timeline', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  await page.getByRole('button', { name: 'Add a text box' }).click();
  const before = ((await savedCourse(id)).course.scenes[0].slides[1].timeline?.entries ?? []).length;
  await page.getByRole('button', { name: /Effects, timing and motion paths/ }).click();
  const pane = page.locator('.animation-pane');
  await expect(pane).toBeVisible();
  await pane.getByRole('button', { name: /Fade/ }).first().click();
  await waitSaved(page);
  const after = ((await savedCourse(id)).course.scenes[0].slides[1].timeline?.entries ?? []).length;
  expect(after).toBe(before + 1);
});
