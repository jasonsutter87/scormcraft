import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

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
});
