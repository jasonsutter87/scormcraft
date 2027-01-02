// SCORM packages in an LMS that keeps to the standard (e2e/lms), as learners
// use them: passing, failing, coming back, and just closing the window.
import { FrameLocator, Page } from '@playwright/test';
import lib from '../lms/lms.cjs';
import { expect, exported, greeting, importCourse, short, test } from './helpers';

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

    test('an LMS that stores resume data through PHP, as Tin Canny does, still resumes and keeps a pass', async ({ page }) => {
      const course = lms.add(await exported(await importCourse(short()), format));
      const it = page.frameLocator('iframe');
      const where = format === 'scorm12' ? 'cmi.core.lesson_location' : 'cmi.location';
      await page.goto(`${lms.url}/launch/1`);
      await next(it);
      await expect(it.getByText('2 / 3')).toBeVisible();
      await leave(it);
      await expect.poll(() => course.ended).toBe(true);

      // PHP's parse_str turns the dot into an underscore; Tin Canny keeps no 2004 location.
      expect(course.data['cmi.suspend_data']).toMatch(/^p1\./);
      course.data['cmi.suspend_data'] = course.data['cmi.suspend_data'].replace('p1.', 'p1_');
      delete course.data[where];
      await page.goto(`${lms.url}/launch/1`);
      await expect(it.getByText('2 / 3')).toBeVisible();
      await next(it);
      await answer(it, 'False');
      await leave(it);
      await expect.poll(() => course.ended).toBe(true);
      expect(lms.record(course)).toMatchObject({ completed: true, passed: true });

      // Resume data lost altogether: the course starts over, but the pass stays.
      delete course.data['cmi.suspend_data'];
      delete course.data[where];
      await page.goto(`${lms.url}/launch/1`);
      await expect(it.getByText('1 / 3')).toBeVisible();
      await leave(it);
      await expect.poll(() => course.ended).toBe(true);
      expect(lms.record(course)).toMatchObject({ completed: true, passed: true });
      expect(course.wrong).toEqual([]);
    });

    test('the course greets the learner by name', async ({ page }) => {
      const course = lms.add(await exported(await importCourse(greeting()), format));
      await page.goto(`${lms.url}/launch/1`);
      await expect(page.frameLocator('iframe').getByText('Hello Tess, or Tess Tester')).toBeVisible();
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
