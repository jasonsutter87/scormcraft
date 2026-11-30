import { test, expect, openCourse, waitSaved } from './helpers';

test('Present plays the course in the real player, Next moves on, Escape ends it', async ({ page }) => {
  await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Present' }).click();
  const show = page.getByRole('dialog', { name: 'Slide show' });
  await expect(show).toBeVisible();
  await expect(show.locator('.scormcraft-player')).toBeVisible();
  // The course is linear: Next waits for the slide to finish.
  await show.getByRole('button', { name: /^Next/ }).click();
  await expect(show.getByText('Finish this slide to continue.')).toBeVisible();
  await expect(show.getByText('1 / 12')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(show).toBeHidden();
});

test('in a linear course the menu shows slides ahead as locked, and says why', async ({ page }) => {
  await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Present' }).click();
  const show = page.getByRole('dialog', { name: 'Slide show' });
  const outline = show.getByRole('navigation', { name: 'Course outline' });
  if (!(await outline.isVisible())) {
    await show.getByRole('button', { name: /^(Menu|Course menu and panels)$/ }).click();
  }
  const next = outline.getByRole('button', { name: /Exam question 1/ });
  await expect(next).toHaveAttribute('aria-disabled', 'true');
  await expect(next).toHaveCSS('cursor', 'not-allowed');
  await next.click({ force: true }); // aria-disabled, but a click still explains
  // Still on the first slides: the click was refused, with the reason.
  await expect(show.locator('.scormcraft-toast, [role=status]').filter({ hasText: /./ }).first()).toBeVisible();
  await expect(show.getByText(/^(1|2) \/ 12$/)).toBeVisible();
});

test('a wrong answer offers the review slide, and going there skips the navigation rules', async ({ page }) => {
  await openCourse(page, 'phishing-awareness');
  // Exam question 1 sends wrong answers back to "Red flags in the message" (slide 4).
  await page.getByRole('button', { name: /^Slide 9:/ }).click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  await page.getByRole('combobox', { name: 'Review slide when wrong' }).selectOption({ label: 'Red flags in the message' });
  await waitSaved(page);
  await page.keyboard.press('Shift+F5');
  const show = page.getByRole('dialog', { name: 'Slide show' });
  await expect(show.getByText('9 / 12')).toBeVisible();
  await show.getByText(/^Click the link quickly/).click();
  await show.getByRole('button', { name: /^Submit/ }).click();
  await show.getByRole('button', { name: 'Review the topic' }).click();
  await expect(show.getByText('4 / 12')).toBeVisible();
});
