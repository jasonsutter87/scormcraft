import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

async function blockTypes(id: string, slide = 1): Promise<string[]> {
  const c = await savedCourse(id);
  const s = c.course.scenes.flatMap((x: any) => x.slides)[slide];
  const out: string[] = [];
  const walk = (bs: any[]) => bs.forEach((b) => { out.push(b.type); if (b.children) walk(b.children); });
  walk(s.blocks);
  return out;
}

test('every insert tool adds its block, and undo takes it away', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  const before = await blockTypes(id);
  // A selected button or text has text tools, and the insert tools fold
  // into one Insert menu to make room.
  await page.getByRole('button', { name: /Add a hotspot/ }).click();
  await page.getByRole('button', { name: 'Add a shape' }).click();
  await page.getByRole('menuitem', { name: /Oval|Rectangle/ }).first().click();
  for (const item of ['Chart', 'Slider', 'Dial', 'Info marker', 'Embed']) {
    await page.getByRole('button', { name: /Add a chart, slider/ }).click();
    await page.getByRole('menuitem', { name: item, exact: true }).click();
  }
  await page.getByRole('button', { name: 'Add a button' }).click();
  await page.getByRole('button', { name: /^Insert text, shapes/ }).click();
  await page.getByRole('menuitem', { name: 'Text box' }).click();
  await waitSaved(page);
  const after = await blockTypes(id);
  for (const t of ['text', 'button', 'hotspot', 'shape', 'slider', 'dial', 'marker', 'embed', 'chart']) {
    expect(after.filter((x) => x === t).length, t).toBeGreaterThan(before.filter((x) => x === t).length);
  }
  await page.keyboard.press('Meta+z');
  await waitSaved(page);
  // Undo takes away the last one in: the text box.
  expect((await blockTypes(id)).filter((x) => x === 'text').length).toBe(after.filter((x) => x === 'text').length - 1);
});

test('with text selected, the insert tools fold into one Insert menu and the toolbar keeps to one row', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  const before = await blockTypes(id);
  await page.getByRole('button', { name: 'Add a text box' }).click();
  await expect(page.getByRole('button', { name: 'Add a text box' })).toBeHidden();
  // One row: every tool sits at the same height as the first.
  const rows = await page.evaluate(() => {
    const tools = [...document.querySelectorAll('.toolbar > *')].filter((e) => (e as HTMLElement).offsetHeight > 0);
    return new Set(tools.map((e) => Math.round(e.getBoundingClientRect().top + e.getBoundingClientRect().height / 2))).size;
  });
  expect(rows).toBe(1);
  await page.getByRole('button', { name: /^Insert text, shapes/ }).click();
  await page.getByRole('menuitem', { name: 'Hotspot' }).click();
  await waitSaved(page);
  const after = await blockTypes(id);
  expect(after.filter((x) => x === 'hotspot').length).toBeGreaterThan(before.filter((x) => x === 'hotspot').length);
});
