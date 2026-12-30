import { test, expect, freshCourse, fixture } from './helpers';
import { readFileSync } from 'fs';

const ART = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 1000"><rect width="1600" height="1000" rx="60" fill="#8a3b12"/></svg>');

test('a picture becomes a skin: hot zones are dragged, resized, keyed and tried, and the skin goes into a file and back', async ({ page }) => {
  const id = await freshCourse('phishing-awareness');
  const open = async (course: string) => {
    await page.goto(`/courses/${course}`);
    await page.getByRole('button', { name: 'File', exact: true }).click();
    const file = page.getByRole('dialog', { name: 'File' });
    await file.getByRole('button', { name: 'Player', exact: true }).click();
    return file.locator('.backstage-card').filter({ has: page.getByRole('heading', { name: 'Skin', exact: true }) });
  };
  const card = await open(id);
  // Not a picture with a size: it says so, and there is no skin.
  await card.locator('input[type=file]').first().setInputFiles({ name: 'odd.svg', mimeType: 'image/svg+xml', buffer: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg"/>') });
  await expect(card.getByRole('alert')).toContainText('how large');
  await card.locator('input[type=file]').first().setInputFiles({ name: 'Radio.svg', mimeType: 'image/svg+xml', buffer: ART });

  const editor = page.getByRole('dialog', { name: 'Edit the skin' });
  await expect(editor).toBeVisible();
  const zone = (name: string) => editor.getByRole('button', { name: `Hot zone: ${name}`, exact: true });
  const number = (name: string) => editor.locator('.skin-place').getByLabel(name, { exact: true });
  await expect(zone('Next')).toBeVisible();

  // Drag it: it follows the pointer, also off the artwork, and stays on it.
  const middle = async (l: any) => { const b = (await l.boundingBox())!; return { x: b.x + b.width / 2, y: b.y + b.height / 2 }; };
  const drag = async (l: any, dx: number, dy: number) => {
    const at = await middle(l);
    await page.mouse.move(at.x, at.y);
    await page.mouse.down();
    await page.mouse.move(at.x + dx / 2, at.y + dy / 2);
    await page.mouse.move(at.x + dx, at.y + dy);
    await page.mouse.up();
  };
  const scale = (await editor.locator('.skin-stage').boundingBox())!.width / 1600;
  await drag(zone('Next'), 100 * scale, -40 * scale);
  // The pointer moves in whole px of the screen, about 2 of the artwork's.
  const near = async (name: string, to: number) =>
    expect.poll(async () => Math.abs(Number(await number(name).inputValue()) - to)).toBeLessThanOrEqual(5);
  await near('Left', 1124);
  await near('Top', 800);
  const from = await middle(zone('Next'));
  await drag(zone('Next'), 1435 - from.x, 895 - from.y);
  await expect(number('Left')).toHaveValue('1408');
  await expect(number('Top')).toHaveValue('900');
  // One drag is one step back.
  await drag(editor.locator('.skin-handle[data-at="Nw"]'), -100 * scale, -100 * scale);
  await near('Width', 292);

  // Keys move it and are typed in.
  await zone('Next').focus();
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('Shift+ArrowUp');
  await number('Left').fill('1200');
  await number('Top').fill('820');
  await number('Width').fill('200');
  await number('Height').fill('120');
  await expect(number('Left')).toHaveValue('1200');
  // What can't be is refused, and said.
  await number('Left').fill('1590');
  await expect(editor.getByRole('alert')).toContainText('lie on the artwork');
  await number('Left').fill('1200');
  await expect(editor.getByRole('alert')).toHaveCount(0);
  await editor.getByPlaceholder('Click here, then press a key').press('F2');
  await expect(editor.locator('.skin-key kbd')).toHaveText('F2');
  await editor.getByPlaceholder('Click here, then press a key').press('F2');
  await expect(editor.locator('.skin-key kbd')).toHaveCount(1);

  // A display, and shades for the screen.
  await editor.getByRole('button', { name: 'Add a display' }).click();
  await expect(editor.getByRole('button', { name: 'Display: Slide counter' })).toBeVisible();
  await number('Top').fill('900');
  await editor.getByRole('combobox', { name: 'Part', exact: true }).selectOption({ label: 'Screen' });
  await editor.getByRole('combobox', { name: 'Shades' }).selectOption({ label: 'Handheld green' });
  await number('Left').fill('100');
  await number('Top').fill('20');
  await number('Width').fill('1400');
  await number('Height').fill('780');
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });

  // A course needs a way on.
  await editor.getByRole('combobox', { name: 'Part', exact: true }).selectOption({ label: 'Hot zone: Next' });
  await editor.getByRole('button', { name: 'Delete this hot zone' }).click();
  await expect(editor.getByRole('alert')).toContainText('next');
  await expect(zone('Next')).toBeVisible();

  await editor.getByRole('button', { name: 'Try it' }).click();
  await expect(editor.locator('.scormcraft-skin')).toBeVisible();
  const counter = editor.locator('.scormcraft-skin-display');
  await expect(counter).toHaveText('1 / 12');
  // One player at a time, or narration would be heard twice.
  await expect(page.locator('.scormcraft-viewport')).toHaveCount(1);
  await expect(editor.getByRole('alert')).toHaveCount(0);
  await editor.getByRole('button', { name: 'Next slide' }).click();
  await expect(counter).toHaveText('2 / 12');
  if (process.env.SHOT) await page.waitForTimeout(4000);
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT.replace('.png', '-try.png') });
  await editor.getByRole('button', { name: 'Close' }).first().click();
  await expect(editor).toHaveCount(0);

  // Into a file, and into another course.
  const [download] = await Promise.all([page.waitForEvent('download'), card.getByRole('button', { name: 'Save as a file…' }).click()]);
  expect(download.suggestedFilename()).toBe('radio.scormcraftplayerskin');
  const file = readFileSync(await download.path());
  await page.keyboard.press('Escape');
  const other = await freshCourse('phishing-awareness');
  const card2 = await open(other);
  await card2.locator('input[type=file]').last().setInputFiles({ name: 'x.scormcraftplayerskin', mimeType: 'application/zip', buffer: Buffer.from('no') });
  await expect(card2.getByRole('alert')).toContainText("Couldn't open the skin");
  await card2.locator('input[type=file]').last().setInputFiles({ name: 'radio.scormcraftplayerskin', mimeType: 'application/zip', buffer: file });
  await expect(card2.getByText('Radio', { exact: true })).toBeVisible();
  await expect(card2.getByRole('alert')).toHaveCount(0);
  const f = fixture();
  await expect.poll(async () => {
    const r = await page.request.get(`/api/v1/tenants/${f.tenant}/courses/${other}`);
    const skin = (await r.json()).course.theme.player?.skin;
    return skin && [skin.zones.find((z: any) => z.action === 'next').keys, skin.filter.shades.length, skin.displays.length];
  }, { timeout: 20_000 }).toEqual([['F2'], 4, 1]);
  await card2.getByRole('button', { name: 'Remove the skin' }).click();
  await expect(card2.getByRole('button', { name: 'Edit the skin…' })).toHaveCount(0);
});

test('the built-in handheld skin works the player with its pad, A, B and Start', async ({ page }) => {
  await page.goto(`/courses/${await freshCourse('phishing-awareness')}`);
  await page.getByRole('button', { name: 'File', exact: true }).click();
  await page.getByRole('dialog', { name: 'File' }).getByRole('button', { name: 'Player', exact: true }).click();
  const pocket = page.getByRole('group', { name: 'Skins that come with SCORMCraft' }).getByRole('button', { name: 'Pocket' });
  expect(await pocket.locator('img').evaluate((i: HTMLImageElement) => i.decode().then(() => i.naturalWidth))).toBeGreaterThan(0);
  await pocket.click();
  await page.getByRole('button', { name: 'Edit the skin…' }).click();
  const editor = page.getByRole('dialog', { name: 'Edit the skin' });
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT.replace('.png', '-pocket-edit.png') });
  await editor.getByRole('button', { name: 'Try it' }).click();
  const at = (n: number) => editor.getByRole('img', { name: `Slide ${n} of 12` });
  await expect(at(1)).toBeVisible();
  const zones = editor.locator('.scormcraft-skin-zone');
  await expect(zones).toHaveCount(5);
  await zones.nth(1).click();
  await expect(at(2)).toBeVisible();
  if (process.env.SHOT) { await page.waitForTimeout(4000); await page.screenshot({ path: process.env.SHOT.replace('.png', '-pocket.png') }); }
  await zones.nth(3).click();
  await expect(at(1)).toBeVisible();
  // No question here for A to submit.
  await expect(zones.nth(4)).toBeDisabled();
  await zones.nth(2).click();
  await expect(page.getByRole('dialog', { name: 'Menu' })).toBeVisible();
});
