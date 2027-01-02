import { BASE } from '../playwright.config';
import { test, expect, fixture, importCourse, patiently, sample, uploadAsset } from './helpers';
import { request, type Locator, type Page } from '@playwright/test';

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

/** A second of that picture as a video. */
async function video(page: Page) {
  await page.setContent('<canvas width="640" height="320"></canvas>');
  return Buffer.from(await page.evaluate(async () => {
    const canvas = document.querySelector('canvas')!;
    const to = canvas.getContext('2d')!;
    const recorder = new MediaRecorder(canvas.captureStream(25), { mimeType: 'video/webm;codecs=vp8' });
    const parts: Blob[] = [];
    recorder.ondataavailable = (e) => parts.push(e.data);
    const done = new Promise((stopped) => (recorder.onstop = stopped));
    recorder.start();
    for (let i = 0; i < 25; i++) {
      to.fillStyle = '#f00';
      to.fillRect(0, 0, 640, 320);
      to.fillStyle = '#0f0';
      to.fillRect(160, 0, 320, 320);
      await new Promise((next) => setTimeout(next, 40));
    }
    recorder.stop();
    await done;
    return [...new Uint8Array(await new Blob(parts).arrayBuffer())];
  }));
}

/** A course of one slide with `block` on it, shared by link. Returns the link. */
async function shared(block: object) {
  const c = sample('customer-service');
  const [slide] = c.scenes[0].slides;
  slide.blocks = [{ id: 'b0000000-0000-4000-8000-000000000360', position: { x: 0, y: 0 }, size: { width: 1280, height: 720 }, panorama: {}, ...block }];
  slide.triggers = [];
  delete slide.timeline;
  c.scenes = [{ ...c.scenes[0], slides: [slide] }];
  const id = await importCourse(c);
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}`, 'x-scormcraft-csrf': '1' } });
  const r = await patiently(() => api.put(`/api/v1/tenants/${f.tenant}/courses/${id}/publication`, { data: {} }));
  expect(r.status()).toBe(200);
  const { path } = (await r.json()).publication;
  await api.dispose();
  return path as string;
}

// The page of a shared course is in a sandbox, with an origin of its own.
for (const kind of ['picture', 'video'] as const) {
  test(`a 360° ${kind} is looked around in when the course is opened from the server`, async ({ page, crashes }) => {
    const asset = kind === 'picture' ? await uploadAsset('hall.png', 'image/png', await picture(page)) : await uploadAsset('hall.webm', 'video/webm', await video(page));
    await page.goto(await shared(kind === 'picture' ? { type: 'image', src: asset.path, alt: { en: 'The hall' } } : { type: 'video', src: asset.path }));
    expect(await page.evaluate(() => self.origin)).toBe('null');
    const view = page.locator('.scormcraft-panorama canvas');
    await expect(view).toBeVisible();
    await expect.poll(() => middle(view)).toBe('green');
    for (let i = 0; i < 12; i++) await page.getByRole('button', { name: 'Look right' }).click();
    await expect.poll(() => middle(view)).toBe('red');
  });
}

test('a 360° picture from a site that lets no page read it is still shown, flat', async ({ page, crashes }) => {
  const body = await picture(page);
  await page.route('https://pictures.test/hall.png', (route) => route.fulfill({ contentType: 'image/png', body }));
  await page.goto(await shared({ type: 'image', src: 'https://pictures.test/hall.png', alt: { en: 'The hall' } }));
  const flat = page.getByRole('img', { name: 'The hall' });
  await expect(flat).toBeVisible();
  await expect.poll(() => flat.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(1000);
  await expect(page.locator('.scormcraft-panorama canvas')).toBeHidden();
});

// An LMS that plays the course in a sandbox and doesn't answer with CORS: asked with it, the
// browser refuses the picture. It is asked for again without, and shown flat.
test('a 360° picture from a server that answers without CORS is still shown, flat', async ({ page, crashes }) => {
  const asset = await uploadAsset('hall.png', 'image/png', await picture(page));
  const name = asset.path.split('/').pop();
  // Playwright adds CORS to what it answers itself, so the refusal is made as the browser makes
  // it: a request asked with CORS fails, and one without gets the picture.
  const asked: string[] = [];
  await page.route(`**/${name}`, (route) => {
    // A request asked with CORS carries the page's origin.
    const cors = route.request().headers()['origin'] !== undefined;
    asked.push(cors ? 'cors' : 'no-cors');
    return cors ? route.abort('accessdenied') : route.continue();
  });
  await page.goto(await shared({ type: 'image', src: asset.path, alt: { en: 'The hall' } }));
  expect(await page.evaluate(() => self.origin)).toBe('null');
  const flat = page.getByRole('img', { name: 'The hall' });
  await expect(flat).toBeVisible();
  await expect.poll(() => flat.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(1000);
  await expect(flat).not.toHaveAttribute('crossorigin');
  expect(asked).toEqual(['cors', 'no-cors']);
});

test('a 360° video from a server that answers without CORS still plays, flat', async ({ page, crashes }) => {
  const asset = await uploadAsset('hall.webm', 'video/webm', await video(page));
  const name = asset.path.split('/').pop();
  let refused = 0;
  await page.route(`**/${name}`, (route) => {
    if (route.request().headers()['origin'] !== undefined) {
      refused += 1;
      return route.abort('accessdenied');
    }
    return route.continue();
  });
  await page.goto(await shared({ type: 'video', src: asset.path }));
  const flat = page.locator('.scormcraft-panorama video');
  await expect(flat).not.toHaveAttribute('crossorigin');
  await expect.poll(() => flat.evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThan(0);
  expect(refused).toBe(1);
});
