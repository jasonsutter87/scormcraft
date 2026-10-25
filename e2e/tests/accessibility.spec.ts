import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('File > Settings sets the WCAG level and Info checks the course against it', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'File', exact: true }).click();
  await page.getByRole('button', { name: 'Info', exact: true }).first().click();
  // The samples pass AA.
  await expect(page.getByRole('heading', { name: 'Accessibility · WCAG AA' })).toBeVisible();
  await expect(page.getByText('Nothing to fix: the check found no problems at this level.')).toBeVisible();

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('combobox', { name: 'Meet WCAG' }).selectOption('AAA');
  const min = page.getByRole('spinbutton', { name: 'Minimum text size (px)' });
  await min.fill('20');
  await min.press('Enter');
  await waitSaved(page);
  const a11y = (await savedCourse(id)).course.a11y;
  expect(a11y.wcagLevel).toBe('AAA');
  expect(a11y.minimumFontSize).toBe(20);

  // At AAA, with 20 px text the minimum, there is something to fix, and
  // "Go to it" goes to the slide with the block selected.
  await page.getByRole('button', { name: 'Info', exact: true }).first().click();
  await expect(page.getByRole('heading', { name: 'Accessibility · WCAG AAA' })).toBeVisible();
  await expect(page.getByText(/thing\(s\) to fix to meet WCAG AAA/)).toBeVisible();
  await page.getByRole('button', { name: 'Go to it' }).first().click();
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Accessibility', exact: true })).toBeVisible();
});

test('the Format pane marks a block decorative or gives it screen reader text', async ({ page }) => {
  const id = await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  await page.locator('.canvas-overlay [aria-label="Title"], .canvas-overlay [title="Title"]').first().click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();

  const spoken = page.getByRole('textbox', { name: 'Screen reader text' });
  await spoken.fill('The three hazards');
  await spoken.press('Tab');
  await waitSaved(page);
  expect(JSON.stringify((await savedCourse(id)).course.scenes[0].slides[2])).toContain('"altText":{"en":"The three hazards"}');

  await page.getByRole('checkbox', { name: /Decorative/ }).check();
  await expect(spoken).toBeHidden();
  await waitSaved(page);
  expect(JSON.stringify((await savedCourse(id)).course.scenes[0].slides[2])).toContain('"decorative":true');
});
