import { test, expect, importCourse, sample } from './helpers';
import type { Locator, Page } from '@playwright/test';

/** A 360° picture: green ahead, red behind. */
async function picture(page: Page) {
  await page.setContent('<body style="margin:0"><div style="width:1000px;height:500px;background:linear-gradient(90deg,#f00 25%,#0f0 25% 75%,#f00 75%)"></div></body>');
  return page.screenshot({ clip: { x: 0, y: 0, width: 1000, height: 500 } });
}

const middle = (canvas: Locator) => canvas.evaluate((c: HTMLCanvasElement) => {
  const d = c.getContext('2d')!.getImageData(c.width >> 1, c.height >> 1, 1, 1).data;
  return d[0] > 200 && d[1] < 60 ? 'red' : d[1] > 200 && d[0] < 60 ? 'green' : `${d}`;
});

test('a 360° picture is looked around in, by pointer and keys, and its places turn with it', async ({ page, crashes }) => {
  const c = sample('customer-service');
  const [first, second] = c.scenes[0].slides;
  first.blocks = [];
  first.triggers = [];
  delete first.timeline;
  c.scenes = [{ ...c.scenes[0], slides: [first, second] }];
  const buffer = await picture(page);
  await page.goto(`/courses/${await importCourse(c)}`);
  await page.locator('input[type=file][accept="image/*"]').first().setInputFiles({ name: 'hall.png', mimeType: 'image/png', buffer });
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  await page.getByRole('checkbox', { name: /^A 360° picture/ }).check();
  await page.getByRole('button', { name: 'Set the view and places…' }).click();
  const dialog = page.getByRole('dialog', { name: '360° view' });
  const stage = dialog.locator('canvas');
  await expect(stage).toBeVisible();
  await expect.poll(() => middle(stage)).toBe('green');
  await dialog.getByRole('button', { name: 'Add a hotspot here' }).click();
  await expect(dialog.getByRole('button', { name: 'Look at Place 1' })).toBeVisible();
  // Round to the back, and start there.
  for (let i = 0; i < 12; i++) await dialog.getByRole('button', { name: 'Look right' }).click();
  await expect.poll(() => middle(stage)).toBe('red');
  await dialog.getByRole('button', { name: 'Look at Place 1' }).click();
  await expect.poll(() => middle(stage)).toBe('green');
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
  await dialog.getByRole('button', { name: 'Done' }).click();

  await page.getByRole('button', { name: /^Preview/ }).first().click();
  const player = page.locator('.scormcraft-player');
  const view = player.locator('.scormcraft-panorama canvas');
  await expect(view).toBeVisible();
  await expect.poll(() => middle(view)).toBe('green');
  const place = player.getByRole('button', { name: 'Place 1' });
  const block = player.locator('.scormcraft-block-hotspot');
  const was = (await block.boundingBox())!;
  const box = (await view.boundingBox())!;
  await page.mouse.move(box.x + box.width * 0.7, box.y + 40);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.6, box.y + 40, { steps: 5 });
  await page.mouse.up();
  await expect.poll(async () => (await block.boundingBox())!.x).toBeLessThan(was.x - box.width * 0.05);
  // The arrows turn it, and leave the slide alone.
  await player.getByRole('button', { name: 'Look right' }).focus();
  for (let i = 0; i < 12; i++) await page.keyboard.press('ArrowRight');
  await expect.poll(() => middle(view)).toBe('red');
  await expect(block).toHaveCSS('opacity', '0');
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT.replace('.png', '-back.png') });
  // Tab to a place behind turns to it.
  await place.focus();
  await expect.poll(() => middle(view)).toBe('green');
  await expect(block).toHaveCSS('opacity', '1');
});
