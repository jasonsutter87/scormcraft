import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('a new layer is added, holds a block, and is saved', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Layers', exact: true }).first().click();
  const pane = page.locator('aside, section').filter({ hasText: 'Base layer' }).first();
  await expect(pane).toBeVisible();
  await pane.getByRole('button', { name: /new layer|add a layer|\+/i }).first().click();
  await expect(pane.getByText(/Layer 1|New layer/)).toBeVisible();
  // While a layer is being edited, inserted blocks go on it.
  await page.getByRole('button', { name: 'Add a text box' }).click();
  await waitSaved(page);
  const c = await savedCourse(id);
  const slide = c.course.scenes[0].slides[0];
  expect(slide.layers?.length).toBe(1);
  expect(slide.layers[0].blocks.some((b: any) => b.type === 'text')).toBe(true);
});

test('the Objects list selects, restacks, hides and renames blocks', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Layers', exact: true }).first().click();
  const list = page.getByRole('list', { name: 'Objects, front first' });
  const top = list.locator('li[data-depth="0"]');
  expect(await top.count()).toBeGreaterThan(1);
  const ids = async () => (await savedCourse(id)).course.scenes[0].slides[0].blocks.map((b: any) => b.id);
  const before = await ids();
  const n = before.length;

  // Click selects: the row shows it.
  await top.first().locator('.layer-name').click();
  await expect(top.first()).toHaveClass(/active/);

  // ⌥↓ sends the front block back one.
  await top.first().locator('.layer-name').press('Alt+ArrowDown');
  await waitSaved(page);
  let after = await ids();
  expect(after[n - 2]).toBe(before[n - 1]);

  // Dragging the front row onto the back row sends that block to the back.
  await top.first().dragTo(top.last());
  await waitSaved(page);
  after = await ids();
  expect(after[0]).toBe(before[n - 2]);

  // The eye hides it; double-click renames it.
  await top.last().getByRole('button', { name: /^Show / }).click();
  await top.last().locator('.layer-name').dblclick();
  const name = top.last().getByRole('textbox');
  await expect(name).toBeFocused();
  await name.fill('Backdrop');
  await name.press('Enter');
  await waitSaved(page);
  const back = (await savedCourse(id)).course.scenes[0].slides[0].blocks[0];
  expect(back.visible).toBe(false);
  expect(back.name).toBe('Backdrop');
  await expect(top.last()).toContainText('Backdrop');
});
