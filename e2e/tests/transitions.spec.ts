import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('a slide transition is saved', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  await page.getByRole('button', { name: 'How this slide comes in' }).click();
  await page.getByRole('button', { name: /^Push|^Wipe|^Zoom/ }).first().click();
  await waitSaved(page);
  const slide = (await savedCourse(id)).course.scenes[0].slides[2];
  expect(slide.transition?.type ?? slide.transition?.kind).toBeTruthy();
});
