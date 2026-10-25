import { test, expect, importCourse, sample, uploadAsset } from './helpers';

// A 1x1 PNG.
const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');

test('the Assets page uploads, says where a file is used, and deletes only unused ones', async ({ page }) => {
  // A picture a course uses.
  const used = await uploadAsset('in-a-course.png', 'image/png', PNG);
  const c = sample('customer-service');
  c.metadata.title = { en: 'Uses the picture' };
  c.scenes[0].slides[0].blocks.push({ id: '00000000-0000-4000-8000-0000000000e1', type: 'image', src: used.path, alt: { en: 'A dot' },
    position: { x: 0, y: 0 }, size: { width: 10, height: 10 } });
  await importCourse(c);

  await page.goto('/');
  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('menuitem', { name: 'Assets' }).click();
  await expect(page.getByRole('heading', { name: 'Assets' })).toBeVisible();

  // Upload one from the page.
  await page.locator('.studio-library-head input[type=file]').setInputFiles({ name: 'spare-dot.png', mimeType: 'image/png', buffer: PNG });
  await expect(page.getByText('Uploaded spare-dot.png.')).toBeVisible();

  const files = page.getByRole('list', { name: 'Files' });
  const usedRow = files.getByRole('listitem').filter({ hasText: 'in-a-course.png' }).first();
  await expect(usedRow.getByText('Used in')).toBeVisible();
  await expect(usedRow.getByRole('button', { name: 'Uses the picture' }).first()).toBeVisible();
  await expect(usedRow.getByRole('button', { name: 'Delete in-a-course.png…' })).toBeDisabled();

  // Find and delete the spare one.
  await page.getByRole('searchbox', { name: 'Find by name' }).fill('spare');
  const spare = files.getByRole('listitem').filter({ hasText: 'spare-dot.png' }).first();
  await expect(spare.getByText('Not used in any course')).toBeVisible();
  await spare.getByRole('button', { name: 'Delete spare-dot.png…' }).click();
  await spare.getByRole('button', { name: 'Delete spare-dot.png', exact: true }).click();
  await expect(page.getByText('Deleted spare-dot.png.')).toBeVisible();
  await expect(files.getByText('spare-dot.png')).toHaveCount(0);

  // The kind filter.
  await page.getByRole('searchbox', { name: 'Find by name' }).fill('');
  await page.getByRole('button', { name: 'Fonts', exact: true }).click();
  await expect(files.getByText('in-a-course.png')).toHaveCount(0);
});
