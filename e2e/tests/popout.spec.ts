import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('Notes pops out into its own window, stays in step with the editor, and docks again on close', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  const docked = page.getByRole('textbox', { name: 'Slide notes' });
  await expect(docked).toBeVisible();

  const [win] = await Promise.all([
    page.waitForEvent('popup'),
    page.getByRole('button', { name: 'Open Notes in a new window' }).click(),
  ]);
  const errors: string[] = [];
  win.on('pageerror', (e) => errors.push(e.message));
  const notes = win.getByRole('textbox', { name: 'Slide notes' });
  await expect(notes).toBeVisible();
  await expect(docked).toBeHidden();
  await expect(notes).toHaveValue(/Welcome to Spotting Phishing Emails/);

  // Typing in the window edits the course.
  await notes.fill('Said from the second screen.');
  await notes.blur();
  await waitSaved(page);
  expect((await savedCourse(id)).course.scenes[0].slides[0].notes).toBe('Said from the second screen.');

  // Changing slide in the editor changes the window.
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  await expect(notes).not.toHaveValue('Said from the second screen.');

  // Closing the window docks the pane again.
  await win.close();
  await expect(docked).toBeVisible();
  expect(errors).toEqual([]);
});

test('Format pops out and follows the selection', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  const [win] = await Promise.all([
    page.waitForEvent('popup'),
    page.getByRole('button', { name: 'Open Format in a new window' }).click(),
  ]);
  await expect(win.getByRole('complementary', { name: 'Format' })).toBeVisible();
  await expect(page.getByRole('complementary', { name: 'Format' })).toBeHidden();
  await page.locator('.canvas-overlay [aria-label="Title"], .canvas-overlay [title="Title"]').first().click();
  await expect(win.getByRole('spinbutton', { name: 'Size' })).toBeVisible();
  // Its close button closes the window and the pane stays closed.
  await win.getByRole('button', { name: 'Close the Format pane' }).click();
  await expect.poll(() => win.isClosed()).toBe(true);
  await expect(page.getByRole('complementary', { name: 'Format' })).toBeHidden();
});

test('Layers and Timeline pop out; picking an object in the window selects it in the editor', async ({ page }) => {
  await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Layers', exact: true }).first().click();
  const [layers] = await Promise.all([
    page.waitForEvent('popup'),
    page.getByRole('button', { name: 'Open Layers in a new window' }).click(),
  ]);
  const objects = layers.getByRole('list', { name: 'Objects, front first' });
  await expect(objects).toBeVisible();
  await objects.getByRole('button', { name: /^Title$/ }).click();
  // The editor shows the title selected: its text tools appear.
  await expect(page.getByRole('button', { name: /^Insert text, shapes/ })).toBeVisible();

  await page.getByRole('button', { name: 'Timeline', exact: true }).last().click();
  const [timeline] = await Promise.all([
    page.waitForEvent('popup'),
    page.getByRole('button', { name: 'Open Timeline in a new window' }).click(),
  ]);
  await expect(timeline.getByRole('region', { name: 'Timeline' })).toBeVisible();
  await expect(page.getByRole('region', { name: 'Timeline' })).toBeHidden();
  await timeline.close();
  await layers.close();
  await expect(page.getByRole('region', { name: 'Timeline' })).toBeVisible();
});
