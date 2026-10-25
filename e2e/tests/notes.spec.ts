import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('speaker notes are saved per slide', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  const notes = page.getByRole('textbox', { name: 'Slide notes' });
  await notes.fill('Say hello and set expectations.');
  await waitSaved(page);
  expect((await savedCourse(id)).course.scenes[0].slides[0].notes).toBe('Say hello and set expectations.');
  // Another slide has its own notes.
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  await expect(notes).not.toHaveValue('Say hello and set expectations.');
});
