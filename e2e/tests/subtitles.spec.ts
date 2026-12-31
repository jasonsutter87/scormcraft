import type { Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { expect, importCourse, sample, savedCourse, test, uploadAsset, waitSaved } from './helpers';

/** A tone, `seconds` long, as a 16-bit WAV file. */
function recording(seconds: number): Buffer {
  const rate = 8000, data = Buffer.alloc(rate * seconds * 2);
  for (let i = 0; i < data.length / 2; i++) data.writeInt16LE(Math.round(Math.sin(i / 5) * 3000), i * 2);
  const head = Buffer.alloc(44);
  head.write('RIFF', 0); head.writeUInt32LE(36 + data.length, 4); head.write('WAVEfmt ', 8); head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20); head.writeUInt16LE(1, 22); head.writeUInt32LE(rate, 24); head.writeUInt32LE(rate * 2, 28);
  head.writeUInt16LE(2, 32); head.writeUInt16LE(16, 34); head.write('data', 36); head.writeUInt32LE(data.length, 40);
  return Buffer.concat([head, data]);
}

type Line = { text: string; startMs: number; endMs: number };
type Answer = { lines: Line[]; untilMs: number };

/** A server that has a model and hears `answers`, one for each part sent. */
async function hears(page: Page, answers: (Answer | Promise<Answer>)[]) {
  const parts: { bytes: number; language: string | null; last: string | null }[] = [];
  await page.route('**/voiceover/listen*', async (route) => {
    const r = route.request();
    if (r.method() === 'GET') return route.fulfill({ json: { available: true } });
    const q = new URL(r.url()).searchParams;
    parts.push({ bytes: r.postDataBuffer()?.length ?? 0, language: q.get('language'), last: q.get('last') });
    await route.fulfill({ json: await answers[parts.length - 1] });
  });
  return parts;
}

/** Open the voiceover of a slide with nothing on it yet, and record `take`. */
async function voiceover(page: Page, take: Buffer) {
  const id = await importCourse(sample('customer-service'));
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: /^Slide 1:/ }).click();
  await page.getByRole('button', { name: /Narration and subtitles for this slide/ }).click();
  const vo = page.getByRole('dialog', { name: 'Voiceover' });
  await vo.getByRole('tab', { name: 'Upload a recording' }).click();
  await vo.getByLabel('Choose a recording').setInputFiles({ name: 'take.wav', mimeType: 'audio/wav', buffer: take });
  const captions = async () => (await savedCourse(id)).course.scenes[0].slides[0].audio?.captions?.en?.map((c: any) => [c.text, c.start, c.end]);
  return { id, vo, make: vo.getByRole('button', { name: 'Make subtitles from the recording' }), captions };
}

test('a recording gets subtitles that fit it, after a question if there are some, and Undo brings those back', async ({ page }) => {
  const parts = await hears(page, [
    { lines: [{ text: 'Welcome to the course.', startMs: 0, endMs: 2000 }, { text: 'Let us start.', startMs: 1900, endMs: 5200 }], untilMs: 5000 },
    { lines: [{ text: 'Something else.', startMs: 0, endMs: 2000 }], untilMs: 5000 },
  ]);
  const { vo, make, captions } = await voiceover(page, recording(5));
  await make.click();
  const first = [['Welcome to the course.', 0, 2000], ['Let us start.', 2000, 5000]];
  await expect(vo.getByLabel('Subtitle 2 text')).toHaveValue('Let us start.');
  await waitSaved(page);
  await expect.poll(captions).toEqual(first);
  expect(parts).toEqual([{ bytes: 5 * 32_000, language: 'en', last: 'true' }]);

  await make.click();
  await expect(vo.getByText(/Replace the subtitles that are there/)).toBeVisible();
  await vo.getByRole('button', { name: 'Cancel' }).click();
  expect(parts).toHaveLength(1);
  await make.click();
  await vo.getByRole('button', { name: 'Replace', exact: true }).click();
  await expect(vo.getByLabel('Subtitle 1 text')).toHaveValue('Something else.');
  await vo.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('button', { name: /^Undo/ }).first().click();
  await waitSaved(page);
  await expect.poll(captions).toEqual(first);
});

test('a long recording shows how far it is, and Cancel leaves everything as it was', async ({ page }) => {
  let go = (_: Answer) => {};
  const second = new Promise<Answer>((r) => (go = r));
  const parts = await hears(page, [{ lines: [{ text: 'One.', startMs: 0, endMs: 2000 }], untilMs: 20_000 }, second]);
  const { vo, make, captions } = await voiceover(page, recording(40));
  await make.click();
  await expect(vo.getByText('Listening to the recording: 50%')).toBeVisible();
  expect(parts.map((p) => [p.bytes, p.last])).toEqual([[960_000, 'false'], [640_000, 'true']]);
  await vo.getByRole('button', { name: 'Cancel' }).click();
  await expect(make).toBeVisible();
  go({ lines: [{ text: 'Two.', startMs: 0, endMs: 2000 }], untilMs: 20_000 });
  await waitSaved(page);
  expect(await captions()).toBeUndefined();
});

test('without a model the server says what it needs', async ({ page }) => {
  await page.route('**/voiceover/listen*', (route) => route.fulfill({ json: { available: false } }));
  const { vo, make } = await voiceover(page, recording(2));
  await expect(make).toBeDisabled();
  await expect(vo.getByText(/This server has no Whisper model/)).toBeVisible();
});

test('a video on a slide gets subtitles, made or from a file', async ({ page }) => {
  await hears(page, [{ lines: [{ text: 'Look at R&D here.', startMs: 0, endMs: 1500 }], untilMs: 3000 }]);
  const video = await uploadAsset('clip.webm', 'video/webm', Buffer.concat([Buffer.from([0x1a, 0x45, 0xdf, 0xa3]), Buffer.from('webm'), Buffer.alloc(200)]));
  // Its sound; the browser reads what it gets, whatever the name.
  await page.route(`**/${video.path}`, (route) => route.fulfill({ contentType: 'video/webm', body: recording(3) }));
  const course = sample('customer-service');
  const slide = course.scenes[0].slides[0];
  slide.blocks = [{ id: 'b0000000-0000-4000-8000-000000000332', type: 'video', src: video.path, position: { x: 100, y: 100 }, size: { width: 640, height: 360 } }];
  delete slide.triggers;
  delete slide.timeline;
  const id = await importCourse(course);
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: /^Slide 1:/ }).click();
  await page.locator('.canvas-hit').first().click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  await expect(page.getByText('This video has no subtitles in English yet.')).toBeVisible();
  await page.getByRole('button', { name: 'Make subtitles from the recording' }).click();
  await expect(page.getByText(/This video has subtitles in English/)).toBeVisible();
  const saved = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Save as a file' }).click();
  expect(readFileSync(await (await saved).path(), 'utf8')).toBe('WEBVTT\n\n00:00:00.000 --> 00:00:01.500\nLook at R&amp;D here.\n');

  await waitSaved(page);
  const track = async () => (await savedCourse(id)).course.scenes[0].slides[0].blocks[0].captions?.en;
  const made = await track();
  expect(made).toMatch(/\.vtt$/);
  await page.getByLabel('Import subtitles').setInputFiles({ name: 'mine.srt', mimeType: 'text/plain', buffer: Buffer.from('1\n00:00:00,000 --> 00:00:02,000\nMine\n') });
  await waitSaved(page);
  await expect.poll(track).not.toBe(made);
  expect(await track()).toMatch(/\.vtt$/);
  await page.getByRole('button', { name: 'Remove', exact: true }).last().click();
  await waitSaved(page);
  await expect.poll(track).toBeUndefined();
});

// With a real model: E2E_WHISPER_DIR=<folder> E2E_SPEECH=<recording of "Welcome to the fire safety course. ...">
test('real speech is written down', async ({ page }) => {
  test.skip(!process.env.E2E_WHISPER_DIR || !process.env.E2E_SPEECH, 'needs a Whisper model and a recording');
  test.setTimeout(120_000);
  const { vo, make } = await voiceover(page, readFileSync(process.env.E2E_SPEECH!));
  await make.click();
  await expect(vo.getByLabel('Subtitle 1 text')).toHaveValue(/welcome to the fire safety course/i, { timeout: 100_000 });
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
});
