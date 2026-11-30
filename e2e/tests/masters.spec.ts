import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

const slides = (c: any) => c.course.scenes.flatMap((s: any) => s.slides);

test('a slide becomes a master that other slides draw behind their own, until it is deleted', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  const props = async () => {
    await page.getByRole('button', { name: 'More' }).click();
    await page.getByRole('menuitem', { name: 'Slide properties…' }).click();
  };
  await props();
  await page.getByRole('button', { name: 'New master from this slide' }).click();
  await page.getByRole('button', { name: 'Done' }).click();
  await waitSaved(page);
  let c = await savedCourse(id);
  expect(c.course.slideMasters.length).toBe(1);
  expect(c.course.slideMasters[0].blocks.length).toBe(slides(c)[0].blocks.length);

  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  await props();
  await page.getByRole('combobox', { name: 'Slide master' }).selectOption({ index: 1 });
  await waitSaved(page);
  c = await savedCourse(id);
  expect(slides(c)[1].slideMasterId).toBe(c.course.slideMasters[0].id);
  // The canvas draws the master behind the slide.
  await expect(page.getByRole('main', { name: 'Slide canvas' }).locator('.scormcraft-master > *').first()).toBeAttached();

  await page.getByRole('button', { name: 'Delete this master' }).click();
  await page.getByRole('button', { name: 'Done' }).click();
  await waitSaved(page);
  c = await savedCourse(id);
  expect(c.course.slideMasters ?? []).toEqual([]);
  expect(slides(c)[1].slideMasterId ?? null).toBeNull();
});
