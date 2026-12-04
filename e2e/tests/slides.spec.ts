import { test, expect, openCourse, savedCourse, slideIds, waitSaved, importCourse, sample } from './helpers';

test('new, duplicate, rename and delete slides, saved', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  const start = slideIds(await savedCourse(id)).length;
  await page.getByRole('button', { name: /^New slide \(/ }).click();
  await waitSaved(page);
  expect(slideIds(await savedCourse(id)).length).toBe(start + 1);

  await page.getByRole('button', { name: /^Slide 1:/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Duplicate Slide' }).click();
  await waitSaved(page);
  expect(slideIds(await savedCourse(id)).length).toBe(start + 2);

  await page.getByRole('button', { name: /^Slide 1:/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Rename Slide…' }).click();
  // The field takes focus with the old name selected.
  await expect(page.locator('.studio-rename')).toBeFocused();
  await page.keyboard.type('Hello there');
  await page.keyboard.press('Enter');
  await waitSaved(page);
  expect(JSON.stringify((await savedCourse(id)).course)).toContain('"name":"Hello there"');

  await page.getByRole('button', { name: /^Slide 2:/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Delete Slide' }).click();
  await waitSaved(page);
  expect(slideIds(await savedCourse(id)).length).toBe(start + 1);
});

test('Delete slide in the More menu and the Delete key both delete a slide', async ({ page }) => {
  const id = await openCourse(page, 'workplace-safety');
  const start = slideIds(await savedCourse(id)).length;
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  await page.getByRole('button', { name: 'More', exact: true }).click();
  await page.getByRole('menuitem', { name: /Delete slide/ }).click();
  await waitSaved(page);
  expect(slideIds(await savedCourse(id)).length).toBe(start - 1);
  // The studio is still working.
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeVisible();

  await page.getByRole('button', { name: /^Slide 3:/ }).focus();
  await page.keyboard.press('Delete');
  await waitSaved(page);
  expect(slideIds(await savedCourse(id)).length).toBe(start - 2);
});

test('a long course draws only the thumbnails in view, and the rest appear as the list scrolls', async ({ page }) => {
  const course = sample('customer-service');
  const first = course.scenes[0].slides[0];
  const copies = Array.from({ length: 80 }, (_, k) => {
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
  const thumbs = page.locator('.thumbs .thumb');
  await expect(thumbs).toHaveCount(80);
  await expect(thumbs.first().locator('.scormcraft-stage')).toHaveCount(1);
  expect(await page.locator('.thumbs .scormcraft-stage').count()).toBeLessThan(30);
  await page.evaluate(() => { const n = document.querySelector('.thumbs')!; n.scrollTop = n.scrollHeight; });
  await expect(thumbs.last().locator('.scormcraft-stage')).toHaveCount(1);
  await thumbs.last().getByRole('button').click();
  await expect(page.getByRole('button', { name: /^Slide 80:/ })).toHaveAttribute('aria-current', 'true');
});

function uuid(n: number): string {
  const h = n.toString(16).padStart(12, '0');
  return `00000000-0000-4000-8000-${h}`;
}

test('a slide too large to preview is a placeholder in the slide list, and draws when opened', async ({ page }) => {
  const course = sample('customer-service');
  const slide = course.scenes[0].slides[1];
  const block = slide.blocks.find((b: any) => b.type === 'shape') ?? course.scenes[0].slides[0].blocks.find((b: any) => b.type === 'shape');
  slide.name = 'Huge one';
  slide.triggers = [];
  delete slide.timeline;
  const shapes = (g: number) => Array.from({ length: 400 }, (_, k) => ({ ...block, id: `shape-${uuid(9000 + g * 1000 + k)}`, position: { x: 10 + (k % 50), y: 10 + Math.floor(k / 50) } }));
  slide.blocks = [0, 1].map((g) => ({ id: `group-${uuid(8000 + g)}`, type: 'group', position: { x: 0, y: 0 }, size: { width: 100, height: 100 }, children: shapes(g) }));
  const id = await importCourse(course);
  await page.goto(`/courses/${id}`);
  const thumbs = page.locator('.thumbs .thumb');
  await expect(thumbs.nth(1).locator('.thumb-heavy')).toHaveCount(1);
  await expect(thumbs.nth(1).locator('.scormcraft-stage')).toHaveCount(0);
  await expect(thumbs.nth(0).locator('.scormcraft-stage')).toHaveCount(1);
  await thumbs.nth(1).getByRole('button').click();
  await expect(page.getByRole('main', { name: 'Slide canvas' }).locator('.scormcraft-stage')).toHaveCount(1);
});
