import { test, expect, importCourse, savedCourse, short, waitSaved } from './helpers';
import type { FrameLocator, Locator, Page } from '@playwright/test';

const id = (n: string) => `00000000-0000-4000-8000-000000000${n}`;

/** A button on the first slide for each script, and words that show a variable. */
function scripted(scripts: Record<string, string>, course = '', slide = '') {
  const c = short();
  const first = c.scenes[0].slides[0];
  c.variables = [
    { id: id('a01'), name: 'Said', type: 'string', defaultValue: 'nothing' },
    { id: id('a02'), name: 'Tries', type: 'number', defaultValue: 0 },
  ];
  c.script = course || undefined;
  c.scenes[0].slides[1].name = 'Second';
  first.script = slide || undefined;
  first.triggers = [];
  first.timeline = undefined;
  first.layers = [];
  first.blocks = [
    { id: id('b01'), name: 'Words', type: 'text', content: { en: '<p>Said: %Said%</p>' }, position: { x: 40, y: 20 }, size: { width: 900, height: 60 } },
    { id: id('b02'), name: 'Prize', type: 'text', content: { en: '<p>The prize</p>' }, position: { x: 40, y: 90 }, size: { width: 300, height: 60 } },
    ...Object.keys(scripts).map((label, i) => ({ id: id(`c0${i}`), name: label, type: 'button', label: { en: label }, position: { x: 40, y: 160 + i * 60 }, size: { width: 300, height: 48 } })),
  ];
  first.triggers = Object.values(scripts).map((code, i) => ({ id: id(`d0${i}`), event: { type: 'click', targetId: id(`c0${i}`) }, actions: [{ type: 'runJavaScript', code }] }));
  return c;
}

async function present(page: Page, course: any) {
  await page.goto(`/courses/${await importCourse(course)}`);
  await page.getByRole('button', { name: 'Present' }).click();
  const show = page.getByRole('dialog', { name: 'Slide show' });
  await expect(show.locator('.scormcraft-player')).toBeVisible();
  return show;
}

const click = (at: Locator | FrameLocator | Page, name: string) => at.getByRole('button', { name, exact: true }).click();

test('scripts of the course, the slide and a trigger work on the course', async ({ page }) => {
  const show = await present(page, scripted({
    Greet: 'greet("you")',
    Hide: 'course.state("Prize") === "hidden" ? course.show("Prize") : course.hide("Prize")',
    Storyline: 'var player = GetPlayer(); player.SetVar("Tries", player.GetVar("Tries") + 1); player.SetVar("Said", "try " + player.GetVar("Tries"));',
    Wrong: 'course.set("Nothing", 1)',
    Leave: 'course.goTo("Second")',
  }, 'function greet(who) { course.set("Said", "hello " + who + " on " + course.slide); }', 'course.set("Said", "opened")'));
  await expect(show.getByText('Said: opened')).toBeVisible();
  await click(show, 'Greet');
  await expect(show.getByText(/Said: hello you on /)).toBeVisible();
  await expect(show.getByText('The prize')).toBeVisible();
  await click(show, 'Hide');
  await expect(show.getByText('The prize')).toBeHidden();
  await click(show, 'Hide');
  await expect(show.getByText('The prize')).toBeVisible();
  await click(show, 'Storyline');
  await click(show, 'Storyline');
  await expect(show.getByText('Said: try 2')).toBeVisible();
  await click(show, 'Wrong');
  await expect(show.getByText('there is no variable "Nothing"')).toBeVisible();
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
  await click(show, 'Leave');
  await expect(show.getByText('2 / 3')).toBeVisible();
});

test('a script has no way out of its sandbox, and one that never ends is stopped', async ({ page }) => {
  test.slow();
  const asked: string[] = [];
  page.on('request', (r) => asked.push(r.url()));
  const show = await present(page, scripted({
    Look: `const seen = ['document', 'window', 'parent', 'localStorage'].filter((n) => typeof self[n] !== 'undefined');
      course.set('Said', self.origin + ' ' + (seen.join() || 'none'));`,
    Fetch: `fetch(${JSON.stringify('/api/v1/me')}, { credentials: 'include' }).then(() => course.set('Said', 'reached'), () => course.set('Said', 'refused'));`,
    Call: `fetch('https://elsewhere.test/leak').then(() => course.set('Said', 'got out'), () => course.set('Said', 'kept in'));`,
    Load: `try { importScripts('https://elsewhere.test/x.js'); course.set('Said', 'loaded'); } catch { course.set('Said', 'not loaded'); }`,
    Forever: 'while (true) {}',
    After: 'mine()',
  }, 'function mine() { course.set("Said", "still here"); }'));
  await click(show, 'Look');
  await expect(show.getByText('Said: null none')).toBeVisible();
  await click(show, 'Fetch');
  await expect(show.getByText('Said: refused')).toBeVisible();
  await click(show, 'Call');
  await expect(show.getByText('Said: kept in')).toBeVisible();
  await click(show, 'Load');
  await expect(show.getByText('Said: not loaded')).toBeVisible();
  expect(asked.filter((u) => u.includes('elsewhere.test'))).toEqual([]);
  await click(show, 'Forever');
  // The page goes on meanwhile.
  await show.getByRole('button', { name: /^Next/ }).click();
  await expect(show.getByText('2 / 3')).toBeVisible();
  await expect(show.getByText('a script took too long, and was stopped')).toBeVisible({ timeout: 15_000 });
  await show.getByRole('button', { name: /^(Back|Previous)/ }).first().click();
  await click(show, 'After');
  await expect(show.getByText('Said: still here')).toBeVisible();
});

test('a script can not get round the limits of its sandbox', async ({ page }) => {
  test.slow();
  const late = 'setTimeout(() => { for (;;) {} }, 50)';
  // The page's own way to send, from where the script finds it.
  const post = 'Object.getPrototypeOf(self).postMessage ?? DedicatedWorkerGlobalScope.prototype.postMessage';
  const show = await present(page, scripted({
    Late: late,
    Long: 'course.set("Said", "x".repeat(6000))',
    Forged: `const raw = ${post}; if (raw) raw.call(self, { at: 'x'.repeat(1e6), calls: [], extra: 1 }); else course.set('Said', 'no way to send');`,
    Child: 'course.set("Said", typeof Worker)',
    After: 'mine()',
  }, 'function mine() { course.set("Said", "still here"); }'));
  await click(show, 'Long');
  await expect(show.getByText("can't hold more than 5000 characters")).toBeVisible();
  await click(show, 'Child');
  await expect(show.getByText('Said: undefined')).toBeVisible();
  await click(show, 'Forged');
  await expect(show.getByText(/did something it may not, and was stopped|Said: no way to send/)).toBeVisible();
  await click(show, 'After');
  await expect(show.getByText('Said: still here')).toBeVisible();
  // Ends its turn first, and the learner goes on meanwhile.
  await click(show, 'Late');
  for (let i = 0; i < 4; i++) {
    await page.waitForTimeout(1000);
    await click(show, 'After');
  }
  await expect(show.getByText(/a script took too long, and was stopped/)).toBeVisible({ timeout: 10_000 });
});

test('a script that works in slices is stopped too, and a light one is not', async ({ page }) => {
  test.setTimeout(120_000);
  const slices = (ms: number, rest: number) => `(function f() { const t = Date.now(); while (Date.now() - t < ${ms}); setTimeout(f, ${rest}); })()`;
  const show = await present(page, scripted({ Light: `${slices(20, 80)}; course.set("Said", "light")`, Slices: slices(200, 10), After: 'mine()' }, 'function mine() { course.set("Said", "still here"); }'));
  await click(show, 'Light');
  await expect(show.getByText('Said: light')).toBeVisible();
  await page.waitForTimeout(25_000);
  await expect(show.getByText(/was stopped/)).toBeHidden();
  await click(show, 'Slices');
  await expect(show.getByText('a script kept the computer too busy, and was stopped')).toBeVisible({ timeout: 40_000 });
  await click(show, 'After');
  await expect(show.getByText('Said: still here')).toBeVisible();
});

test('only the sandbox is listened to', async ({ page }) => {
  const show = await present(page, scripted({ Go: 'course.set("Said", "asked")' }));
  await click(show, 'Go');
  await expect(show.getByText('Said: asked')).toBeVisible();
  const at = (await savedCourse(new URL(page.url()).pathname.split('/')[2])).course?.scenes[0].slides[0].id ?? id('000');
  await page.evaluate((at) => window.postMessage(JSON.stringify({ at, calls: [{ do: 'set', name: 'Said', value: 'forged' }] }), '*'), at);
  await page.waitForTimeout(500);
  await expect(show.getByText('Said: asked')).toBeVisible();
});

test('a course shared by link runs its scripts', async ({ page, browser }) => {
  await page.goto(`/courses/${await importCourse(scripted({ Go: 'f()' }, 'function f() { course.set("Said", "shared"); }'))}`);
  await page.getByRole('button', { name: 'File', exact: true }).click();
  const file = page.getByRole('dialog', { name: 'File' });
  await file.getByRole('button', { name: 'Export', exact: true }).click();
  await file.getByRole('button', { name: 'Create a link' }).click();
  const url = await file.getByRole('textbox', { name: 'Link to the course' }).inputValue();
  const visitor = await (await browser.newContext({ storageState: { cookies: [], origins: [] } })).newPage();
  await visitor.goto(url);
  await click(visitor, 'Go');
  await expect(visitor.getByText('Said: shared')).toBeVisible();
});

test('an author writes scripts in the studio', async ({ page }) => {
  const key = await importCourse(scripted({ Go: '' }));
  await page.goto(`/courses/${key}`);
  await page.getByRole('button', { name: /^More/ }).first().click();
  await page.getByRole('menuitem', { name: 'JavaScript…' }).click();
  const dialog = page.getByRole('dialog', { name: 'JavaScript' });
  await dialog.getByRole('textbox', { name: /For the whole course/ }).fill('function f() { course.set("Said", "typed"); }');
  await dialog.getByRole('textbox', { name: /For the slide/ }).fill('f()');
  await dialog.getByText('What scripts can call').click();
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
  await dialog.getByRole('button', { name: 'Done' }).click();
  await waitSaved(page);
  await page.getByRole('button', { name: 'Present' }).click();
  await expect(page.getByRole('dialog', { name: 'Slide show' }).getByText('Said: typed')).toBeVisible();
});
