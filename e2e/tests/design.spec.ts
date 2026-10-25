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
