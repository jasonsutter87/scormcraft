import { Page } from '@playwright/test';
import { test, expect, importCourse, sample, savedCourse, waitSaved } from './helpers';

const TRANSLATED = '00000001-0000-4000-8000-00000000000a';
const UNTRANSLATED = '00000002-0000-4000-8000-00000000000b';

/** A course in English and `other`, whose first slide has one text in both
 * and one only in English. Opens it; returns its id. */
async function openTwoLanguages(page: Page, other: string, words: string): Promise<string> {
  const course = sample('customer-service');
  course.metadata.supportedLocales = ['en', other];
  const text = (id: string, y: number, content: object) => ({ id, type: 'text', content, position: { x: 200, y }, size: { width: 600, height: 80 } });
  const { id: slide, name, type } = course.scenes[0].slides[0];
  course.scenes[0].slides[0] = { id: slide, name, type, blocks: [
    text(TRANSLATED, 100, { en: '<p>Good morning</p>', [other]: `<p>${words}</p>` }),
    text(UNTRANSLATED, 300, { en: '<p>Only English</p>' }),
  ] };
  const id = await importCourse(course);
  await page.goto(`/courses/${id}`);
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeVisible();
  return id;
}

const canvas = (page: Page) => page.locator('main.canvas .canvas-stage');
const language = (page: Page) => page.getByRole('combobox', { name: 'Language being edited' });
const firstBlocks = async (id: string) => (await savedCourse(id)).course.scenes[0].slides[0].blocks;

test('picking a language shows the canvas and the slide list in it, and back again', async ({ page }) => {
  await openTwoLanguages(page, 'es', 'Buenos días');
  const thumbs = page.getByRole('navigation', { name: 'Slides', exact: true });
  await expect(canvas(page).getByText('Good morning')).toBeVisible();
  await language(page).selectOption('es');
  await expect(canvas(page).getByText('Buenos días')).toBeVisible();
  await expect(thumbs.getByText('Buenos días')).toBeVisible();
  // What has no translation yet shows in the course's own language.
  await expect(canvas(page).getByText('Only English')).toBeVisible();
  await language(page).selectOption('en');
  await expect(canvas(page).getByText('Good morning')).toBeVisible();
  await expect(thumbs.getByText('Good morning')).toBeVisible();
});

test('typing goes to the language being edited, and only looking at a text translates nothing', async ({ page }) => {
  const id = await openTwoLanguages(page, 'es', 'Buenos días');
  await language(page).selectOption('es');
  const typing = page.locator('.canvas-inline-text');
  const open = async () => {
    const box = (await canvas(page).getByText('Only English').boundingBox())!;
    await page.mouse.dblclick(box.x + 10, box.y + box.height / 2);
    await expect(typing).toBeVisible();
  };
  await open();
  await page.keyboard.press('Escape');
  await expect(typing).toBeHidden();
  await open();
  await page.keyboard.press('Meta+a');
  await page.keyboard.type('Ahora en español');
  // Before the box is left, nothing has been saved for Spanish.
  expect((await firstBlocks(id))[1].content.es).toBeUndefined();
  await page.keyboard.press('Escape');
  await expect(canvas(page).getByText('Ahora en español')).toBeVisible();
  await waitSaved(page);
  const saved = (await firstBlocks(id))[1].content;
  expect(saved.en).toBe('<p>Only English</p>');
  expect(saved.es).toContain('Ahora en español');
});

test('a new text box starts in the course\'s own language, so it can be sent for translation', async ({ page }) => {
  const id = await openTwoLanguages(page, 'es', 'Buenos días');
  await language(page).selectOption('es');
  await page.getByRole('button', { name: 'Add a text box' }).click();
  await waitSaved(page);
  const added = (await firstBlocks(id)).find((b: any) => ![TRANSLATED, UNTRANSLATED].includes(b.id));
  expect(Object.keys(added.content)).toEqual(['en']);
});

test('text goes out to a translator as a spreadsheet, and only its own markup comes back', async ({ page }) => {
  const id = await openTwoLanguages(page, 'es', 'Buenos días');
  await page.getByRole('button', { name: 'File' }).click();
  await page.getByRole('button', { name: 'Export', exact: true }).click();
  await page.getByRole('combobox', { name: 'Translation file type' }).selectOption('csv');
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download translation file' }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe('translation-es.csv');
  const chunks: Buffer[] = [];
  for await (const c of await file.createReadStream()) chunks.push(c as Buffer);
  const table = Buffer.concat(chunks).toString('utf8');
  const row = `${UNTRANSLATED}.content,<p>Only English</p>,,`;
  expect(table).toContain(row);
  const send = (target: string) => page.locator('input[type=file][accept*=".xlf"]').setInputFiles({
    name: 'back.csv', mimeType: 'text/csv', buffer: Buffer.from(table.replace(row, `${UNTRANSLATED}.content,<p>Only English</p>,${target},`)),
  });
  // Markup the text doesn't have is left out, and the report says so.
  await send('<p>Solo inglés<script>alert(1)</script></p>');
  await expect(page.getByText('1 text(s) were left out')).toBeVisible();
  await expect(page.getByText(/the translation uses <script>, which the text does not have/)).toBeVisible();
  expect((await firstBlocks(id))[1].content.es).toBeUndefined();
  await send('<p>Solo inglés</p>');
  await expect.poll(async () => (await firstBlocks(id))[1].content.es, { timeout: 20_000 }).toBe('<p>Solo inglés</p>');
});

test('a course in Arabic plays right to left', async ({ page }) => {
  const course = sample('customer-service');
  course.metadata.language = 'ar';
  course.metadata.supportedLocales = ['ar'];
  const id = await importCourse(course);
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'Present' }).click();
  const player = page.getByRole('dialog', { name: 'Slide show' }).locator('.scormcraft-player');
  await expect(player).toHaveAttribute('dir', 'rtl');
  await expect(player).toHaveAttribute('lang', 'ar');
  const next = (await player.locator('.scormcraft-next').boundingBox())!;
  const back = (await player.locator('.scormcraft-back').boundingBox())!;
  expect(next.x, 'Next is on the left of Back').toBeLessThan(back.x);
  // The slide keeps to its place: scaled down, it isn't cut off at one side.
  const cut = await player.locator('.scormcraft-scaler').evaluate((frame) => {
    const [f, s] = [frame.getBoundingClientRect(), frame.firstElementChild!.getBoundingClientRect()];
    return [Math.abs(f.left - s.left), Math.abs(f.right - s.right)];
  });
  expect(Math.max(...cut), 'the slide fills its frame').toBeLessThan(2);
});
