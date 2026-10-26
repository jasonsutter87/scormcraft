import { test, expect, importCourse, openCourse, sample, savedCourse, waitSaved } from './helpers';

test('Change design lays the slide out again and keeps its words', async ({ page }) => {
  const id = await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  const words = (s: any) => JSON.stringify(s).match(/"en":"[^"]+"/g)?.sort();
  const before = words((await savedCourse(id)).course.scenes[0].slides[2]);
  await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
  await page.getByRole('button', { name: 'Designs' }).click();
  await page.getByRole('button', { name: 'Bento' }).click();
  await waitSaved(page);
  const slide = (await savedCourse(id)).course.scenes[0].slides[2];
  expect(slide.blocks[0].name).toBe('Design: bento');
  expect(words(slide)).toEqual(before);
});

test('applying a theme pack restyles the course', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
  const card = page.locator('.pack-card').filter({ hasText: 'Field Manual' });
  await card.getByRole('button', { name: /Apply/ }).click();
  await waitSaved(page);
  const c = (await savedCourse(id)).course;
  expect(c.theme.pack?.id).toBe('field-manual');
  expect(c.theme.player?.preset).toBe('classic');
});

test("a pack's colourway recolours the course", async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
  const card = page.locator('.pack-card').filter({ hasText: 'Field Manual' });
  await card.getByRole('button', { name: /Apply/ }).click();
  await waitSaved(page);
  const before = (await savedCourse(id)).course.theme.colors.accent;
  const ways = card.getByRole('button', { name: /^Colourway / });
  expect(await ways.count()).toBeGreaterThan(1);
  // Pick one that isn't the one in use.
  const n = await ways.count();
  for (let i = 0; i < n; i++) {
    if ((await ways.nth(i).getAttribute('aria-pressed')) !== 'true') {
      await ways.nth(i).click();
      break;
    }
  }
  await waitSaved(page);
  expect((await savedCourse(id)).course.theme.colors.accent).not.toBe(before);
});

test('a pack with layouts lays out every slide again, keeps every word, and switching back restores it', async ({ page }) => {
  const id = await importCourse(sample('hiking-safety'));
  await page.goto(`/courses/${id}`);
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeVisible();
  const slides = async () => (await savedCourse(id)).course.scenes.flatMap((s: any) => s.slides);
  // What the course says, by block id; numbers and ticks are the layout's own.
  const words = (s: any) => {
    const out: Record<string, string> = {};
    const walk = (bs: any[]) => bs.forEach((b) => {
      if (b.type === 'text' && !/ (number|check)$/.test(b.name ?? '')) out[b.id] = b.content.en;
      walk(b.children ?? []);
    });
    walk(s.blocks);
    return out;
  };
  // The layout: every block's name and type, in order.
  const layout = (s: any) => {
    const out: string[] = [];
    const walk = (bs: any[]) => bs.forEach((b) => { out.push(`${b.type}:${b.name ?? ''}`); walk(b.children ?? []); });
    walk(s.blocks);
    return out.join('|');
  };
  const trail = await slides();
  const apply = async (name: string) => {
    const card = page.locator('.pack-card').filter({ hasText: name });
    // The button toggles the pane: open it only if it isn't open.
    if (!(await card.isVisible())) await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
    await card.getByRole('button', { name: /Apply/ }).click();
    await waitSaved(page);
  };

  await apply('Soft Modern');
  const soft = await slides();
  expect((await savedCourse(id)).course.theme.pack.id).toBe('soft-modern');
  for (let i = 0; i < trail.length; i++) {
    expect(words(soft[i]), trail[i].name).toEqual(words(trail[i]));
    expect(soft[i].blocks.find((b: any) => b.name?.startsWith('Layout: '))?.name).toBe(trail[i].blocks.find((b: any) => b.name?.startsWith('Layout: '))?.name);
    expect(layout(soft[i]), `${trail[i].name} keeps its Trail Guide layout`).not.toBe(layout(trail[i]));
  }

  await apply('Trail Guide');
  const back = await slides();
  for (let i = 0; i < trail.length; i++) {
    expect(words(back[i]), trail[i].name).toEqual(words(trail[i]));
    expect(layout(back[i]), trail[i].name).toBe(layout(trail[i]));
  }
});

test('a shape the author adds to a themed slide stays when the theme changes', async ({ page }) => {
  const id = await importCourse(sample('hiking-safety'));
  await page.goto(`/courses/${id}`);
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeVisible();
  const first = async () => (await savedCourse(id)).course.scenes[0].slides[0];
  const shapes = (s: any) => {
    const out: string[] = [];
    const walk = (bs: any[]) => bs.forEach((b) => { if (b.type === 'shape') out.push(b.id); walk(b.children ?? []); });
    walk(s.blocks);
    return out;
  };
  const apply = async (name: string) => {
    const card = page.locator('.pack-card').filter({ hasText: name });
    if (!(await card.isVisible())) await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
    await card.getByRole('button', { name: /Apply/ }).click();
    await waitSaved(page);
  };
  // Lay the course out once, so what the theme draws is marked as its own.
  await apply('Soft Modern');
  const themes = shapes(await first());
  // Slide 1 is the one being edited.
  await page.getByRole('button', { name: 'Add a shape' }).click();
  await page.getByRole('menuitem', { name: /Oval|Rectangle/ }).first().click();
  await waitSaved(page);
  const mine = shapes(await first()).filter((x) => !themes.includes(x));
  expect(mine).toHaveLength(1);

  for (const name of ['Trail Guide', 'Soft Modern']) {
    await apply(name);
    const now = shapes(await first());
    expect(now.filter((x) => x === mine[0]), `${name}: the author's shape`).toHaveLength(1);
    expect(now.filter((x) => themes.includes(x)), `${name}: Soft Modern's first drawing`).toHaveLength(0);
  }
});
