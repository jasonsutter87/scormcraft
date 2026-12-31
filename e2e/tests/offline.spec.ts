import { test, expect, openCourse, savedCourse, waitSaved, importCourse, sample, uploadAsset, fixture, patiently } from './helpers';
import { request } from '@playwright/test';
import { execFileSync } from 'child_process';
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'fs';
import { createServer, Server } from 'http';
import { AddressInfo } from 'net';
import { tmpdir } from 'os';
import { extname, join } from 'path';
import { BASE } from '../playwright.config';

const TYPES: Record<string, string> = {
  '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json', '.wav': 'audio/wav',
};

async function exported(id: string, format: string): Promise<string> {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  const r = await patiently(() => api.get(`/api/v1/tenants/${f.tenant}/courses/${id}/export?format=${format}`));
  expect(r.ok(), await r.text()).toBeTruthy();
  const dir = mkdtempSync(join(tmpdir(), 'scormcraft-offline-'));
  writeFileSync(join(dir, 'pkg.zip'), await r.body());
  execFileSync('unzip', ['-q', join(dir, 'pkg.zip'), '-d', join(dir, 'pkg')]);
  await api.dispose();
  return join(dir, 'pkg');
}

/** A web host for the package, and an LRS at /xapi/. `stop` cuts both off. */
class Host {
  server!: Server;
  port = 0;
  statements: any[] = [];
  /** Statement ids it has, as an LRS refuses a second one. */
  ids = new Set<string>();
  state: string | null = null;
  /** Take the next statements, but never answer. */
  swallow = false;
  /** Answer the LRS's addresses with this status, and take nothing. */
  refuse = 0;
  /** Find fault with any batch that holds this verb. */
  fault = '';
  /** Answer the next statements with 500 after this many milliseconds. */
  slowFail = 0;
  /** Leave the LRS's requests without an answer. */
  hang = false;
  /** How many times statements were sent. */
  posts = 0;
  /** Answer every file with a sign-in page. */
  signIn = false;
  /** The worker of another course, at /pkg/9/. */
  other = '';
  constructor(public pkg: string) {}
  async start() {
    this.server = createServer((req, res) => {
      const url = new URL(req.url!, 'http://x');
      if (url.pathname.startsWith('/xapi/')) {
        let body = '';
        req.on('data', (d) => (body += d));
        req.on('end', () => {
          if (this.hang) return;
          if (url.pathname.endsWith('/statements')) this.posts++;
          if (this.slowFail && url.pathname.endsWith('/statements')) {
            const wait = this.slowFail;
            this.slowFail = 0;
            return setTimeout(() => res.writeHead(500).end(), wait);
          }
          if (this.refuse) return res.writeHead(this.refuse).end();
          if (url.pathname.endsWith('/statements')) {
            const sent = JSON.parse(body);
            if (sent.some((s: any) => s.verb.display['en-US'] === this.fault)) return res.writeHead(400).end();
            if (sent.some((s: any) => this.ids.has(s.id))) return res.writeHead(409).end();
            sent.forEach((s: any) => this.ids.add(s.id));
            this.statements.push(...sent);
            if (this.swallow) return req.socket.destroy();
            return res.writeHead(200).end('[]');
          }
          if (req.method === 'GET') return this.state === null ? res.writeHead(404).end() : res.writeHead(200).end(this.state);
          this.state = body;
          return res.writeHead(204).end();
        });
        return;
      }
      const file = join(this.pkg, decodeURIComponent(url.pathname.replace(/^\/pkg\/(\d+\/)?/, '')) || 'index.html');
      if (this.signIn) return res.writeHead(200, { 'content-type': 'text/html' }).end('<html>Please sign in</html>');
      if (url.pathname === '/pkg/9/scormcraft-offline.js') return res.writeHead(200, { 'content-type': TYPES['.js'] }).end(this.other);
      if (!existsSync(file)) return res.writeHead(404).end();
      res.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' }).end(readFileSync(file));
    });
    await new Promise<void>((ok) => this.server.listen(this.port, '127.0.0.1', ok));
    this.port = (this.server.address() as AddressInfo).port;
  }
  async stop() {
    this.server.closeAllConnections();
    await new Promise((ok) => this.server.close(ok));
  }
  get url() {
    return `http://127.0.0.1:${this.port}`;
  }
}

/** Two seconds of a quiet tone. */
function tone(): Buffer {
  const rate = 8000, n = rate * 2;
  const b = Buffer.alloc(44 + n * 2);
  b.write('RIFF', 0); b.writeUInt32LE(36 + n * 2, 4); b.write('WAVEfmt ', 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write('data', 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(Math.sin(i / 5) * 800), 44 + i * 2);
  return b;
}

const kept = (page: any) =>
  page.evaluate(async () => {
    const names = (await caches.keys()).filter((n) => n.startsWith('scormcraft-offline:'));
    const files = names.length === 1 ? await (await caches.open(names[0])).keys() : [];
    return files.filter((r) => !r.url.endsWith('//whole')).length;
  });

test('Works offline is a setting of the course', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: 'File' }).click();
  await page.getByRole('button', { name: 'Player' }).click();
  await page.getByRole('checkbox', { name: 'Works offline' }).check();
  if (process.env.E2E_SHOTS) await page.screenshot({ path: `${process.env.E2E_SHOTS}/Offline setting.png` });
  await waitSaved(page);
  expect((await savedCourse(id)).course.player?.worksOffline).toBe(true);
});

test('a course that works offline goes on without its host, reloads, and plays its sound', async ({ page, context }) => {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  c.player = { ...(c.player ?? {}), worksOffline: true };
  const wav = await uploadAsset('tone.wav', 'audio/wav', tone());
  c.scenes[0].slides[1].audio = { src: { en: wav.path } };
  const pkg = await exported(await importCourse(c), 'web');
  const files = Object.keys(JSON.parse(readFileSync(join(pkg, 'scormcraft-offline.js'), 'utf8').match(/^const FILES = (.*);$/m)![1]));
  const sound = files.find((f) => f.endsWith('.wav'))!;
  const host = new Host(pkg);
  await host.start();

  await page.goto(`${host.url}/pkg/1/?launch=secret-token`);
  await expect(page.getByText('1 / 12')).toBeVisible();
  await expect.poll(() => kept(page), { timeout: 30_000 }).toBe(files.length);
  // The launch address isn't kept: only the files are.
  expect(await page.evaluate(async () => {
    const all = await Promise.all((await caches.keys()).map(async (n) => (await (await caches.open(n)).keys()).map((r) => r.url)));
    return all.flat().some((u) => u.includes('secret-token'));
  })).toBe(false);

  await host.stop();
  await context.setOffline(true);
  await expect(page.getByText("You're offline, but you can carry on.", { exact: true })).toBeVisible();
  if (process.env.E2E_SHOTS) await page.screenshot({ path: `${process.env.E2E_SHOTS}/Offline player.png` });
  await page.getByRole('button', { name: /^Next/ }).click();
  await expect(page.getByText('2 / 12')).toBeVisible();

  await page.reload();
  await expect(page.getByText('1 / 12')).toBeVisible();
  // A part of a sound, as a browser asks for it, and the sound itself.
  const part = await page.evaluate(async (f) => {
    const r = await fetch(f, { headers: { range: 'bytes=4-11' } });
    return [r.status, r.headers.get('content-range'), (await r.arrayBuffer()).byteLength];
  }, sound);
  expect(part).toEqual([206, 'bytes 4-11/32044', 8]);
  expect(await page.evaluate((f) => new Promise((ok) => {
    const a = new Audio(f);
    a.onloadedmetadata = () => { a.currentTime = 1.5; };
    a.onseeked = () => ok([a.duration, a.currentTime]);
    a.onerror = () => ok(a.error!.message);
  }), sound)).toEqual([2, 1.5]);

  // The connection is back, and the course has been changed since.
  const course = join(pkg, 'scormcraft/course.json');
  writeFileSync(course, readFileSync(course, 'utf8').replaceAll('Customer Service Basics', 'Customer Service Again'));
  await host.start();
  await context.setOffline(false);
  await page.reload();
  await expect(page.getByText('Customer Service Again').first()).toBeVisible();
  await host.stop();
});

test('a course that has changed works offline after one visit, and the version before it until then', async ({ page, context }) => {
  const c = sample('customer-service');
  c.player = { ...(c.player ?? {}), worksOffline: true };
  const id = await importCourse(c);
  const host = new Host(await exported(id, 'web'));
  await host.start();
  await page.goto(`${host.url}/pkg/1/`);
  await expect.poll(() => kept(page), { timeout: 30_000 }).toBeGreaterThan(3);
  const first = await page.evaluate(() => caches.keys());

  // The same course again, with a new title and so a new worker.
  const pkg = host.pkg;
  const course = join(pkg, 'scormcraft/course.json');
  const worker = join(pkg, 'scormcraft-offline.js');
  const was = readFileSync(course, 'utf8');
  const now = was.replaceAll('Customer Service Basics', 'Customer Service Renewed');
  writeFileSync(course, now);
  const js = readFileSync(worker, 'utf8');
  writeFileSync(worker, js
    .replace(/^const CACHE = COURSE \+ .*;$/m, 'const CACHE = COURSE + "second";')
    .replace(`"scormcraft/course.json":${Buffer.byteLength(was)}`, `"scormcraft/course.json":${Buffer.byteLength(now)}`));
  expect(readFileSync(worker, 'utf8')).toContain(`"scormcraft/course.json":${Buffer.byteLength(now)}`);
  await page.goto(`${host.url}/pkg/1/`);
  await expect(page.getByText('Customer Service Renewed').first()).toBeVisible();
  await expect.poll(() => page.evaluate(() => caches.keys()), { timeout: 30_000 }).not.toEqual(expect.arrayContaining(first));
  await expect.poll(() => kept(page)).toBeGreaterThan(3);
  await host.stop();
  await context.setOffline(true);
  await page.reload();
  await expect(page.getByText('Customer Service Renewed').first()).toBeVisible();

  // Before this version is whole, the one before it still opens.
  await page.evaluate(async () => {
    // The page has just asked for its copy again, and that ends with older
    // ones being deleted: wait for it, or it can take the one made here.
    await new Promise<void>((done) => {
      navigator.serviceWorker.addEventListener('message', (e) => { if (e.data === 'scormcraft-kept') done(); });
      navigator.serviceWorker.startMessages();
      navigator.serviceWorker.controller!.postMessage('scormcraft-keep');
    });
    const [name] = (await caches.keys()).filter((n) => n.startsWith('scormcraft-offline:'));
    const from = await caches.open(name);
    const to = await caches.open(name.replace(/second$/, 'first'));
    const files = await Promise.all((await from.keys()).map(async (r) => [r, (await from.match(r))!] as const));
    // A file is missing, as from a copy that was cut short: the page may ask
    // again at any time, and must not find this one whole.
    for (const [r] of files) if (r.url.endsWith('//whole') || r.url.endsWith('course.json')) await from.delete(r);
    for (const [r, res] of files) {
      const isCourse = r.url.endsWith('course.json');
      await to.put(r, isCourse ? new Response((await res.text()).replaceAll('Customer Service Renewed', 'Customer Service Before')) : res);
    }
  });
  await page.reload();
  await expect(page.getByText('Customer Service Before').first()).toBeVisible();
});

test('what an LRS missed while the learner was offline reaches it once, in order', async ({ page, context }) => {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  const host = new Host(await exported(await importCourse(c), 'xapi'));
  await host.start();
  const q = new URLSearchParams({
    endpoint: `${host.url}/xapi/`, auth: 'Basic dGVzdDp0ZXN0',
    actor: JSON.stringify({ mbox: 'mailto:tess@example.com' }), activity_id: 'urn:scormcraft:course:test',
  });
  await page.goto(`${host.url}/pkg/1/index.html?${q}`);
  const seen = () => host.statements.filter((s) => s.verb.display['en-US'] === 'experienced').length;
  await expect.poll(seen).toBe(1);
  const next = async (n: number) => {
    await page.getByRole('button', { name: /^Next/ }).click();
    await expect(page.getByText(`${n} / 12`)).toBeVisible();
  };
  // This one arrives, but its answer is lost on the way back.
  host.swallow = true;
  await next(2);
  await expect.poll(seen).toBe(2);
  const before = host.state;
  await host.stop();
  host.swallow = false;
  await context.setOffline(true);
  await expect(page.getByText(/parts of the course may not load. Keep this window open/)).toBeVisible();
  await next(3);
  await next(4);

  await host.start();
  await context.setOffline(false);
  await expect(page.getByText("You're back online.")).toBeVisible();
  await expect.poll(seen).toBe(4);
  await expect.poll(() => host.state !== before).toBe(true);
  const times = host.statements.map((s) => s.timestamp);
  expect(times).toEqual([...times].sort());
  // Nothing about the learner is left on the device.
  expect(await page.evaluate(() => JSON.stringify(localStorage))).not.toContain('tess');
  await host.stop();
});

test('a SCORM LMS that could not save gets the progress again, and leaving waits for it', async ({ page, context }) => {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  const host = new Host(await exported(await importCourse(c), 'scorm12'));
  await host.start();
  await page.addInitScript(() => {
    const w = window as any;
    w.lms = { values: {}, saved: {}, finished: 0 };
    w.API = {
      LMSInitialize: () => 'true', LMSGetValue: () => '', LMSGetLastError: () => '0',
      LMSSetValue: (k: string, v: string) => { w.lms.values[k] = v; return 'true'; },
      LMSCommit: () => { if (!navigator.onLine) return 'false'; w.lms.saved = { ...w.lms.values }; return 'true'; },
      LMSFinish: () => { w.lms.finished += 1; return 'true'; },
    };
  });
  const lms = () => page.evaluate(() => (window as any).lms);
  await page.goto(`${host.url}/pkg/1/index.html`);
  await expect(page.getByText('1 / 12')).toBeVisible();
  await expect.poll(async () => (await lms()).saved['cmi.core.lesson_location']).toBeTruthy();
  const first = (await lms()).saved['cmi.core.lesson_location'];

  await context.setOffline(true);
  await expect(page.getByText(/Keep this window open: your progress will be sent/)).toBeVisible();
  // Leaving now would end the session with the last slide unsaved.
  await page.getByRole('button', { name: 'Exit' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText("your progress can't be sent yet");
  await dialog.getByRole('button', { name: 'Exit course' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText(/your progress can't be sent yet/)).toBeVisible();
  expect((await lms()).finished).toBe(0);
  await page.getByRole('button', { name: /^Next/ }).click();
  await expect(page.getByText('2 / 12')).toBeVisible();
  expect((await lms()).saved['cmi.core.lesson_location']).toBe(first);

  await context.setOffline(false);
  await expect.poll(async () => (await lms()).saved['cmi.core.lesson_location']).not.toBe(first);
  await host.stop();
});

const launch = (host: Host) => `${host.url}/pkg/1/index.html?${new URLSearchParams({
  endpoint: `${host.url}/xapi/`, auth: 'Basic dGVzdDp0ZXN0',
  actor: JSON.stringify({ mbox: 'mailto:tess@example.com' }), activity_id: 'urn:scormcraft:course:test',
})}`;

for (const status of [500, 401]) {
  test(`a learner who leaves while the LRS answers ${status} is told the truth, and it all arrives later`, async ({ page }) => {
    const c = sample('customer-service');
    c.navigation.mode = 'free';
    const host = new Host(await exported(await importCourse(c), 'xapi'));
    await host.start();
    await page.goto(launch(host));
    await expect.poll(() => host.statements.length).toBeGreaterThan(0);
    host.refuse = status;
    await page.getByRole('button', { name: /^Next/ }).click();
    await expect(page.getByText('2 / 12')).toBeVisible();
    await page.getByRole('button', { name: 'Exit' }).click();
    await expect(page.getByRole('dialog')).toContainText("hasn't reached the LMS yet");
    await page.getByRole('dialog').getByRole('button', { name: 'Exit course' }).click();
    const left = page.locator('.scormcraft-exited');
    await expect(left).toContainText("Your progress hasn't reached the LMS yet. Keep this window open");
    if (process.env.E2E_SHOTS) await page.screenshot({ path: `${process.env.E2E_SHOTS}/Left unsaved ${status}.png` });
    await expect(left).not.toContainText('is saved');

    host.refuse = 0;
    await expect(left).toContainText('Your progress is saved', { timeout: 45_000 });
    expect(host.statements.map((s) => s.verb.display['en-US'])).toContain('terminated');
    expect(host.state).toBeTruthy();
    await host.stop();
  });
}

test('what an LRS refuses for good is not called saved', async ({ page }) => {
  const host = new Host(await exported(await importCourse(sample('customer-service')), 'xapi'));
  await host.start();
  host.refuse = 400;
  await page.goto(launch(host));
  await expect(page.getByText('1 / 12')).toBeVisible();
  await page.getByRole('button', { name: 'Exit' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Exit course' }).click();
  await expect(page.locator('.scormcraft-exited')).toContainText("The LMS didn't accept some of your progress.");
  await host.stop();
});

test('a sign-in page is not kept as the course, and switching Works offline off clears the copy', async ({ page }) => {
  const c = sample('customer-service');
  c.player = { ...(c.player ?? {}), worksOffline: true };
  const id = await importCourse(c);
  const pkg = await exported(id, 'web');
  const files = Object.keys(JSON.parse(readFileSync(join(pkg, 'scormcraft-offline.js'), 'utf8').match(/^const FILES = (.*);$/m)![1])).length;
  const host = new Host(pkg);
  await host.start();
  await page.goto(`${host.url}/pkg/1/`);
  await expect.poll(() => kept(page), { timeout: 30_000 }).toBe(files);
  // Start the copy again with the host asking everyone to sign in.
  host.signIn = true;
  const said = await page.evaluate(async () => {
    for (const n of await caches.keys()) await caches.delete(n);
    const heard = new Promise((ok) => navigator.serviceWorker.addEventListener('message', (e) => ok(e.data), { once: true }));
    (await navigator.serviceWorker.ready).active!.postMessage('scormcraft-keep');
    return heard;
  });
  expect(said).toBe('scormcraft-not-kept');
  expect(await kept(page)).toBe(0);
  host.signIn = false;
  await page.reload();
  await expect.poll(() => kept(page), { timeout: 30_000 }).toBe(files);

  // Another course's folder, and one above both, with workers of their own.
  await page.goto(`${host.url}/pkg/2/`);
  await expect(page.getByText('1 / 12')).toBeVisible();
  await page.goto(`${host.url}/pkg/`);
  await expect(page.getByText('1 / 12')).toBeVisible();
  const workers = () => page.evaluate(async () => (await navigator.serviceWorker.getRegistrations()).map((r) => new URL(r.scope).pathname).sort().join(' '));
  await expect.poll(workers).toBe('/pkg/ /pkg/1/ /pkg/2/');

  // The next version has no worker: each folder clears its own, the last one the copy.
  // A worker of another course in between is no reason to keep it.
  host.other = readFileSync(join(pkg, 'scormcraft-offline.js'), 'utf8').replace(/^const COURSE = .*;$/m, 'const COURSE = "scormcraft-offline:other:";');
  await page.evaluate(() => navigator.serviceWorker.register('/pkg/9/scormcraft-offline.js'));
  await expect.poll(workers).toBe('/pkg/ /pkg/1/ /pkg/2/ /pkg/9/');
  const html = join(pkg, 'index.html');
  writeFileSync(html, readFileSync(html, 'utf8').replace('<meta name="scormcraft-offline" content="scormcraft-offline.js">', ''));
  await page.goto(`${host.url}/pkg/1/`);
  await expect.poll(workers).toBe('/pkg/ /pkg/2/ /pkg/9/');
  await page.goto(`${host.url}/pkg/3/`);
  await expect(page.getByText('1 / 12')).toBeVisible();
  await page.waitForTimeout(1500);
  expect(await workers()).toBe('/pkg/ /pkg/2/ /pkg/9/');
  expect(await kept(page)).toBe(files);
  await page.goto(`${host.url}/pkg/2/`);
  await expect.poll(workers).toBe('/pkg/ /pkg/9/');
  await page.goto(`${host.url}/pkg/`);
  await expect.poll(workers).toBe('/pkg/9/');
  await expect.poll(() => kept(page)).toBe(0);
  await host.stop();
});

test('one statement the LRS finds fault with does not cost the others, nor their order', async ({ page }) => {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  const host = new Host(await exported(await importCourse(c), 'xapi'));
  await host.start();
  await page.goto(launch(host));
  await expect.poll(() => host.statements.length).toBeGreaterThan(0);
  host.refuse = 500;
  for (let i = 2; i <= 7; i++) {
    await page.getByRole('button', { name: /^Next/ }).click();
    await expect(page.getByText(`${i} / 12`)).toBeVisible();
  }
  await page.getByRole('button', { name: 'Exit' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Exit course' }).click();
  const left = page.locator('.scormcraft-exited');
  await expect(left).toContainText("hasn't reached the LMS yet");
  const before = host.statements.length;
  host.posts = 0;
  host.fault = 'suspended';
  host.refuse = 0;
  await expect(left).toContainText("The LMS didn't accept some of your progress.", { timeout: 45_000 });
  const verbs = host.statements.map((s) => s.verb.display['en-US']);
  expect(verbs.at(-1)).toBe('terminated');
  const late = host.statements.slice(before).map((s) => s.timestamp);
  expect(late.length).toBeGreaterThan(5);
  expect(late).toEqual([...late].sort());
  // In halves: one by one, it would be all of them and the first try.
  expect(host.posts).toBeLessThan(late.length + 2);
  await host.stop();
});

test('statements wait for the ones before them, which may have to be sent again', async ({ page }) => {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  const host = new Host(await exported(await importCourse(c), 'xapi'));
  await host.start();
  await page.goto(launch(host));
  await expect.poll(() => host.statements.length).toBeGreaterThan(0);
  const before = host.statements.length;
  host.slowFail = 1500;
  for (let i = 2; i <= 4; i++) {
    await page.getByRole('button', { name: /^Next/ }).click();
    await expect(page.getByText(`${i} / 12`)).toBeVisible();
  }
  await expect.poll(() => host.statements.length, { timeout: 45_000 }).toBeGreaterThanOrEqual(before + 3);
  const at = host.statements.map((s) => s.timestamp);
  expect(at).toEqual([...at].sort());
  await host.stop();
});

test('a trigger that leaves the course shows that it is over, and an LRS that never answers is asked again', async ({ page }) => {
  test.setTimeout(120_000);
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  c.scenes[0].slides[1].triggers = [{ id: 'trigger-00000000-0000-4000-8000-0000000000e1', event: { type: 'slideStart' }, conditions: [], actions: [{ type: 'exitCourse' }], once: false, enabled: true }];
  const host = new Host(await exported(await importCourse(c), 'xapi'));
  await host.start();
  await page.goto(launch(host));
  await expect.poll(() => host.statements.length).toBeGreaterThan(0);
  host.hang = true;
  await page.getByRole('button', { name: /^Next/ }).click();
  const left = page.locator('.scormcraft-exited');
  await expect(left).toContainText('Your progress is being saved.');
  await expect(page.getByRole('button', { name: /^Next/ })).toHaveCount(0);
  await expect(left).toContainText("hasn't reached the LMS yet", { timeout: 45_000 });
  host.hang = false;
  await expect(left).toContainText('Your progress is saved', { timeout: 45_000 });
  expect(host.statements.map((s) => s.verb.display['en-US'])).toContain('terminated');
  await host.stop();
});
