import { test, expect, openCourse, importCourse, sample } from './helpers';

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

test('Story View draws the slides in view, not all of a long course', async ({ page }) => {
  const course = sample('customer-service');
  const first = course.scenes[0].slides[0];
  const copies = Array.from({ length: 150 }, (_, k) => {
    const n = k.toString(16).padStart(8, '0');
    const text = JSON.stringify(first).replace(/[0-9a-f]{8}(-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})/g, (_m, tail) => `${n}${tail}`);
    const slide = JSON.parse(text);
    slide.name = `Long ${k + 1}`;
    slide.triggers = [];
    return slide;
  });
  course.scenes = [{ ...course.scenes[0], slides: copies }];
  const id = await importCourse(course);
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: /Story View: every scene/ }).click();
  const nodes = page.locator('.story-node');
  await expect(nodes).toHaveCount(150);
  // Fitted to the whole map, slides are tiny: only the open slide is drawn.
  await expect.poll(() => page.locator('.story-node .scormcraft-stage').count()).toBeLessThan(3);
  // Zoomed in, the slides in view are drawn and the rest are not.
  const zoomIn = page.locator('.story').getByRole('button', { name: 'Zoom in' });
  for (let i = 0; i < 12; i++) await zoomIn.click();
  await expect.poll(() => page.locator('.story-node .scormcraft-stage').count()).toBeGreaterThan(0);
  expect(await page.locator('.story-node .scormcraft-stage').count()).toBeLessThan(60);
  // Keyboard and selection still work on a slide that is not drawn.
  await page.locator('.story').getByRole('button', { name: /^Slide 150:/ }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeVisible();
  await expect(page.getByRole('button', { name: /^Slide 150:/ })).toHaveAttribute('aria-current', 'true');
});
