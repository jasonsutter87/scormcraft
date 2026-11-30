import { test, expect, openCourse, savedCourse, waitSaved, importCourse, sample } from './helpers';

test('a slide transition is saved', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  await page.getByRole('button', { name: 'How this slide comes in' }).click();
  await page.getByRole('button', { name: /^Push|^Wipe|^Zoom/ }).first().click();
  await waitSaved(page);
  const slide = (await savedCourse(id)).course.scenes[0].slides[2];
  expect(slide.transition?.type ?? slide.transition?.kind).toBeTruthy();
});

/** Import customer-service with every slide coming in by `kind`, free to
 * move around, and open it in Present. */
async function presentWith(page: any, kind: string) {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  for (const s of c.scenes.flatMap((x: any) => x.slides)) s.transition = { type: kind, duration: 1500 };
  const id = await importCourse(c);
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'Present' }).click();
  const show = page.getByRole('dialog', { name: 'Slide show' });
  await expect(show.locator('.scormcraft-player')).toBeVisible();
  return show;
}

test('Push moves the old slide out as the new one comes in, then the old one goes', async ({ page }) => {
  const show = await presentWith(page, 'push');
  await show.getByRole('button', { name: /^Next/ }).click();
  const leaving = show.locator('.scormcraft-leaving.scormcraft-leave-left');
  await expect(leaving).toHaveCount(1);
  // On its way out, it can't be clicked or read.
  await expect(leaving).toHaveAttribute('aria-hidden', 'true');
  await expect(show.locator('.scormcraft-enter-left')).toHaveCount(1);
  await expect(leaving).toHaveCount(0, { timeout: 4000 });
});

test('with no transition nothing is left behind', async ({ page }) => {
  const show = await presentWith(page, 'none');
  await show.getByRole('button', { name: /^Next/ }).click();
  await expect(show.getByText('2 / 12')).toBeVisible();
  await expect(show.locator('.scormcraft-leaving')).toHaveCount(0);
});
