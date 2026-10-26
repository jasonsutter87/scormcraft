import { test, expect, importCourse, openCourse, sample, savedCourse, waitSaved } from './helpers';

test.describe('timeline', () => {
  test('opens, lists the slide objects, plays, and selects a row', async ({ page }) => {
    await openCourse(page, 'workplace-safety');
    await page.getByRole('button', { name: 'Timeline', exact: true }).first().click();
    const timeline = page.locator('.timeline');
    await expect(timeline).toBeVisible();
    // A row per object on the slide.
    const rows = timeline.locator('.timeline-names > *:not(.timeline-ruler-spacer)');
    expect(await rows.count()).toBeGreaterThan(2);
    // Play runs the clock.
    await timeline.getByRole('button', { name: 'Play', exact: true }).first().click();
    await page.waitForTimeout(1200);
    await expect(timeline.getByText(/^[1-9]\.\ds \//)).toBeVisible();
  });

  test('the slide length is saved', async ({ page }) => {
    const id = await openCourse(page, 'workplace-safety');
    await page.getByRole('button', { name: 'Timeline', exact: true }).first().click();
    const length = page.locator('.timeline').getByRole('spinbutton').first();
    await length.fill('9');
    await length.press('Enter');
    await waitSaved(page);
    const c = await savedCourse(id);
    expect(c.course.scenes[0].slides[0].timeline?.duration ?? c.course.scenes[0].slides[0].duration).toBeTruthy();
  });

  test('a taller timeline still leaves the canvas usable', async ({ page }) => {
    await openCourse(page, 'workplace-safety');
    await page.getByRole('button', { name: 'Timeline', exact: true }).first().click();
    const handle = page.getByRole('separator', { name: /timeline/i });
    const box = (await handle.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width / 2, 40, { steps: 8 });
    await page.mouse.up();
    const canvas = (await page.getByRole('main', { name: 'Slide canvas' }).boundingBox())!;
    expect(canvas.height).toBeGreaterThan(180);
  });

  test('with many objects, names and tracks scroll together', async ({ page }) => {
    const course = sample('workplace-safety');
    const slide = course.scenes[0].slides[0];
    for (let i = 0; i < 40; i++) {
      slide.blocks.push({ id: `shape-00000000-0000-4000-8000-${String(i).padStart(12, '0')}`, type: 'shape', shape: 'rectangle',
        position: { x: 10 + i * 4, y: 10 }, size: { width: 20, height: 20 }, fill: '#cccccc' });
    }
    const id = await importCourse(course);
    await page.goto(`/courses/${id}`);
    await page.getByRole('button', { name: 'Timeline', exact: true }).first().click();
    const timeline = page.locator('.timeline');
    const names = timeline.locator('.timeline-name');
    const tracks = timeline.locator('.timeline-track');
    expect(await tracks.count()).toBe(await names.count());
    // The last row, scrolled to: its bar is beside its name, not clipped away.
    await names.last().scrollIntoViewIfNeeded();
    const n = (await names.last().boundingBox())!;
    const t = (await tracks.last().boundingBox())!;
    expect(Math.abs(n.y + n.height / 2 - (t.y + t.height / 2))).toBeLessThan(4);
    await expect(tracks.last().locator('.timeline-span')).toBeInViewport();
  });

  test('what a theme drew folds into one row, which opens', async ({ page }) => {
    const id = await importCourse(sample('hiking-safety'));
    await page.goto(`/courses/${id}`);
    await page.getByRole('button', { name: 'Timeline', exact: true }).first().click();
    const timeline = page.locator('.timeline');
    const fold = timeline.getByRole('button', { name: /Theme decoration \(\d+\)$/ });
    await expect(fold).toHaveAttribute('aria-expanded', 'false');
    const folded = await timeline.locator('.timeline-name').count();
    await fold.click();
    await expect(fold).toHaveAttribute('aria-expanded', 'true');
    const n = Number((await fold.textContent())!.match(/\((\d+)\)/)![1]);
    expect(n).toBeGreaterThan(0);
    await expect(timeline.locator('.timeline-name')).toHaveCount(folded + n);
    // Names and tracks still pair up.
    expect(await timeline.locator('.timeline-track').count()).toBe(folded + n);
  });
});
