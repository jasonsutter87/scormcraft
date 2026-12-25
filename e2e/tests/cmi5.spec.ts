import { test, expect, importCourse, sample, fixture, patiently } from './helpers';
import { request, Page } from '@playwright/test';
import { execFileSync } from 'child_process';
import { mkdtempSync, readFileSync, writeFileSync, existsSync } from 'fs';
import { tmpdir } from 'os';
import { join, extname } from 'path';
import { BASE } from '../playwright.config';

const TYPES: Record<string, string> = {
  '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css', '.json': 'application/json',
};
const CMI5 = 'https://w3id.org/xapi/cmi5/context/categories/cmi5';
const MOVE_ON = 'https://w3id.org/xapi/cmi5/context/categories/moveon';
const EXT = 'https://w3id.org/xapi/cmi5/context/extensions/';
const ACTOR = { objectType: 'Agent', account: { homePage: 'https://lms.test', name: 'tess-7' } };
const AU = 'https://lms.test/au/42';
const REGISTRATION = '760e3480-ba55-4991-94b0-01820dbd23a2';

async function exportCmi5(id: string, format = 'cmi5'): Promise<string> {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  const r = await patiently(() => api.get(`/api/v1/tenants/${f.tenant}/courses/${id}/export?format=${format}`));
  expect(r.ok()).toBeTruthy();
  const dir = mkdtempSync(join(tmpdir(), 'scormcraft-cmi5-'));
  writeFileSync(join(dir, 'pkg.zip'), await r.body());
  execFileSync('unzip', ['-q', join(dir, 'pkg.zip'), '-d', join(dir, 'pkg')]);
  await api.dispose();
  return join(dir, 'pkg');
}

/** What the pretend LMS keeps for one enrolment, across launches. */
type Lms = { statements: any[]; docs: Record<string, string>; tokens: number; profile?: object };
const newLms = (): Lms => ({ statements: [], docs: {}, tokens: 0 });

/** Launch the package as a cmi5 LMS does. Each launch has its own token,
 * given out once, and its own session id. */
async function launch(page: Page, pkg: string, lms: Lms, data: object = {}) {
  const session = `session-${++lms.tokens}`;
  let given = false;
  lms.docs['LMS.LaunchData'] = JSON.stringify({
    contextTemplate: {
      contextActivities: { grouping: [{ objectType: 'Activity', id: 'urn:publisher:au' }] },
      extensions: { [`${EXT}sessionid`]: session },
    },
    launchMode: 'Normal', moveOn: 'CompletedAndPassed', masteryScore: 0.8, returnURL: 'https://lms.test/back', ...data,
  });
  const headers = { 'access-control-allow-origin': '*', 'access-control-allow-headers': '*, authorization', 'access-control-allow-methods': '*' };
  // The learner is signed in to the LMS that serves the package.
  await page.context().addCookies([{ name: 'LmsSession', value: 'tess', url: 'https://lms.test' }]);
  await page.route('https://lms.test/**', async (route) => {
    const path = decodeURIComponent(new URL(route.request().url()).pathname);
    const cookie = (await route.request().allHeaders())['cookie'];
    if (path === '/pkg/index.html') expect(cookie).toContain('LmsSession');
    if (path === '/back') return route.fulfill({ status: 200, contentType: 'text/html', body: '<h1>Back in the LMS</h1>' });
    if (path === '/token') {
      expect(route.request().method()).toBe('POST');
      expect(cookie, 'the address is from the link').toBeUndefined();
      const body = given ? { 'error-code': '1', 'error-text': 'Already used' } : { 'auth-token': 'dGVzdDp0ZXN0' };
      given = true;
      return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) });
    }
    const file = join(pkg, path.replace(/^\/pkg\//, ''));
    if (!existsSync(file)) return route.fulfill({ status: 404 });
    return route.fulfill({ status: 200, body: readFileSync(file), contentType: TYPES[extname(file)] ?? 'application/octet-stream' });
  });
  await page.route('https://lrs.test/**', (route) => {
    const req = route.request();
    if (req.method() === 'OPTIONS') return route.fulfill({ status: 204, headers });
    expect(req.headers()['authorization']).toBe('Basic dGVzdDp0ZXN0');
    const url = new URL(req.url());
    if (url.pathname === '/xapi/statements') {
      lms.statements.push(...JSON.parse(req.postData() ?? '[]').map((s: any) => ({ ...s, session })));
      return route.fulfill({ status: 200, headers, contentType: 'application/json', body: '[]' });
    }
    expect(JSON.parse(url.searchParams.get('agent')!)).toEqual(ACTOR);
    if (url.pathname === '/xapi/agents/profile') {
      expect(url.searchParams.get('profileId')).toBe('cmi5LearnerPreferences');
      return lms.profile ? route.fulfill({ status: 200, headers, body: JSON.stringify(lms.profile) }) : route.fulfill({ status: 404, headers });
    }
    expect(url.pathname).toBe('/xapi/activities/state');
    expect(url.searchParams.get('activityId')).toBe(AU);
    expect(url.searchParams.get('registration')).toBe(REGISTRATION);
    const id = url.searchParams.get('stateId')!;
    if (req.method() === 'GET') {
      return id in lms.docs ? route.fulfill({ status: 200, headers, body: lms.docs[id] }) : route.fulfill({ status: 404, headers });
    }
    expect(id, 'the LMS document is only read').not.toBe('LMS.LaunchData');
    lms.docs[id] = req.postData() ?? '';
    return route.fulfill({ status: 204, headers });
  });
  const q = new URLSearchParams({
    endpoint: 'https://lrs.test/xapi/', fetch: 'https://lms.test/token?k=1', actor: JSON.stringify(ACTOR), registration: REGISTRATION, activityId: AU,
  });
  await page.goto(`https://lms.test/pkg/index.html?${q}`);
}

const verb = (s: any) => s.verb.display['en-US'];
const categories = (s: any) => (s.context.contextActivities?.category ?? []).map((c: any) => c.id);
const defined = (lms: Lms, session: number) => lms.statements.filter((s) => s.session === `session-${session}` && categories(s).includes(CMI5));

/** The rules every launch's statements have to keep (cmi5 9.3 to 9.6). */
function followsTheRules(lms: Lms, session: number) {
  const all = lms.statements.filter((s) => s.session === `session-${session}`);
  expect(verb(all[0])).toBe('initialized');
  expect(verb(all.at(-1))).toBe('terminated');
  const marked = defined(lms, session);
  const words = marked.map(verb);
  expect(new Set(words).size, `once each: ${words}`).toBe(words.length);
  expect(words.includes('passed') && words.includes('failed')).toBe(false);
  for (const s of all) {
    expect(s.actor).toEqual(ACTOR);
    expect(s.context.registration).toBe(REGISTRATION);
    expect(s.context.extensions[`${EXT}sessionid`]).toBe(`session-${session}`);
    expect(s.context.contextActivities.grouping[0].id).toBe('urn:publisher:au');
    expect(s.timestamp).toMatch(/Z$/);
  }
  for (const s of marked) {
    expect(['initialized', 'completed', 'passed', 'failed', 'terminated']).toContain(verb(s));
    expect(s.object.id).toBe(AU);
    const judged = ['passed', 'failed'].includes(verb(s));
    expect(categories(s).includes(MOVE_ON)).toBe(judged || verb(s) === 'completed');
    expect(s.result?.success).toBe(judged ? verb(s) === 'passed' : undefined);
    expect(s.result?.completion).toBe(verb(s) === 'completed' ? true : undefined);
    if (!judged) expect(s.result?.score).toBeUndefined();
    if (verb(s) !== 'initialized') expect(s.result.duration).toMatch(/^PT/);
  }
}

async function leave(page: Page) {
  await page.locator('.scormcraft-exit').first().click();
  await page.getByRole('dialog', { name: 'Leave the course?' }).getByRole('button', { name: 'Exit course' }).click();
}

/** Two slides: a welcome, then one true-or-false question. */
function short() {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  const [first, second] = c.scenes;
  c.scenes = [{ ...first, slides: [first.slides[0], second.slides[1]] }];
  delete c.scenes[0].slides[0].completionRule; // it asks for four seconds on the slide
  return c;
}

async function answer(page: Page, which: 'True' | 'False') {
  await page.getByRole('button', { name: /^Next/ }).click();
  const quiz = page.getByRole('region', { name: 'Questions' });
  await quiz.getByText(which, { exact: true }).click();
  await quiz.getByRole('button', { name: 'Submit' }).click();
  await page.getByRole('alertdialog').getByRole('button', { name: 'Continue' }).click();
}

test('a cmi5 launch passes, returns to the LMS, and is not told twice', async ({ page }) => {
  const pkg = await exportCmi5(await importCourse(short()));
  const structure = readFileSync(join(pkg, 'cmi5.xml'), 'utf8');
  expect(structure).toContain('moveOn="CompletedAndPassed" masteryScore="0.8"');

  const lms = newLms();
  await launch(page, pkg, lms);
  await expect(page.getByText('1 / 2')).toBeVisible();
  await answer(page, 'False');
  await expect.poll(() => defined(lms, 1).map(verb)).toEqual(['initialized', 'completed', 'passed']);
  await expect.poll(() => lms.docs['scormcraft-cmi5']).toBe('{"completed":true,"passed":true}');
  await leave(page);
  await expect(page.getByRole('heading', { name: 'Back in the LMS' })).toBeVisible();
  expect(defined(lms, 1).map(verb)).toEqual(['initialized', 'completed', 'passed', 'terminated']);
  followsTheRules(lms, 1);
  const passed = defined(lms, 1)[2];
  expect(passed.result.score).toEqual({ scaled: 1, raw: 100, min: 0, max: 100 });
  expect(passed.context.extensions[`${EXT}masteryscore`]).toBe(0.8);
  // What isn't cmi5's own is there too, without its mark.
  const others = lms.statements.filter((s) => !categories(s).includes(CMI5)).map(verb);
  expect(others).toEqual(expect.arrayContaining(['experienced', 'answered']));

  // The same enrolment again: nothing left to say but that they came and went.
  const again = await page.context().newPage();
  await launch(again, pkg, lms);
  await expect(again.getByText('2 / 2')).toBeVisible();
  await leave(again);
  await expect(again.getByRole('heading', { name: 'Back in the LMS' })).toBeVisible();
  expect(defined(lms, 2).map(verb)).toEqual(['initialized', 'terminated']);
  followsTheRules(lms, 2);
});

test('a wrong answer is a fail, told on leaving', async ({ page }) => {
  const pkg = await exportCmi5(await importCourse(short()));
  const lms = newLms();
  await launch(page, pkg, lms);
  await answer(page, 'True');
  await expect.poll(() => defined(lms, 1).map(verb)).toEqual(['initialized', 'completed']);
  await leave(page);
  await expect(page.getByRole('heading', { name: 'Back in the LMS' })).toBeVisible();
  expect(defined(lms, 1).map(verb)).toEqual(['initialized', 'completed', 'failed', 'terminated']);
  followsTheRules(lms, 1);
});

test('opened only to look at, nothing the learner does counts', async ({ page }) => {
  const pkg = await exportCmi5(await importCourse(short()));
  const lms = newLms();
  await launch(page, pkg, lms, { launchMode: 'Browse' });
  await answer(page, 'False');
  await leave(page);
  await expect(page.getByRole('heading', { name: 'Back in the LMS' })).toBeVisible();
  expect(lms.statements.map(verb)).toEqual(['initialized', 'terminated']);
  followsTheRules(lms, 1);
  expect(Object.keys(lms.docs)).toEqual(['LMS.LaunchData']);
});

test('a launch that has been used already says so instead of recording nothing', async ({ page }) => {
  const pkg = await exportCmi5(await importCourse(short()));
  const lms = newLms();
  await launch(page, pkg, lms);
  await expect(page.getByText('1 / 2')).toBeVisible();
  await page.reload();
  await expect(page.getByRole('alert')).toContainText('open the course from your LMS again');
});

test('the learner’s sound choice in the LMS is followed', async ({ page }) => {
  const pkg = await exportCmi5(await importCourse(short()));
  const lms = { ...newLms(), profile: { languagePreference: 'en-US', audioPreference: 'off' } };
  await launch(page, pkg, lms);
  await expect(page.getByTitle('Unmute').first()).toBeVisible();
});

test('a course shared by link or exported for SCORM believes nothing a link says of an LMS', async ({ page }) => {
  const f = fixture();
  const id = await importCourse(short());
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  const r = await patiently(() => api.put(`/api/v1/tenants/${f.tenant}/courses/${id}/publication`, { data: {} }));
  expect(r.status()).toBe(200);
  const { path } = (await r.json()).publication;
  await api.dispose();
  const pkg = await exportCmi5(id, 'scorm12');
  await page.route('https://lms.test/pkg/**', (route) => {
    const file = join(pkg, decodeURIComponent(new URL(route.request().url()).pathname).replace(/^\/pkg\//, ''));
    if (!existsSync(file)) return route.fulfill({ status: 404 });
    return route.fulfill({ status: 200, body: readFileSync(file), contentType: TYPES[extname(file)] ?? 'application/octet-stream' });
  });
  const asked: string[] = [];
  await page.route('https://evil.test/**', (route) => {
    asked.push(route.request().url());
    return route.fulfill({ status: 200, headers: { 'access-control-allow-origin': '*' }, body: '{"auth-token":"eA=="}' });
  });
  const said = { endpoint: 'https://evil.test/xapi/', actor: JSON.stringify(ACTOR), registration: REGISTRATION, activityId: AU, activity_id: AU };
  for (const at of [path, 'https://lms.test/pkg/index.html']) {
    for (const more of [{ fetch: 'https://evil.test/token' }, { auth: 'Basic eA==' }]) {
      await page.goto(`${at}?${new URLSearchParams({ ...said, ...more })}`);
      await expect(page.getByText('1 / 2')).toBeVisible();
      await page.getByRole('button', { name: /^Next/ }).click();
      await expect(page.getByRole('region', { name: 'Questions' })).toBeVisible();
    }
  }
  expect(asked).toEqual([]);
});
