import { createServer, Server } from 'http';
import { createPublicKey, createSign, createVerify, generateKeyPairSync, KeyObject, randomUUID } from 'crypto';
import { APIRequestContext, FrameLocator, Page, request } from '@playwright/test';
import { test, expect, fixture, greeting, importCourse, sample, patiently } from './helpers';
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
  /** What was sent to the gradebook, and who is in the class. */
  scores: any[] = [];
  members: object[] = [];
  /** The answers to a teacher picking a course. */
  picked: any[] = [];
  /** Why this server was refused an access token. */
  refused: unknown;

  /** What the claims of a token say, once it checks against a key the tool lists. */
  async signed(token: string): Promise<any> {
    const [head, claims, signature] = token.split('.');
    const read = (part: string) => JSON.parse(Buffer.from(part, 'base64url').toString());
    const { keys } = await (await fetch(this.platform.toolKeysUrl)).json();
    const jwk = keys.find((k: any) => k.kid === read(head).kid);
    expect(createVerify('RSA-SHA256').update(`${head}.${claims}`).verify(createPublicKey({ key: jwk, format: 'jwk' }), signature, 'base64url')).toBe(true);
    return read(claims);
  }

  /** An access token, for a request signed with a key the tool lists. */
  async letIn(form: URLSearchParams): Promise<object> {
    expect(await this.signed(form.get('client_assertion')!)).toMatchObject({ iss: 'tool', sub: 'tool', aud: `${this.at}/token` });
    expect(form.get('client_assertion_type')).toBe('urn:ietf:params:oauth:client-assertion-type:jwt-bearer');
    return { access_token: `for ${form.get('scope')!.split('/').pop()}`.replace(' ', '-'), token_type: 'bearer', expires_in: 3600 };
  }

  async service(path: string, auth: string | undefined, body: string): Promise<[number, object]> {
    if (path === '/token') {
      try {
        return [200, await this.letIn(new URLSearchParams(body))];
      } catch (e) {
        this.refused = e;
        return [400, {}];
      }
    }
    if (path === '/column/scores' && auth === 'Bearer for-score') return [200, this.scores.push(JSON.parse(body)) && {}];
    if (path === '/members' && auth === 'Bearer for-contextmembership.readonly') return [200, { members: this.members }];
    return [401, {}];
  }

  async start() {
    this.server = createServer(async (req, res) => {
      const url = new URL(req.url!, this.at);
      if (url.pathname === '/keys') return res.setHeader('content-type', 'application/json').end(JSON.stringify({ keys: this.listed.map((k) => k.jwk) }));
      if (['/token', '/column/scores', '/members'].includes(url.pathname)) {
        let body = '';
        for await (const chunk of req) body += chunk;
        const [status, answer] = await this.service(url.pathname, req.headers.authorization, body);
        res.statusCode = status;
        return res.setHeader('content-type', 'application/json').end(JSON.stringify(answer));
      }
      res.setHeader('content-type', 'text/html');
      if (url.pathname === '/picked') {
        let body = '';
        for await (const chunk of req) body += chunk;
        this.picked.push(await this.signed(new URLSearchParams(body).get('JWT')!).catch((e) => ({ error: String(e) })));
        return res.end('<p>Back in the LMS</p>');
      }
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
  expect((await patiently(() => api.put(`courses/${id}/publication`, { data: {} }))).status()).toBe(200);
  return id;
}

/** Go to the question and answer it. */
async function answer(course: FrameLocator, choice: 'True' | 'False') {
  await course.getByRole('button', { name: /^Next/ }).click();
  const quiz = course.getByRole('region', { name: 'Questions' });
  await quiz.getByText(choice, { exact: true }).click();
  await quiz.getByRole('button', { name: 'Submit' }).click();
  await course.getByRole('alertdialog').getByRole('button', { name: 'Continue' }).click();
}

/** What the server has for the learner in the frame. */
async function kept(page: Page): Promise<any> {
  const at = page.frames().find((f) => f.url().includes('/play/'))!.url();
  return (await page.request.get(`${at}progress`)).json();
}

test('a course from an LMS greets the learner by name, and one shared by link does not know it', async ({ page }) => {
  const id = await importCourse(greeting());
  const shared = await patiently(() => api.put(`courses/${id}/publication`, { data: {} }));
  expect(shared.status()).toBe(200);
  const course = await lms.open(page, id);
  await expect(course.getByText('Hello Tess, or Tess')).toBeVisible();
  await page.goto((await shared.json()).publication.path);
  await expect(page.getByText('Hello friend, or someone').or(page.frameLocator('iframe').getByText('Hello friend, or someone'))).toBeVisible();
});

test('a learner opens a course in their LMS, and comes back to where they were', async ({ page, crashes }) => {
  const id = await published();
  let course = await lms.open(page, id);
  await expect(course.getByText('1 / 2')).toBeVisible();
  await answer(course, 'False');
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
  expect((await kept(page)).state).toBeUndefined();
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

test('a finished learner’s score reaches the gradebook, and the class shows it', async ({ page, crashes }) => {
  const id = await published();
  lms.tamper = (c) => {
    c['https://purl.imsglobal.org/spec/lti-ags/claim/endpoint'] = { scope: ['https://purl.imsglobal.org/spec/lti-ags/scope/score'], lineitem: `${lms.at}/column` };
    c['https://purl.imsglobal.org/spec/lti-nrps/claim/namesroleservice'] = { context_memberships_url: `${lms.at}/members`, service_versions: ['2.0'] };
    c[`${LTI}context`] = { id: 'c1', title: 'Night class' };
  };
  lms.members = [
    { user_id: 'tess-7', name: 'Tess', roles: [`${ROLE}Learner`], status: 'Active' },
    { user_id: 'omar-1', name: 'Omar', roles: [`${ROLE}Learner`], status: 'Active' },
    { user_id: 'head-1', name: 'Ms Head', roles: [`${ROLE}Instructor`], status: 'Active' },
  ];
  await answer(await lms.open(page, id), 'False');
  await expect.poll(() => kept(page)).toMatchObject({ completed: true });

  // Finished before the LMS let this server in: it waits, and the page says so.
  await page.goto('/lms');
  const card = page.getByRole('region', { name: 'School' });
  const count = card.getByRole('button', { name: /^1 started, 1 finished, Night class/ });
  await count.click();
  await expect(card.getByText('Fill in the access token URL to send grades')).toBeVisible();
  await expect(card.getByRole('row', { name: 'Tess Finished 100% Waiting to be sent' })).toBeVisible();
  await expect(card.getByRole('row')).toHaveCount(2);
  expect(lms.scores).toEqual([]);

  await card.getByRole('textbox', { name: /^Access token URL/ }).fill(`${lms.at}/token`);
  await card.getByRole('button', { name: 'Save' }).click();
  await expect(card.getByText('Saved.')).toBeVisible();
  await expect.poll(() => lms.scores, { timeout: 10_000 }).toMatchObject([{ userId: 'tess-7', scoreGiven: 100, scoreMaximum: 100, activityProgress: 'Completed', gradingProgress: 'FullyGraded' }]);
  expect(lms.refused).toBeUndefined();

  await page.reload();
  await count.click();
  await expect(card.getByRole('row', { name: 'Tess Finished 100% Sent' })).toBeVisible();
  await expect(card.getByRole('row', { name: 'Omar Not started' })).toBeVisible();
  await expect(card.getByText('Ms Head')).toHaveCount(0);
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT, fullPage: true });

  // Someone else, whose score goes as soon as they finish.
  lms.user = { sub: 'omar-1', name: 'Omar' };
  await answer(await lms.open(page, id), 'True');
  await expect.poll(() => lms.scores, { timeout: 10_000 }).toHaveLength(2);
  expect(lms.scores[1]).toMatchObject({ userId: 'omar-1', scoreGiven: 0 });
  expect(crashes).toEqual([]);
});

test('a teacher picks a course from inside the LMS', async ({ page, crashes }) => {
  const DL = 'https://purl.imsglobal.org/spec/lti-dl/claim/';
  const quiz = await published();
  const plain = sample('customer-service');
  plain.metadata.title.en = 'No <b>questions</b> & "quotes"';
  plain.scenes = [{ ...plain.scenes[0], slides: [plain.scenes[0].slides[0]] }];
  delete plain.scenes[0].slides[0].completionRule;
  const read = await importCourse(plain);
  expect((await patiently(() => api.put(`courses/${read}/publication`, { data: {} }))).status()).toBe(200);
  const title = (await (await api.get(`courses/${quiz}`)).json()).course.metadata.title.en;

  let roles = [`${ROLE}Instructor`];
  const asLearner = lms.tamper;
  const picking = (c: any) => {
    for (const gone of ['resource_link', 'target_link_uri']) delete c[LTI + gone];
    c[`${LTI}message_type`] = 'LtiDeepLinkingRequest';
    c[`${LTI}roles`] = roles;
    c[`${DL}deep_linking_settings`] = { deep_link_return_url: `${lms.at}/picked`, accept_types: ['ltiResourceLink'], accept_presentation_document_targets: ['iframe'], accept_lineitem: true, data: 'keep & return' };
  };
  lms.tamper = picking;
  let frame = await lms.open(page, quiz);
  await expect(frame.getByRole('heading', { name: 'Add a course' })).toBeVisible();
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
  // Other tests' courses are listed too, some under the same title.
  await frame.locator('li', { has: page.locator(`[id="name-${quiz}"]`) }).getByRole('button', { name: `Add ${title}` }).click();
  await expect(frame.getByText('Back in the LMS')).toBeVisible();
  expect(lms.picked[0]).toMatchObject({ iss: 'tool', aud: lms.at, [`${LTI}message_type`]: 'LtiDeepLinkingResponse', [`${LTI}deployment_id`]: 'd1', [`${DL}data`]: 'keep & return' });
  const [item] = lms.picked[0][`${DL}content_items`];
  expect(item).toEqual({ type: 'ltiResourceLink', title, url: `${BASE}/lti/course/${quiz}`, lineItem: { scoreMaximum: 100, label: title } });

  // One that scores nothing gets no column, and its title is only text.
  frame = await lms.open(page, quiz);
  await frame.locator('li', { has: page.locator(`[id="name-${read}"]`) }).getByRole('button', { name: 'Add No <b>questions</b> & "quotes"' }).click();
  await expect(frame.getByText('Back in the LMS')).toBeVisible();
  expect(lms.picked[1][`${DL}content_items`]).toEqual([{ type: 'ltiResourceLink', title: 'No <b>questions</b> & "quotes"', url: `${BASE}/lti/course/${read}` }]);

  frame = await lms.open(page, quiz);
  await frame.getByRole('button', { name: 'Cancel' }).click();
  await expect(frame.getByText('Back in the LMS')).toBeVisible();
  expect(lms.picked[2][`${DL}content_items`]).toEqual([]);

  // Not for learners; and the link that was made opens the course for them.
  roles = [`${ROLE}Learner`];
  await expect((await lms.open(page, quiz)).getByRole('heading', { name: 'Only a teacher can add a course' })).toBeVisible();
  lms.tamper = asLearner;
  await expect((await lms.open(page, item.url.split('/').pop())).getByText('1 / 2')).toBeVisible();
  expect(crashes).toEqual([]);
});

test('a cartridge links to the course only while an LMS can open it', async () => {
  const id = await published();
  const cartridge = async () => {
    const res = await patiently(() => api.get(`courses/${id}/export?format=imscc`));
    expect(res.status()).toBe(200);
    // A zip names its files in the clear.
    return (await res.body()).includes('link/course.xml');
  };
  expect(await cartridge()).toBe(true);
  expect((await api.delete(`courses/${id}/publication`)).status()).toBe(204);
  expect(await cartridge()).toBe(false);
});
