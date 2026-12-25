// SCORM packages in an LMS that keeps to the standard (e2e/lms), as learners
// use them: passing, failing, coming back, and just closing the window.
import { request, FrameLocator, Page } from '@playwright/test';
import { mkdtempSync, writeFileSync } from 'fs';
import { tmpdir } from 'os';
import { join } from 'path';
import { BASE } from '../playwright.config';
import lib from '../lms/lms.cjs';
import { expect, fixture, importCourse, sample, test } from './helpers';

async function exported(id: string, format: string): Promise<string> {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  const r = await api.get(`/api/v1/tenants/${f.tenant}/courses/${id}/export?format=${format}`);
  expect(r.ok()).toBeTruthy();
  const zip = join(mkdtempSync(join(tmpdir(), 'scormcraft-scorm-')), `course-${format}.zip`);
  writeFileSync(zip, await r.body());
  await api.dispose();
  return zip;
}

/** Three slides: a welcome, another, then one true-or-false question. */
function short() {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  const [first, second] = c.scenes;
  c.scenes = [{ ...first, slides: [first.slides[0], first.slides[1], second.slides[1]] }];
  for (const s of c.scenes[0].slides) delete s.completionRule;
  return c;
}

let lms: any;
test.beforeEach(async () => { lms = new lib.Lms(); await lms.start(); });
test.afterEach(async () => { await lms.stop(); });

type Course = Page | FrameLocator;
const next = (c: Course) => c.getByRole('button', { name: /^Next/ }).click();

async function answer(c: Course, which: 'True' | 'False') {
  const quiz = c.getByRole('region', { name: 'Questions' });
  await quiz.getByText(which, { exact: true }).click();
  await quiz.getByRole('button', { name: 'Submit' }).click();
  await c.getByRole('alertdialog').getByRole('button', { name: 'Continue' }).click();
}

async function leave(c: Course) {
  await c.locator('.scormcraft-exit').first().click();
  await c.getByRole('dialog', { name: 'Leave the course?' }).getByRole('button', { name: 'Exit course' }).click();
}

for (const format of ['scorm12', 'scorm2004']) {
  test.describe(format, () => {
    test('a learner stops halfway, comes back, passes, and stays passed', async ({ page }) => {
      const course = lms.add(await exported(await importCourse(short()), format));
      const it = page.frameLocator('iframe');
      await page.goto(`${lms.url}/launch/1`);
      await expect(it.getByText('1 / 3')).toBeVisible();
      await next(it);
      await expect(it.getByText('2 / 3')).toBeVisible();
      await leave(it);
      await expect.poll(() => course.ended).toBe(true);
      expect(lms.record(course)).toMatchObject({ completed: false, passed: undefined });

      await page.goto(`${lms.url}/launch/1`);
      await expect(it.getByText('2 / 3')).toBeVisible();
      await next(it);
      await answer(it, 'False');
      await expect.poll(() => lms.record(course)).toMatchObject({ completed: true, passed: true, score: '100' });
      await leave(it);
      await expect.poll(() => course.ended).toBe(true);
      expect(course.total).toBeGreaterThan(0);
      expect(course.calls.filter((c: string) => c !== 'commit')).toEqual(['initialize', 'terminate', 'initialize', 'terminate']);

      // Opened again only to look: what was achieved isn't taken back.
      await page.goto(`${lms.url}/launch/1`);
      await expect(it.getByText(/^\d \/ 3$/)).toBeVisible();
      await leave(it);
      await expect.poll(() => course.ended).toBe(true);
      expect(lms.record(course)).toMatchObject({ completed: true, passed: true, score: '100' });
      expect(course.wrong).toEqual([]);
    });

    test('a wrong answer is a fail, with its score', async ({ page }) => {
      const course = lms.add(await exported(await importCourse(short()), format));
      const it = page.frameLocator('iframe');
      await page.goto(`${lms.url}/launch/1`);
      await next(it);
      await next(it);
      await answer(it, 'True');
      await leave(it);
      await expect.poll(() => course.ended).toBe(true);
      expect(lms.record(course)).toMatchObject({ completed: true, passed: false, score: '0' });
      expect(course.wrong).toEqual([]);
    });

    test('in a window of its own, just closed, the place is kept', async ({ page }) => {
      const course = lms.add(await exported(await importCourse(short()), format));
      const open = async () => {
        await page.goto(`${lms.url}/launch/1?window`);
        const popup = page.waitForEvent('popup');
        await page.getByRole('button', { name: 'Open the course' }).click();
        return popup;
      };
      let it = await open();
      await expect(it.getByText('1 / 3')).toBeVisible();
      await next(it);
      await expect(it.getByText('2 / 3')).toBeVisible();
      await it.close({ runBeforeUnload: true });
      await expect.poll(() => course.ended).toBe(true);
      it = await open();
      await expect(it.getByText('2 / 3')).toBeVisible();
      expect(course.launches).toBe(2);
      expect(course.wrong).toEqual([]);
    });
  });
}
