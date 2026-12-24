import { test, expect, fixture, importCourse, sample, savedCourse, waitSaved } from './helpers';
import { request } from '@playwright/test';
import { execFileSync } from 'child_process';
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'fs';
import { tmpdir } from 'os';
import { extname, join } from 'path';
import { BASE } from '../playwright.config';

// A course in two languages, one of them only partly translated.
function translated() {
  const c = sample('phishing-awareness');
  c.metadata.supportedLocales = ['en', 'es', 'fr'];
  c.metadata.title.es = 'Correos de phishing';
  const slides = c.scenes.flatMap((s: any) => s.slides);
  slides[9].question.prompt.es = '¿Puede ser phishing?';
  return c;
}

test('a learner changes the language and keeps their place and answers', async ({ page }) => {
  const id = await importCourse(translated());
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: /^Slide 9:/ }).click();
  await page.keyboard.press('Shift+F5');
  const show = page.getByRole('dialog', { name: 'Slide show' });
  await expect(show.getByText('9 / 12')).toBeVisible();
  await show.getByText(/^Click the link quickly/).click();
  await show.getByRole('button', { name: /^Submit/ }).click();
  await show.getByRole('button', { name: 'Continue' }).click();
  await expect(show.getByText('10 / 12')).toBeVisible();

  const picker = show.getByRole('combobox', { name: 'Language' });
  // French was added and never translated, so it isn't offered.
  await expect(picker.locator('option')).toHaveText(['English', 'Español']);
  await picker.selectOption('es');
  // The player's own words follow, and so does the course's title.
  await expect(show.getByRole('combobox', { name: 'Idioma' })).toHaveValue('es');
  await expect(show.getByText('Correos de phishing')).toBeVisible();
  await expect(show.getByText('10 / 12')).toBeVisible();
  await expect(show.getByText('¿Puede ser phishing?')).toBeVisible();
  if (process.env.LANG_SHOT) await page.screenshot({ path: process.env.LANG_SHOT });
  // The answer given before still counts. Not translated yet, so its
  // choices are in the course's own language.
  await show.getByRole('button', { name: /Exam question 1/ }).click();
  await expect(show.getByText(/^Click the link quickly/)).toBeVisible();
  await expect(show.getByText('Intento 1')).toBeVisible();

  await show.getByRole('combobox', { name: 'Idioma' }).selectOption('en');
  await expect(show.getByRole('combobox', { name: 'Language' })).toHaveValue('en');
  await expect(show.getByText('Spotting Phishing Emails')).toBeVisible();
  await expect(show.getByText('Attempt 1')).toBeVisible();
});

test('a course in one language has no language picker', async ({ page }) => {
  const id = await importCourse(sample('phishing-awareness'));
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'Present' }).click();
  const show = page.getByRole('dialog', { name: 'Slide show' });
  await expect(show.locator('.scormcraft-player')).toBeVisible();
  await expect(show.getByRole('combobox', { name: 'Language' })).toHaveCount(0);
});

const TYPES: Record<string, string> = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json' };

test('in an LMS the session goes on in the new language, and is finished once', async ({ page }) => {
  const c = translated();
  c.navigation.mode = 'free';
  c.scenes[1].locked = false;
  const id = await importCourse(c);
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  const r = await api.get(`/api/v1/tenants/${f.tenant}/courses/${id}/export?format=scorm12`);
  expect(r.ok(), r.ok() ? '' : await r.text()).toBeTruthy();
  const dir = mkdtempSync(join(tmpdir(), 'scormcraft-languages-'));
  writeFileSync(join(dir, 'pkg.zip'), await r.body());
  execFileSync('unzip', ['-q', join(dir, 'pkg.zip'), '-d', join(dir, 'pkg')]);
  await api.dispose();
  await page.route('http://lms.test/**', (route) => {
    const file = join(dir, 'pkg', decodeURIComponent(new URL(route.request().url()).pathname));
    return existsSync(file) ? route.fulfill({ body: readFileSync(file), contentType: TYPES[extname(file)] ?? 'application/octet-stream' }) : route.fulfill({ status: 404 });
  });
  // An LMS that keeps its data and its calls from one launch to the next.
  await page.addInitScript(() => {
    const data = JSON.parse(localStorage.getItem('lms') ?? '{}');
    const calls = JSON.parse(localStorage.getItem('calls') ?? '[]');
    const log = (name: string) => { calls.push(name); localStorage.setItem('calls', JSON.stringify(calls)); return 'true'; };
    (window as any).API = {
      LMSInitialize: () => log('init'),
      LMSFinish: () => log('finish'),
      LMSCommit: () => { localStorage.setItem('lms', JSON.stringify(data)); return 'true'; },
      LMSGetValue: (k: string) => data[k] ?? '',
      LMSSetValue: (k: string, v: string) => { data[k] = String(v); return 'true'; },
      LMSGetLastError: () => '0', LMSGetErrorString: () => '', LMSGetDiagnostic: () => '',
    };
  });
  const lms = () => page.evaluate(() => ({ data: JSON.parse(localStorage.getItem('lms') ?? '{}'), calls: JSON.parse(localStorage.getItem('calls') ?? '[]') }));

  await page.goto('http://lms.test/index.html');
  await page.getByRole('button', { name: /Exam question 1/ }).click();
  await page.getByText(/^Click the link quickly/).click();
  await page.getByRole('button', { name: /^Submit/ }).click();
  await page.getByRole('button', { name: 'Continue' }).click();
  await page.getByRole('combobox', { name: 'Language' }).selectOption('es');
  await expect(page.getByText('¿Puede ser phishing?')).toBeVisible();
  // What is answered now still reaches the LMS.
  const before = (await lms()).data['cmi.suspend_data'];
  await page.getByText('Falso', { exact: true }).click();
  await page.getByRole('button', { name: /^Submit/ }).click();
  await expect.poll(async () => (await lms()).data['cmi.suspend_data']).not.toBe(before);
  expect((await lms()).calls).toEqual(['init']);

  await page.reload();
  await expect.poll(async () => (await lms()).calls).toEqual(['init', 'finish', 'init']);
  // Back where they were, in the language they chose.
  await expect(page.getByRole('combobox', { name: 'Idioma' })).toHaveValue('es');
  await expect(page.getByText('¿Puede ser phishing?')).toBeVisible();
  await expect(page.getByText('Intento 1')).toBeVisible();
});

/** A quiet recording, `seconds` long. */
function recording(seconds: number): Buffer {
  const rate = 8000, data = Buffer.alloc(rate * seconds * 2);
  for (let i = 0; i < data.length / 2; i++) data.writeInt16LE(Math.round(Math.sin(i / 5) * 3000), i * 2);
  const head = Buffer.alloc(44);
  head.write('RIFF', 0); head.writeUInt32LE(36 + data.length, 4); head.write('WAVEfmt ', 8); head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20); head.writeUInt16LE(1, 22); head.writeUInt32LE(rate, 24); head.writeUInt32LE(rate * 2, 28);
  head.writeUInt16LE(2, 32); head.writeUInt16LE(16, 34); head.write('data', 36); head.writeUInt32LE(data.length, 40);
  return Buffer.concat([head, data]);
}

test('each language has its own voiceover, and removing one leaves the other', async ({ page }) => {
  const id = await importCourse(translated());
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: /^Slide 1:/ }).click();
  await page.getByRole('button', { name: /Narration and subtitles for this slide/ }).click();
  const vo = page.getByRole('dialog', { name: 'Voiceover' });
  const language = vo.getByRole('combobox', { name: 'Language of the voiceover' });
  const upload = async (seconds: number) => {
    await vo.getByRole('tab', { name: 'Upload a recording' }).click();
    await vo.getByLabel('Choose a recording').setInputFiles({ name: `take-${seconds}.wav`, mimeType: 'audio/wav', buffer: recording(seconds) });
  };
  await expect(language).toHaveValue('en');
  await upload(2);
  await expect(vo.getByText(/^Recording · /)).toBeVisible();
  await language.selectOption('es');
  await expect(vo.getByText(/No recording in this language yet, so learners hear the one in English/)).toBeVisible();
  await upload(5);
  await expect(vo.getByText(/No recording in this language yet/)).toHaveCount(0);
  await waitSaved(page);
  const audio = async () => (await savedCourse(id)).course.scenes[0].slides[0].audio;
  const both = await audio();
  expect(Object.keys(both.src)).toEqual(['en', 'es']);
  expect(both.src.en).not.toBe(both.src.es);
  expect([Math.round(both.durationMs / 1000), Math.round(both.lengths.es / 1000)]).toEqual([2, 5]);
  if (process.env.LANG_SHOT) await page.screenshot({ path: process.env.LANG_SHOT.replace('.png', '-voice.png') });

  await vo.getByRole('button', { name: 'Remove' }).click();
  await expect(vo.getByText(/learners hear the one in English/)).toBeVisible();
  await waitSaved(page);
  await expect.poll(async () => Object.keys((await audio()).src)).toEqual(['en']);
  expect((await audio()).lengths).toBeUndefined();
});

test('texts are translated beside the original', async ({ page }) => {
  const id = await importCourse(translated());
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'File', exact: true }).click();
  const file = page.getByRole('dialog', { name: 'File' });
  await file.getByRole('button', { name: 'Export', exact: true }).click();
  await file.getByRole('button', { name: 'Show the texts' }).click();
  await file.getByRole('combobox', { name: 'Language to translate side by side' }).selectOption('es');
  const status = file.getByText(/^\d+ of \d+ texts translated$/);
  const count = async () => Number((await status.textContent())!.split(' ')[0]);
  const before = await count();
  expect(before).toBeGreaterThanOrEqual(2);

  // One that is there already is found by its translation.
  await file.getByRole('searchbox', { name: 'Find' }).fill('¿Puede ser');
  const boxes = file.getByRole('textbox', { name: /^Translation of: / });
  await expect(boxes).toHaveCount(1);
  await expect(boxes).toHaveValue('¿Puede ser phishing?');
  await file.getByRole('searchbox', { name: 'Find' }).fill('');

  await file.getByRole('checkbox', { name: "Only what isn't translated" }).check();
  await expect(boxes.first()).toHaveValue('');
  await boxes.first().fill('Hola <b>x');
  await boxes.first().blur();
  await expect.poll(count).toBe(before + 1);
  // It stays in the list it was in, and what was typed is words, not markup.
  await expect(boxes.first()).toHaveValue('Hola <b>x');
  if (process.env.LANG_SHOT) await page.screenshot({ path: process.env.LANG_SHOT.replace('.png', '-side.png') });
  await file.getByRole('button', { name: 'Back to the course' }).click();
  await waitSaved(page);
  expect(JSON.stringify((await savedCourse(id)).course)).toContain('Hola ');
  await page.getByRole('button', { name: /^Undo/ }).first().click();
  await waitSaved(page);
  await expect.poll(async () => JSON.stringify((await savedCourse(id)).course)).not.toContain('Hola ');
});
