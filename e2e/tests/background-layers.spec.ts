import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('every setting of a background layer has room in the Format pane', async ({ page }) => {
  const id = await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  for (const kind of ['+ Pattern', '+ Gradient', '+ Picture', '+ Decoration', '+ Colour']) {
    await page.getByRole('button', { name: kind, exact: true }).click();
  }
  const layers = page.locator('.background-layers > li');
  await expect(layers).toHaveCount(5);
  // Nothing is squeezed, sticks out of its layer, or lies over its neighbour.
  const wrong = await layers.evaluateAll((items) => items.flatMap((li, n) => {
    const box = li.getBoundingClientRect();
    const fields = [...li.children].map((e) => ({ name: `${n}: ${e.textContent?.slice(0, 20)}`, r: e.getBoundingClientRect() }));
    const bad = fields.filter((f) => f.r.width < 80 || f.r.left < box.left || f.r.right > box.right + 0.5).map((f) => `${f.name} (${Math.round(f.r.width)}px)`);
    fields.forEach((a, i) => fields.slice(i + 1).forEach((b) => {
      if (a.r.left < b.r.right - 1 && b.r.left < a.r.right - 1 && a.r.top < b.r.bottom - 1 && b.r.top < a.r.bottom - 1) bad.push(`${a.name} over ${b.name}`);
    }));
    return bad;
  }));
  expect(wrong).toEqual([]);
  await layers.first().screenshot({ path: 'test-results/background-layer.png' });
  await page.locator('.background-layers').screenshot({ path: 'test-results/background-layers.png' });
  await layers.first().getByRole('spinbutton', { name: 'Scale' }).fill('2');
  await layers.first().getByRole('spinbutton', { name: 'Scale' }).blur();
  await waitSaved(page);
  const saved = (await savedCourse(id)).course.scenes[0].slides[2].backgroundStack.layers;
  expect(saved.map((l: any) => l.kind)).toEqual(['pattern', 'gradient', 'image', 'decoration', 'color']);
  expect(saved[0].scale).toBe(2);
});
