// The studio with no server, as published at tryscormcraft.com/try.
import { expect, Page, test as base } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { basename } from 'node:path';
import { deck } from './deck';

const test = base.extend<{ crashes: void; storage: void }>({
  // Playwright's WebKit is a private session, where Cache Storage is dropped as
  // soon as no page has it open: on every reload. Safari's normal windows keep
  // it (checked in macOS's own WebKit, 2026-12-23), so a second tab holds it.
  storage: [async ({ context, browserName }, use) => {
    if (browserName === 'webkit') {
      const holder = await context.newPage();
      await holder.goto('/try/player/files.json');
      await holder.evaluate(async () => { (window as any).held = await caches.open('scormcraft-try-v1'); });
    }
    await use();
  }, { auto: true }],
  crashes: [async ({ context }, use) => {
    const crashes: string[] = [];
    context.on('weberror', (e) => crashes.push(e.error().message));
    await use();
    expect(crashes, 'the page threw').toEqual([]);
  }, { auto: true }],
});

const canvas = (page: Page) => page.getByRole('main', { name: 'Slide canvas' });
const title = (page: Page) => page.getByRole('textbox', { name: 'Course title' });
const course = (page: Page, name: string | RegExp) => page.getByRole('link', { name }).first();
const importFile = (page: Page) => page.locator('.studio-library-head input[type=file]').first();

async function library(page: Page) {
  await page.goto('/try/');
  await expect(page.getByRole('heading', { name: 'Courses', exact: true })).toBeVisible({ timeout: 60_000 });
}

/** Rename the open course and wait until this browser has kept it. "Saved" alone
 * won't do: it still shows for a moment before the edit counts as unsaved. */
async function rename(page: Page, name: string) {
  await title(page).fill(name);
  await title(page).press('Enter');
  await expect.poll(() => page.evaluate(async (name) => {
    const cache = await caches.open('scormcraft-try-v1');
    for (const key of await cache.keys()) {
      const kept = await cache.match(key);
      if (kept?.headers.get('content-type') === 'application/json' && (await kept.text()).includes(name)) return true;
    }
    return false;
  }, name), { message: 'the edit is kept' }).toBe(true);
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();
}

test('loads with the samples, and keeps an edit after a reload', async ({ page }) => {
  await library(page);
  await expect(page.getByText("You're trying SCORMCraft in your browser.")).toBeVisible();
  await course(page, /Workplace Safety Essentials/).click();
  await expect(canvas(page)).toBeVisible();
  await rename(page, 'Kept in this browser');

  await page.reload();
  await expect(title(page)).toHaveValue('Kept in this browser', { timeout: 60_000 });
  // And in the library. In a new tab: Playwright's WebKit (2215) crashes in its
  // own navigation code when a reloaded page goes elsewhere; Safari's doesn't.
  const again = await page.context().newPage();
  await library(again);
  await expect(course(again, /Kept in this browser/)).toBeVisible();
});

test('imports a PowerPoint deck, with its picture', async ({ page }) => {
  await library(page);
  await importFile(page).setInputFiles({
    name: 'ladders.pptx',
    mimeType: 'application/vnd.openxmlformats-officedocument.presentationml.presentation',
    buffer: deck('Ladder basics', ['Three points of contact', 'Check the feet']),
  });
  await expect(page.getByText('Imported ladders.pptx')).toBeVisible();
  await course(page, /Ladder basics/).click();
  await expect(canvas(page)).toContainText('Three points of contact');
  // The picture comes from this browser's storage, through the service worker.
  const picture = canvas(page).locator('img[alt="A dot"]');
  await expect.poll(() => picture.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBeGreaterThan(0);
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  await expect(canvas(page)).toContainText('Check the feet');
});

test('imports a Storyline project', async ({ page }) => {
  // Storyline files aren't in the repo: E2E_STORY points at one.
  const story = process.env.E2E_STORY;
  test.skip(!story, 'set E2E_STORY to a .story file');
  await library(page);
  await importFile(page).setInputFiles(story!);
  await expect(page.getByText(`Imported ${basename(story!)}`)).toBeVisible({ timeout: 90_000 });
});

test('exports a package, and imports it again', async ({ page }, info) => {
  await library(page);
  await course(page, /Customer Service Basics/).click();
  await expect(canvas(page)).toBeVisible();
  await rename(page, 'There and back');
  await page.getByRole('button', { name: 'File', exact: true }).click();
  await page.getByRole('button', { name: 'Export / Publish', exact: true }).click();
  await page.getByText('SCORM 1.2', { exact: true }).click();
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download package' }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe('There-and-back-scorm12.zip');
  const path = info.outputPath('package.zip');
  await file.saveAs(path);
  expect(readFileSync(path).subarray(0, 2).toString()).toBe('PK');

  await library(page);
  await importFile(page).setInputFiles(path);
  await expect(page.getByText('Imported package.zip')).toBeVisible();
  await expect(page.getByRole('link', { name: /There and back/ })).toHaveCount(2);
});

test('Start over brings back the samples', async ({ page }) => {
  await library(page);
  await course(page, /Workplace Safety Essentials/).click();
  await expect(canvas(page)).toBeVisible();
  await rename(page, 'Soon gone');
  await library(page);
  await expect(course(page, /Soon gone/)).toBeVisible();

  await page.getByRole('button', { name: 'Start over' }).click();
  await page.getByRole('button', { name: 'Delete and start over' }).click();
  await expect(course(page, /Workplace Safety Essentials/)).toBeVisible({ timeout: 60_000 });
  await expect(page.getByRole('link', { name: /Soon gone/ })).toHaveCount(0);
});

test('a small screen gets a note first, and can carry on', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto('/try/');
  await expect(page.getByRole('heading', { name: 'SCORMCraft needs a bigger screen' })).toBeVisible();
  await expect(page.locator('#main')).toBeEmpty();
  await page.getByRole('button', { name: 'Try it anyway' }).click();
  await expect(page.getByRole('heading', { name: 'Courses', exact: true })).toBeVisible({ timeout: 60_000 });
});
