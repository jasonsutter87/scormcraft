import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('the Format pane edits the selected text and the change is saved', async ({ page }) => {
  const id = await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  // Select the slide's title on the canvas.
  await page.locator('.canvas-overlay [aria-label="Title"], .canvas-overlay [title="Title"]').first().click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  const size = page.getByRole('spinbutton', { name: 'Size' });
  await expect(size).toBeVisible();
  await size.fill('50');
  await size.press('Enter');
  await waitSaved(page);
  const json = JSON.stringify((await savedCourse(id)).course.scenes[0].slides[2]);
  expect(json).toContain('"fontSize":50');
});

test("a theme's text style applies to the selected text", async ({ page }) => {
  const id = await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
  await page.locator('.pack-card').filter({ hasText: 'Field Manual' }).getByRole('button', { name: /Apply/ }).click();
  await waitSaved(page);
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  await page.locator('.canvas-overlay [aria-label="Title"], .canvas-overlay [title="Title"]').first().click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  const picker = page.getByRole('combobox', { name: 'Theme style' });
  const options = await picker.locator('option').allTextContents();
  expect(options.length).toBeGreaterThan(1);
  await picker.selectOption({ index: 1 });
  await waitSaved(page);
  const c = (await savedCourse(id)).course;
  const title = c.scenes[0].slides[2].blocks.flatMap(function all(b: any): any[] { return [b, ...(b.children ?? []).flatMap(all)]; }).find((b: any) => b.name === 'Title');
  expect(title.style.preset).toBe(c.theme.textStyles[0].id);
});

test('an info marker and an embed are filled in from the Format pane', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  await page.getByRole('button', { name: /Add a chart, slider/ }).click();
  await page.getByRole('menuitem', { name: 'Info marker' }).click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  await page.getByRole('textbox', { name: 'Title' }).last().fill('Why it matters');
  await page.getByRole('textbox', { name: 'Pop-up text (HTML)' }).fill('<p>Customers remember tone.</p>');
  await page.getByRole('button', { name: /Add a chart, slider/ }).click();
  await page.getByRole('menuitem', { name: 'Embed' }).click();
  await page.getByRole('textbox', { name: 'Embed code (HTML)' }).fill('<p>Embedded</p>');
  await page.getByRole('textbox', { name: 'Embed code (HTML)' }).blur();
  await waitSaved(page);
  const blocks = (await savedCourse(id)).course.scenes[0].slides[1].blocks;
  const marker = blocks.find((b: any) => b.type === 'marker');
  expect(JSON.stringify(marker)).toContain('Why it matters');
  expect(JSON.stringify(marker)).toContain('Customers remember tone.');
  expect(JSON.stringify(blocks.find((b: any) => b.type === 'embed'))).toContain('Embedded');
});
