import { createServer, Server } from 'http';
import { createSign, generateKeyPairSync, KeyObject, randomUUID } from 'crypto';
import { APIRequestContext, Page, request } from '@playwright/test';
import { test, expect, fixture, importCourse, sample } from './helpers';
import { BASE } from '../playwright.config';

const LTI = 'https://purl.imsglobal.org/spec/lti/claim/';
const ROLE = 'http://purl.imsglobal.org/vocab/lis/v2/membership#';
const b64 = (v: object) => Buffer.from(JSON.stringify(v)).toString('base64url');

type Key = { kid: string; privateKey: KeyObject; jwk: object };
function newKey(): Key {
  const kid = randomUUID();
  const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
  return { kid, privateKey, jwk: { ...publicKey.export({ format: 'jwk' }), kid, use: 'sig', alg: 'RS256' } };
}

/** A pretend LMS: a course page with the tool in a frame, a sign-in that
 * answers for whoever is signed in, and the keys it signs with. */
class Lms {
  server!: Server;
  at = '';
  key = newKey();
  listed = [this.key];
  user: { sub?: string; name?: string } = { sub: 'tess-7', name: 'Tess' };
  link = 'link-1';
  /** Changes a launch before it is signed. */
  tamper: (claims: any) => void = () => {};
  signWith?: Key;
  /** Runs once, as the learner is signed in. */
  meanwhile?: () => Promise<void>;
  answers: { url: string; body: string }[] = [];
  platform: any;

  async start() {
    this.server = createServer(async (req, res) => {
      const url = new URL(req.url!, this.at);
      if (url.pathname === '/keys') return res.setHeader('content-type', 'application/json').end(JSON.stringify({ keys: this.listed.map((k) => k.jwk) }));
      res.setHeader('content-type', 'text/html');
      if (url.pathname === '/auth') {
        const meanwhile = this.meanwhile;
        this.meanwhile = undefined;
        await meanwhile?.();
      }
      if (url.pathname === '/auth') return res.end(this.signIn(url.searchParams));
      const start = new URLSearchParams({ iss: this.at, login_hint: 'hint', target_link_uri: url.searchParams.get('open')!, client_id: 'tool' });
      return res.end(`<h1>Class page</h1><iframe width="1000" height="700" src="${this.platform.toolLoginUrl}?${start}"></iframe>`);
    });
    await new Promise<void>((done) => this.server.listen(0, '127.0.0.1', done));
    this.at = `http://127.0.0.1:${(this.server.address() as any).port}`;
  }

  signIn(q: URLSearchParams): string {
    expect(Object.fromEntries(q)).toMatchObject({ scope: 'openid', response_type: 'id_token', response_mode: 'form_post', prompt: 'none', client_id: 'tool', login_hint: 'hint' });
    expect(q.get('redirect_uri')).toBe(this.platform.toolLaunchUrl);
    const now = Math.floor(Date.now() / 1000);
    const claims: any = {
      iss: this.at, aud: 'tool', iat: now, exp: now + 300, nonce: q.get('nonce'), ...this.user,
      [`${LTI}version`]: '1.3.0', [`${LTI}message_type`]: 'LtiResourceLinkRequest', [`${LTI}deployment_id`]: 'd1',
      [`${LTI}resource_link`]: { id: this.link }, [`${LTI}target_link_uri`]: this.opens, [`${LTI}roles`]: [`${ROLE}Learner`],
    };
    this.tamper(claims);
    const key = this.signWith ?? this.key;
    const signed = `${b64({ alg: 'RS256', kid: key.kid, typ: 'JWT' })}.${b64(claims)}`;
    const token = `${signed}.${createSign('RSA-SHA256').update(signed).sign(key.privateKey, 'base64url')}`;
    this.answers.push({ url: q.get('redirect_uri')!, body: String(new URLSearchParams({ state: q.get('state')!, id_token: token })) });
    return `<form method="post" action="${q.get('redirect_uri')}"><input type="hidden" name="state" value="${q.get('state')}"><input type="hidden" name="id_token" value="${token}"></form><script>document.forms[0].submit()</script>`;
  }

  opens = '';
  async open(page: Page, course: string) {
    this.opens = `${BASE}/lti/course/${course}`;
    await page.goto(`${this.at}/class?open=${encodeURIComponent(this.opens)}`);
    return page.frameLocator('iframe');
  }
}

let lms: Lms;
let api: APIRequestContext;

test.beforeEach(async () => {
  const f = fixture();
  api = await request.newContext({ baseURL: `${BASE}/api/v1/tenants/${f.tenant}/`, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  lms = new Lms();
  await lms.start();
  const made = await api.post('lti-platforms', { data: { name: 'School', issuer: lms.at, clientId: 'tool', deployments: ['d1'], loginUrl: `${lms.at}/auth`, keysUrl: `${lms.at}/keys` } });
  expect(made.status(), await made.text()).toBe(201);
  lms.platform = await made.json();
});

test.afterEach(async () => {
  await api.delete(`lti-platforms/${lms.platform.id}`);
  await api.dispose();
  lms.server.closeAllConnections();
  lms.server.close();
});

/** Two slides, the second with one true-or-false question, published. */
async function published(): Promise<string> {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  const [first, second] = c.scenes;
  c.scenes = [{ ...first, slides: [first.slides[0], second.slides[1]] }];
  delete c.scenes[0].slides[0].completionRule;
  const id = await importCourse(c);
  expect((await api.put(`courses/${id}/publication`, { data: {} })).status()).toBe(200);
  return id;
}

/** What the server has for the learner in the frame. */
async function kept(page: Page): Promise<any> {
  const at = page.frames().find((f) => f.url().includes('/play/'))!.url();
  return (await page.request.get(`${at}progress`)).json();
}

test('a learner opens a course in their LMS, and comes back to where they were', async ({ page, crashes }) => {
  const id = await published();
  let course = await lms.open(page, id);
  await expect(course.getByText('1 / 2')).toBeVisible();
  await course.getByRole('button', { name: /^Next/ }).click();
  const quiz = course.getByRole('region', { name: 'Questions' });
  await quiz.getByText('False', { exact: true }).click();
  await quiz.getByRole('button', { name: 'Submit' }).click();
  await course.getByRole('alertdialog').getByRole('button', { name: 'Continue' }).click();
  await expect.poll(() => kept(page)).toMatchObject({ completed: true, passed: true, score: 100 });

  // Another day.
  course = await lms.open(page, id);
  await expect(course.getByText('2 / 2')).toBeVisible();

  // The same course on another link, someone else, and someone with no name.
  lms.link = 'link-2';
  await expect((await lms.open(page, id)).getByText('1 / 2')).toBeVisible();
  lms.link = 'link-1';
  lms.user = { sub: 'omar-1' };
  await expect((await lms.open(page, id)).getByText('1 / 2')).toBeVisible();
  lms.user = {};
  course = await lms.open(page, id);
  await course.getByRole('button', { name: /^Next/ }).click();
  await expect(course.getByText('2 / 2')).toBeVisible();
  expect(await kept(page)).toBeNull();
  expect(crashes).toEqual([]);
});

test('leaving part-way keeps the place', async ({ page }) => {
  const id = await published();
  let course = await lms.open(page, id);
  await expect(course.getByText('1 / 2')).toBeVisible();
  await course.getByRole('button', { name: /^Next/ }).click();
  await expect(course.getByText('2 / 2')).toBeVisible();
  await page.goto('about:blank');
  course = await lms.open(page, id);
  await expect(course.getByText('2 / 2')).toBeVisible();
});

test('a browser that keeps no cookie in the frame goes on in a new tab', async ({ page, context }) => {
  const id = await published();
  // Playwright can't intercept what a redirect leads to, so the LMS does it.
  lms.meanwhile = () => context.clearCookies({ name: /^scormcraft_lti_/ });
  const frame = await lms.open(page, id);
  const [tab] = await Promise.all([context.waitForEvent('page'), frame.getByRole('link', { name: 'Open the course in a new tab' }).click()]);
  await expect(tab.getByText('1 / 2')).toBeVisible();
  expect(new URL(tab.url()).pathname).toMatch(/^\/play\/[\w-]+\/$/);
});

test('an LMS may change its keys, but no one else’s will do', async ({ page }) => {
  const id = await published();
  lms.signWith = { ...newKey(), kid: lms.key.kid };
  await expect((await lms.open(page, id)).getByText('signature is wrong')).toBeVisible();

  // A launch with a changed learner, a used one, and one for another tool.
  lms.signWith = undefined;
  await expect((await lms.open(page, id)).getByText('1 / 2')).toBeVisible();
  const used = lms.answers.at(-1)!;
  const again = await page.request.post(used.url, { data: used.body, headers: { 'content-type': 'application/x-www-form-urlencoded' }, maxRedirects: 0 });
  expect(again.status()).toBe(400);
  lms.tamper = (c) => { c.aud = 'another'; };
  await expect((await lms.open(page, id)).getByText('meant for another tool')).toBeVisible();
  lms.tamper = (c) => { c.nonce = 'another'; };
  await expect((await lms.open(page, id)).getByText('doesn\'t answer this sign-in')).toBeVisible();
  lms.tamper = () => {};

  // Not published any more.
  expect((await api.delete(`courses/${id}/publication`)).status()).toBe(204);
  await expect((await lms.open(page, id)).getByRole('heading', { name: 'This course isn’t published' })).toBeVisible();
});

test('new keys are fetched when a launch is signed with one', async ({ page }) => {
  test.setTimeout(90_000);
  const id = await published();
  await expect((await lms.open(page, id)).getByText('1 / 2')).toBeVisible();
  lms.key = newKey();
  lms.listed.push(lms.key);
  // Keys aren't fetched twice in twenty seconds, whoever asks.
  await expect((await lms.open(page, id)).getByText('a key the LMS doesn\'t list')).toBeVisible();
  await page.waitForTimeout(20_500);
  await expect((await lms.open(page, id)).getByText('1 / 2')).toBeVisible();
});

test('an LMS is connected from the studio, and a course linked to it', async ({ page }) => {
  const id = await published();
  await api.delete(`lti-platforms/${lms.platform.id}`);
  await page.goto('/');
  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('menuitem', { name: 'LMS connections' }).click();
  await page.getByRole('textbox', { name: 'Name of the LMS' }).fill('Night school');
  await page.getByRole('button', { name: 'Add an LMS' }).click();
  const card = page.getByRole('region', { name: 'Night school' });
  await expect(card.getByText('Not finished')).toBeVisible();
  lms.platform = {
    toolLoginUrl: await card.getByRole('textbox', { name: 'Login initiation URL' }).inputValue(),
    toolLaunchUrl: await card.getByRole('textbox', { name: 'Redirect URL' }).inputValue(),
  };
  lms.platform.id = lms.platform.toolLoginUrl.split('/').at(-2);
  await card.getByRole('textbox', { name: 'Issuer (platform ID)' }).fill(lms.at);
  await card.getByRole('textbox', { name: 'Client ID' }).fill('tool');
  await card.getByRole('textbox', { name: 'Authentication request URL' }).fill('nonsense');
  await card.getByRole('textbox', { name: 'The LMS\'s public keyset URL' }).fill(`${lms.at}/keys`);
  await card.getByRole('textbox', { name: 'Deployment IDs' }).fill('d1\n\nd2');
  await card.getByRole('button', { name: 'Save' }).click();
  await expect(card.getByText('must be a full https:// address')).toBeVisible();
  await card.getByRole('textbox', { name: 'Authentication request URL' }).fill(`${lms.at}/auth`);
  await card.getByRole('button', { name: 'Save' }).click();
  await expect(card.getByText('Ready')).toBeVisible();
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT, fullPage: true });

  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'File', exact: true }).click();
  await page.getByRole('dialog', { name: 'File' }).getByRole('button', { name: 'Export', exact: true }).click();
  await expect(page.getByRole('textbox', { name: 'Link for your LMS' })).toHaveValue(`${BASE}/lti/course/${id}`);
  await expect((await lms.open(page, id)).getByText('1 / 2')).toBeVisible();

  await page.goto('/lms');
  await card.getByRole('button', { name: 'Disconnect…' }).click();
  await card.getByRole('button', { name: /^Disconnect Night school/ }).click();
  await expect(card).toHaveCount(0);
});
