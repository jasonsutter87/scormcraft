import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('Change design lays the slide out again and keeps its words', async ({ page }) => {
  const id = await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  const words = (s: any) => JSON.stringify(s).match(/"en":"[^"]+"/g)?.sort();
  const before = words((await savedCourse(id)).course.scenes[0].slides[2]);
  await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
  await page.getByRole('button', { name: 'Designs' }).click();
  await page.getByRole('button', { name: 'Bento' }).click();
  await waitSaved(page);
  const slide = (await savedCourse(id)).course.scenes[0].slides[2];
  expect(slide.blocks[0].name).toBe('Design: bento');
  expect(words(slide)).toEqual(before);
});

test('applying a theme pack restyles the course', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
  const card = page.locator('.pack-card').filter({ hasText: 'Field Manual' });
  await card.getByRole('button', { name: /Apply/ }).click();
  await waitSaved(page);
  const c = (await savedCourse(id)).course;
  expect(c.theme.pack?.id).toBe('field-manual');
  expect(c.theme.player?.preset).toBe('classic');
});

test("a pack's colourway recolours the course", async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
  const card = page.locator('.pack-card').filter({ hasText: 'Field Manual' });
  await card.getByRole('button', { name: /Apply/ }).click();
  await waitSaved(page);
  const before = (await savedCourse(id)).course.theme.colors.accent;
  const ways = card.getByRole('button', { name: /^Colourway / });
  expect(await ways.count()).toBeGreaterThan(1);
  // Pick one that isn't the one in use.
  const n = await ways.count();
  for (let i = 0; i < n; i++) {
    if ((await ways.nth(i).getAttribute('aria-pressed')) !== 'true') {
      await ways.nth(i).click();
      break;
    }
  }
  await waitSaved(page);
  expect((await savedCourse(id)).course.theme.colors.accent).not.toBe(before);
});
