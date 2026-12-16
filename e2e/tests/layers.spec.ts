import { test, expect, importCourse, openCourse, panelMenu, savedCourse, waitSaved } from './helpers';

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
  // A side to itself, so the whole list shows while dragging in it.
  await panelMenu(page, 'Layers', 'Move to the right');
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

test('⌘G groups the selected blocks and ⇧⌘G takes the group apart', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Layers', exact: true }).first().click();
  const top = page.getByRole('list', { name: 'Objects, front first' }).locator('li[data-depth="0"]');
  const shapes = top.filter({ hasText: /^Shape$/ });
  const count = (await savedCourse(id)).course.scenes[0].slides[0].blocks.filter((b: any) => b.type === 'shape').length;
  await expect(shapes).toHaveCount(count);
  await shapes.nth(0).locator('.layer-name').click();
  await shapes.nth(1).locator('.layer-name').click({ modifiers: ['Meta'] });
  await page.keyboard.press('Meta+g');
  await waitSaved(page);
  let blocks = (await savedCourse(id)).course.scenes[0].slides[0].blocks;
  const group = blocks.find((b: any) => b.type === 'group');
  expect(group?.children?.length).toBe(2);
  await expect(top.filter({ hasText: /^Group$/ })).toHaveCount(1);

  await page.keyboard.press('Meta+Shift+g');
  await waitSaved(page);
  blocks = (await savedCourse(id)).course.scenes[0].slides[0].blocks;
  expect(blocks.some((b: any) => b.type === 'group')).toBe(false);
  expect(blocks.filter((b: any) => b.type === 'shape').length).toBe(count);
});

test('blocks become a component, instances go on other slides, and one detaches into a group', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Layers', exact: true }).first().click();
  const top = page.getByRole('list', { name: 'Objects, front first' }).locator('li[data-depth="0"]');
  const shapes = top.filter({ hasText: /^Shape$/ });
  await shapes.nth(0).locator('.layer-name').click();
  await shapes.nth(1).locator('.layer-name').click({ modifiers: ['Meta'] });
  await page.getByRole('button', { name: 'Arrange' }).click();
  await page.getByRole('menuitem', { name: 'Make a component' }).click();
  await waitSaved(page);
  let c = (await savedCourse(id)).course;
  expect(c.components.length).toBe(1);
  expect(c.scenes[0].slides[0].blocks.filter((b: any) => b.type === 'component-instance').length).toBe(1);

  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  await page.getByRole('button', { name: 'Add one of the course\'s components' }).click();
  await page.getByRole('menuitem', { name: /^Component 1/ }).click();
  await waitSaved(page);
  c = (await savedCourse(id)).course;
  const placed = c.scenes[0].slides[2].blocks.find((b: any) => b.type === 'component-instance');
  expect(placed?.componentId).toBe(c.components[0].id);

  // It is selected after inserting: detach it.
  await page.getByRole('button', { name: 'Arrange' }).click();
  await page.getByRole('menuitem', { name: 'Detach from component' }).click();
  await waitSaved(page);
  c = (await savedCourse(id)).course;
  const group = c.scenes[0].slides[2].blocks.find((b: any) => b.id === placed.id);
  expect(group.type).toBe('group');
  expect(group.children.length).toBe(2);
});

test('editing a component changes every copy, as one undo step', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Layers', exact: true }).first().click();
  const top = page.getByRole('list', { name: 'Objects, front first' }).locator('li[data-depth="0"]');
  await top.filter({ hasText: /^Shape$/ }).first().locator('.layer-name').click();
  await page.getByRole('button', { name: 'Arrange' }).click();
  await page.getByRole('menuitem', { name: 'Make a component' }).click();
  await page.getByRole('button', { name: 'Add one of the course\'s components' }).click();
  await page.getByRole('menuitem', { name: 'Edit Component 1' }).click();

  await page.getByLabel('Component', { exact: true }).fill('Badge');
  await page.getByRole('button', { name: 'Add a text box' }).click();
  // What is edited here is never saved as a course of its own.
  await page.keyboard.press('Meta+s');
  await waitSaved(page);
  let c = (await savedCourse(id)).course;
  expect(c.components[0].name).toBe('Badge');
  expect(c.components[0].blocks.length).toBe(2);
  expect(c.scenes.length).toBeGreaterThan(0);
  expect(c.scenes[0].slides.length).toBeGreaterThan(1);

  await page.keyboard.press('Meta+z');
  await waitSaved(page);
  c = (await savedCourse(id)).course;
  expect(c.components[0].name).toBe('Component 1');
  expect(c.components[0].blocks.length).toBe(1);
});

test('one copy of a component has its own words, and the rest follow the component', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Add a text box' }).click();
  await page.getByRole('button', { name: 'Arrange' }).click();
  await page.getByRole('menuitem', { name: 'Make a component' }).click();
  await page.getByRole('button', { name: 'Add one of the course\'s components' }).click();
  await page.getByRole('menuitem', { name: /^Component 1/ }).click();
  const stage = page.locator('.canvas-stage');
  await expect(stage.getByText('New text')).toHaveCount(2);

  await page.getByRole('button', { name: 'Format', exact: true }).first().click();
  // The new copy is selected: give it words of its own.
  await page.getByRole('group', { name: 'text' }).getByRole('textbox', { name: 'Content (HTML)' }).fill('Only here');
  await expect(stage.getByText('Only here')).toHaveCount(1);
  await expect(stage.getByText('New text')).toHaveCount(1);
  await waitSaved(page);
  const copies = (await savedCourse(id)).course.scenes[0].slides[0].blocks.filter((b: any) => b.type === 'component-instance');
  expect(copies.map((c: any) => Object.keys(c.changes ?? {}).length)).toEqual([0, 1]);

  await page.getByRole('button', { name: 'Same as the component' }).click();
  await expect(stage.getByText('New text')).toHaveCount(2);
  await waitSaved(page);
  const after = (await savedCourse(id)).course.scenes[0].slides[0].blocks.filter((b: any) => b.type === 'component-instance');
  expect(after.every((c: any) => !c.changes)).toBe(true);
});

test('a slide and a component go into a new theme, and come back out of it', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Add a text box' }).click();
  await page.getByRole('button', { name: 'Arrange' }).click();
  await page.getByRole('menuitem', { name: 'Make a component' }).click();
  await waitSaved(page);

  await page.getByRole('button', { name: 'New slide from a layout or template' }).click();
  await page.getByRole('menuitem', { name: 'Save this slide to a theme…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Save to a theme' });
  await dialog.getByLabel('Theme name').fill('House style');
  await dialog.getByLabel('Name', { exact: true }).fill('Opening');
  await dialog.getByRole('button', { name: 'Save' }).click();
  await expect(dialog.getByRole('status')).toContainText('Saved to House style');
  await dialog.getByRole('button', { name: 'Close' }).last().click();

  // The course uses the new theme, so its slide is offered here.
  const before = (await savedCourse(id)).course.scenes[0].slides.length;
  await page.getByRole('button', { name: 'New slide from a layout or template' }).click();
  await page.getByRole('menuitem', { name: /^Opening,/ }).click();
  await waitSaved(page);
  const c = (await savedCourse(id)).course;
  expect(c.theme.pack.id).toBe('house-style');
  expect(c.scenes[0].slides.length).toBe(before + 1);
  expect(c.components.length).toBe(1);
  await expect(page.locator('.canvas-stage').getByText('New text')).toHaveCount(1);
});

test('a layer covers its slide, which can be used again once it closes', async ({ page }) => {
  const ids = [1, 2, 3, 4, 5, 6, 7].map((n) => `0000000${n}-0000-4000-8000-000000000000`);
  const button = (id: string, label: string, x: number) => ({ id, type: 'button', label: { en: label }, position: { x, y: 500 }, size: { width: 180, height: 48 } });
  const on = (id: string, targetId: string, type: string) => ({ id, event: { type: 'click', targetId }, actions: [{ type, layerId: ids[5] }] });
  const id = await importCourse({
    id: ids[0], metadata: { title: { en: 'Layers' } },
    scenes: [{ id: ids[1], name: 'S', slides: [{
      id: ids[2], name: 'One', type: 'content', blocks: [{ ...button(ids[3], 'Open it', 40), layerOrder: 9 }],
      layers: [{ id: ids[5], name: 'Over', preventBaseInteraction: true, blocks: [button(ids[4], 'Close it', 500), { id: '00000009-0000-4000-8000-000000000000', type: 'shape', shape: 'rectangle', position: { x: 0, y: 480 }, size: { width: 300, height: 100 }, fill: '#ffffff' }] }],
      triggers: [on(ids[6], ids[3], 'showLayer'), on('00000008-0000-4000-8000-000000000000', ids[4], 'hideLayer')],
    }] }],
  });
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'Preview', exact: true }).click();
  const player = page.locator('.scormcraft-player');
  for (let i = 0; i < 2; i++) {
    await player.getByRole('button', { name: 'Open it' }).click();
    // The layer's white box covers it, however high it is in the slide's stack.
    const over = await player.getByRole('button', { name: 'Open it' }).evaluate((b) => {
      const r = b.getBoundingClientRect();
      const layer = document.querySelector('.scormcraft-layer')!;
      const base = b.closest<HTMLElement>('.scormcraft-block')!.parentElement!;
      base.style.pointerEvents = 'auto';
      const hit = layer.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
      base.style.pointerEvents = 'none';
      return hit;
    });
    expect(over).toBe(true);
    await player.getByRole('button', { name: 'Close it' }).click();
    await expect(player.locator('.scormcraft-layer')).toHaveCount(0);
  }
});
