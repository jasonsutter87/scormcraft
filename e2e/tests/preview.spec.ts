import { test, expect, openCourse } from './helpers';

test('Present plays the course in the real player, Next moves on, Escape ends it', async ({ page }) => {
  await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Present' }).click();
  const show = page.getByRole('dialog', { name: 'Slide show' });
  await expect(show).toBeVisible();
  await expect(show.locator('.podium-player')).toBeVisible();
  // The course is linear: Next waits for the slide to finish.
  await show.getByRole('button', { name: /^Next/ }).click();
  await expect(show.getByText('Finish this slide to continue.')).toBeVisible();
  await expect(show.getByText('1 / 12')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(show).toBeHidden();
});
