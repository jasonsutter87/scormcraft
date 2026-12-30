import { test, expect, greeting, importCourse, sample, fixture, patiently } from './helpers';
import { request, Page } from '@playwright/test';
import { execFileSync } from 'child_process';
import { mkdtempSync, readFileSync, writeFileSync, existsSync } from 'fs';
import { tmpdir } from 'os';
import { join, extname } from 'path';
import { BASE } from '../playwright.config';

const TYPES: Record<string, string> = {
  '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css', '.json': 'application/json',
};

/** Export `id` as an xAPI package and unzip it. Returns the folder. */
async function exportXapi(id: string): Promise<string> {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  const r = await patiently(() => api.get(`/api/v1/tenants/${f.tenant}/courses/${id}/export?format=xapi`));
  expect(r.ok(), await r.text()).toBeTruthy();
  const dir = mkdtempSync(join(tmpdir(), 'scormcraft-xapi-'));
  writeFileSync(join(dir, 'pkg.zip'), await r.body());
  execFileSync('unzip', ['-q', join(dir, 'pkg.zip'), '-d', join(dir, 'pkg')]);
  await api.dispose();
  return join(dir, 'pkg');
}

type Lrs = { statements: any[]; state: string | null; puts: number };

/** Serve the package from a pretend LMS, and stand in for its LRS. */
async function launch(page: Page, pkg: string, lrs: Lrs, params: Record<string, string | null> = {}) {
  await page.route('https://lms.test/**', (route) => {
    const path = decodeURIComponent(new URL(route.request().url()).pathname.replace(/^\/pkg\//, ''));
    const file = join(pkg, path);
    if (!existsSync(file)) return route.fulfill({ status: 404 });
    return route.fulfill({ status: 200, body: readFileSync(file), contentType: TYPES[extname(file)] ?? 'application/octet-stream' });
  });
  await page.route('https://lrs.test/**', async (route) => {
    const req = route.request();
    const headers = { 'access-control-allow-origin': 'https://lms.test', 'access-control-allow-headers': '*', 'access-control-allow-methods': '*' };
    if (req.method() === 'OPTIONS') return route.fulfill({ status: 204, headers });
    expect(req.headers()['authorization']).toBe('Basic dGVzdDp0ZXN0');
    expect(req.headers()['x-experience-api-version']).toBe('1.0.3');
    const url = new URL(req.url());
    if (url.pathname === '/xapi/statements') {
      lrs.statements.push(...JSON.parse(req.postData() ?? '[]'));
      return route.fulfill({ status: 200, headers, contentType: 'application/json', body: '[]' });
    }
    if (url.pathname === '/xapi/activities/state') {
      expect(url.searchParams.get('stateId')).toBe('scormcraft-resume');
      const agent = JSON.parse(url.searchParams.get('agent')!);
      expect(agent.mbox ?? agent.account?.name).toMatch(/^(mailto:tess@example\.com|tess-7)$/);
      if (req.method() === 'GET') {
        return lrs.state === null ? route.fulfill({ status: 404, headers }) : route.fulfill({ status: 200, headers, body: lrs.state });
      }
      lrs.state = req.postData();
      lrs.puts += 1;
      return route.fulfill({ status: 204, headers });
    }
    return route.fulfill({ status: 404, headers });
  });
  const q = new URLSearchParams({
    endpoint: 'https://lrs.test/xapi/',
    auth: 'Basic dGVzdDp0ZXN0',
    actor: JSON.stringify({ mbox: 'mailto:tess@example.com', name: 'Tess Tester' }),
    activity_id: 'urn:scormcraft:course:test',
    registration: '760e3480-ba55-4991-94b0-01820dbd23a2',
  });
  for (const [k, v] of Object.entries(params)) {
    if (v === null) q.delete(k);
    else q.set(k, v);
  }
  await page.goto(`https://lms.test/pkg/index.html?${q}`);
}

const verbs = (lrs: Lrs) => lrs.statements.map((s) => s.verb.display['en-US']);

test('an xAPI package reports to the LRS it was launched with, and resumes from it', async ({ page }) => {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  const pkg = await exportXapi(await importCourse(c));
  expect(readFileSync(join(pkg, 'tincan.xml'), 'utf8')).toContain('<launch lang="en">index.html</launch>');

  const lrs: Lrs = { statements: [], state: null, puts: 0 };
  await launch(page, pkg, lrs);
  await expect(page.getByText('1 / 12')).toBeVisible();
  await expect.poll(() => verbs(lrs)).toEqual(expect.arrayContaining(['initialized', 'experienced']));
  const first = lrs.statements.find((s) => s.verb.display['en-US'] === 'experienced');
  expect(first.actor.name).toBe('Tess Tester');
  expect(first.object.id).toMatch(/^urn:scormcraft:course:test\/slides\//);
  expect(first.context.registration).toBe('760e3480-ba55-4991-94b0-01820dbd23a2');

  await page.getByRole('button', { name: /^Next/ }).click();
  await expect(page.getByText('2 / 12')).toBeVisible();
  await expect.poll(() => verbs(lrs).filter((v) => v === 'experienced').length).toBe(2);
  await expect.poll(() => lrs.puts).toBeGreaterThan(0);

  // Launched again, the learner is back on slide 2.
  const again = await page.context().newPage();
  const second: Lrs = { statements: [], state: lrs.state, puts: 0 };
  await launch(again, pkg, second);
  await expect(again.getByText('2 / 12')).toBeVisible();
});

test('the course greets the learner its launch names', async ({ page }) => {
  const pkg = await exportXapi(await importCourse(greeting()));
  await launch(page, pkg, { statements: [], state: null, puts: 0 });
  await expect(page.getByText('Hello Tess, or Tess Tester')).toBeVisible();
});

test('an LMS that launches with an older Tin Can actor and no activity id still gets statements an LRS accepts', async ({ page }) => {
  // As some LMSes do: every actor field in an array, the account in Tin Can's
  // names, and the activity left to the package's tincan.xml.
  const id = await importCourse(sample('customer-service'));
  const pkg = await exportXapi(id);
  const declared = readFileSync(join(pkg, 'tincan.xml'), 'utf8').match(/<activity id="([^"]+)"/)![1];
  const lrs: Lrs = { statements: [], state: null, puts: 0 };
  await launch(page, pkg, lrs, {
    activity_id: null,
    actor: JSON.stringify({ name: ['Tess Tester'], account: [{ accountServiceHomePage: 'https://lms.test', accountName: 'tess-7' }] }),
  });
  await expect(page.getByText('1 / 12')).toBeVisible();
  await expect.poll(() => verbs(lrs)).toEqual(expect.arrayContaining(['initialized']));
  const first = lrs.statements[0];
  expect(first.actor).toEqual({ objectType: 'Agent', name: 'Tess Tester', account: { homePage: 'https://lms.test', name: 'tess-7' } });
  expect(lrs.statements.find((s) => s.verb.display['en-US'] === 'initialized').object.id).toBe(declared);
});

test('an answered question reaches the LRS as a cmi.interaction, and a return visit is a resume', async ({ page }) => {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  c.scenes[1].locked = false;
  const pkg = await exportXapi(await importCourse(c));
  const lrs: Lrs = { statements: [], state: null, puts: 0 };
  await launch(page, pkg, lrs);
  await expect(page.getByText('1 / 12')).toBeVisible();
  for (let i = 2; i <= 9; i++) {
    await page.getByRole('button', { name: /^Next/ }).click();
    await expect(page.getByText(`${i} / 12`)).toBeVisible();
  }
  const quiz = page.getByRole('region', { name: 'Questions' });
  await quiz.getByText('False', { exact: true }).click();
  await quiz.getByRole('button', { name: 'Submit' }).click();
  await expect.poll(() => verbs(lrs)).toContain('answered');
  const answered = lrs.statements.find((s) => s.verb.display['en-US'] === 'answered');
  expect(answered.verb.id).toBe('http://adlnet.gov/expapi/verbs/answered');
  expect(answered.object.id).toBe('urn:scormcraft:course:test/questions/3eb7ef0e-7990-5db6-8023-68141cba494e');
  expect(answered.object.definition.type).toBe('http://adlnet.gov/expapi/activities/cmi.interaction');
  expect(answered.object.definition.interactionType).toBe('true-false');
  expect(answered.object.definition.correctResponsesPattern).toEqual(['false']);
  expect(answered.result).toMatchObject({ success: true, response: 'false', score: { raw: 10, max: 10, scaled: 1 } });
  expect(answered.context.contextActivities.parent[0].id).toBe('urn:scormcraft:course:test');
  await expect.poll(() => lrs.puts).toBeGreaterThan(0);

  const again = await page.context().newPage();
  const second: Lrs = { statements: [], state: lrs.state, puts: 0 };
  await launch(again, pkg, second);
  await expect(again.getByText('9 / 12')).toBeVisible();
  await expect.poll(() => verbs(second)).toEqual(expect.arrayContaining(['initialized', 'resumed']));
});
