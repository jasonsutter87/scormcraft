import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('File > History restores an earlier version, as a new save that undo reverses', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  const title = page.getByRole('textbox', { name: 'Course title' });
  const original = await title.inputValue();
  await title.fill('Renamed for the test');
  await title.press('Enter');
  await waitSaved(page);
  expect((await savedCourse(id)).revision).toBe(2);

  await page.getByRole('button', { name: 'File', exact: true }).click();
  await page.getByRole('button', { name: 'History', exact: true }).click();
  const list = page.getByRole('list', { name: 'Saved versions, newest first' });
  await expect(list.locator('li').first()).toContainText('Version 2');
  await expect(list.locator('li').first()).toContainText('Current');
  await expect(list).toContainText('Tess Tester');

  await page.getByRole('button', { name: 'Restore version 1…' }).click();
  await page.getByRole('button', { name: 'Restore version 1', exact: true }).click();
  // Back in the editor, as it was.
  await expect(title).toHaveValue(original);
  await waitSaved(page);
  const saved = await savedCourse(id);
  expect(saved.revision).toBe(3);
  expect(saved.course.metadata.title.en).toBe(original);

  // One undo returns to where we were.
  await page.getByRole('main', { name: 'Slide canvas' }).click({ position: { x: 5, y: 5 } });
  await page.keyboard.press('Meta+z');
  await expect(title).toHaveValue('Renamed for the test');
});
