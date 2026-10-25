import { test, expect, openCourse, savedCourse, slideIds, waitSaved } from './helpers';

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
