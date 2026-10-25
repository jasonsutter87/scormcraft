import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('File > Info checks for problems and Player changes the layout', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: 'File' }).click();
  await page.getByRole('button', { name: 'Info', exact: true }).first().click();
  // The problem check runs by itself.
  await expect(page.getByText('No problems found. This course can be saved and played.')).toBeVisible();
  await page.getByRole('button', { name: 'Player' }).click();
  await page.getByRole('radio', { name: /Minimal/ }).click();
  await waitSaved(page);
  expect((await savedCourse(id)).course.theme.player?.preset).toBe('minimal');
});

test('the voiceover window opens with its voices', async ({ page }) => {
  await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: /Narration and subtitles for this slide/ }).click();
  const dialog = page.getByRole('dialog').filter({ hasText: /Voiceover/ });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole('combobox').first()).toBeVisible();
});
