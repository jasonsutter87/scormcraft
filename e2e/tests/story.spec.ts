import { test, expect, openCourse } from './helpers';

test('Story View maps the scenes and slides, and Escape closes it', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: /Story View: every scene/ }).click();
  await expect(page.getByText('2 scenes · 12 slides')).toBeVisible();
  for (const name of ['Training', 'Exam', 'Welcome', 'Results', 'Exam question 1']) {
    await expect(page.getByText(name, { exact: true }).first()).toBeVisible();
  }
  await page.keyboard.press('Escape');
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeVisible();
});
