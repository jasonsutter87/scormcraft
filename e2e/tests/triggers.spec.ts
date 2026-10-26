import { test, expect, importCourse, openCourse, sample, savedCourse, waitSaved } from './helpers';

test('a trigger added in the Triggers pane is saved as a sentence', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  await page.getByRole('button', { name: 'Add a button' }).click();
  await page.getByRole('button', { name: /Triggers: make the slide react/ }).click();
  await page.getByRole('button', { name: /New trigger/ }).click();
  const dialog = page.getByRole('dialog', { name: 'New trigger' });
  await expect(dialog.getByText('Go to the next slide — when the user clicks')).toBeVisible();
  await dialog.getByRole('button', { name: 'OK' }).click();
  await waitSaved(page);
  const slide = (await savedCourse(id)).course.scenes[0].slides[1];
  expect(slide.triggers.length).toBeGreaterThan(0);
  // The pane reads it back as a sentence.
  await expect(page.locator('.triggers-pane, aside').filter({ hasText: /When|when/ }).first()).toBeVisible();
});

test('a button disabled at the start and set back to normal when the timeline ends can be clicked', async ({ page }) => {
  // Storyline's "disabled until the narration ends" pattern. A state's look
  // used to stick after the state changed back: the button stayed greyed out
  // and let no click through.
  const course = sample('customer-service');
  course.navigation = { ...course.navigation, mode: 'free' };
  const slide = course.scenes[0].slides[0];
  slide.timeline = { ...(slide.timeline ?? {}), duration: 1000, entries: [] };
  const button = 'button-00000000-0000-4000-8000-0000000000b1';
  slide.blocks.push({ id: button, type: 'button', name: 'Go on', position: { x: 600, y: 420 }, size: { width: 200, height: 56 },
    label: { en: 'Go on' }, fill: '#000033' });
  slide.triggers = [
    { id: 'trigger-00000000-0000-4000-8000-0000000000d1', event: { type: 'slideStart' }, conditions: [], actions: [{ type: 'setState', targetId: button, state: 'disabled' }], once: false, enabled: true },
    { id: 'trigger-00000000-0000-4000-8000-0000000000d2', event: { type: 'timelineEnd' }, conditions: [], actions: [{ type: 'setState', targetId: button, state: 'normal' }], once: false, enabled: true },
    { id: 'trigger-00000000-0000-4000-8000-0000000000d3', event: { type: 'click', targetId: button }, conditions: [], actions: [{ type: 'nextSlide' }], once: false, enabled: true },
  ];
  const id = await importCourse(course);
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'Present' }).click();
  const show = page.getByRole('dialog', { name: 'Slide show' });
  const block = show.locator(`[data-id="${button}"]`);
  await expect(block).toHaveClass(/state-disabled/);
  await expect(block).toHaveClass(/state-normal/, { timeout: 8000 });
  await expect(block).toHaveCSS('pointer-events', 'auto');
  await expect(block).not.toHaveCSS('filter', /grayscale/);
  await show.getByRole('button', { name: 'Go on' }).click();
  await expect(show.getByText(/^2 \/ \d+$/)).toBeVisible();
});
