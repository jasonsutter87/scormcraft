import { test, expect, openCourse, waitSaved, savedCourse } from './helpers';

const allSlides = (c: any) => c.course.scenes.flatMap((s: any) => s.slides);

test('a chart: its numbers are typed or pasted, and learners get them as a picture and a table', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  const chart = async () => allSlides(await savedCourse(id)).flatMap((s: any) => s.blocks ?? []).find((b: any) => b.type === 'chart');
  await page.getByRole('button', { name: /Add a chart, slider/ }).click();
  await page.getByRole('menuitem', { name: 'Chart', exact: true }).click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  const pane = page.locator('.studio-section', { has: page.getByRole('heading', { name: 'Chart', exact: true }) });

  await pane.getByRole('textbox', { name: 'Title' }).fill('Calls answered');
  await pane.getByRole('textbox', { name: 'Label of row 1' }).fill('Monday');
  const first = pane.getByRole('textbox', { name: 'Row 1, series 1' });
  // Key by key: what is typed on the way to a number stays.
  await first.fill('');
  await first.pressSequentially('12.5');
  await expect(first).toHaveValue('12.5');
  await pane.getByRole('button', { name: '+ Row' }).click();
  await pane.getByRole('button', { name: '+ Series' }).click();
  await pane.getByRole('textbox', { name: 'Row 5, series 2' }).fill('30');
  await waitSaved(page);
  let c = await chart();
  expect(c.rows[0]).toMatchObject({ label: { en: 'Monday' }, values: [12.5, 0] });
  expect(c.rows[4].values).toEqual([0, 30]);

  await pane.getByText('Paste from a spreadsheet').click();
  const paste = pane.getByRole('textbox', { name: 'Cells from a spreadsheet' });
  await paste.fill('no numbers here');
  await expect(pane.getByRole('status')).toContainText('No numbers were found');
  await paste.fill('Team\t2025\t2026\nNorth\t1,200\t1,450\nSouth\t900\t');
  await expect(pane.getByRole('status')).toHaveCount(0);
  await waitSaved(page);
  c = await chart();
  expect(c.series.map((s: any) => s.label.en)).toEqual(['2025', '2026']);
  expect(c.rows.map((r: any) => r.values)).toEqual([[1200, 1450], [900, null]]);
  if (process.env.E2E_SHOTS) await page.screenshot({ path: `${process.env.E2E_SHOTS}/Chart editor.png` });

  // Undo gives back the typed numbers, in the cells too.
  await page.getByRole('button', { name: /^Undo/ }).click();
  await expect(first).toHaveValue('12.5');
  await page.getByRole('button', { name: /^Redo/ }).click();
  await expect(first).toHaveValue('1200');

  for (const kind of ['Bars', 'Lines', 'Pie', 'Columns']) {
    await pane.getByRole('combobox', { name: 'Type' }).selectOption({ label: kind });
    await expect(page.locator('.scormcraft-block-chart svg').first()).toBeVisible();
    if (process.env.E2E_SHOTS) await page.screenshot({ path: `${process.env.E2E_SHOTS}/Chart ${kind}.png`, clip: { x: 220, y: 180, width: 880, height: 520 } });
  }
  await page.getByRole('button', { name: 'Preview', exact: true }).click();
  const table = page.locator('.scormcraft-player').getByRole('table', { name: 'Calls answered' });
  await expect(table.getByRole('columnheader')).toHaveText(['2025', '2026']);
  await expect(table.getByRole('row', { name: /North/ })).toContainText('1,450');
  if (process.env.E2E_SHOTS) await page.screenshot({ path: `${process.env.E2E_SHOTS}/Chart.png` });
});
