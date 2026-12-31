// Courses inside another web app (sdk/embed): the app on one site, the courses
// on another, as the README says to have them.
import { execFileSync } from 'child_process';
import { createServer, Server } from 'http';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'fs';
import { AddressInfo } from 'net';
import { tmpdir } from 'os';
import { extname, join, normalize } from 'path';
import { Page } from '@playwright/test';
import { expect, exported, importCourse, short, test } from './helpers';

const TYPES: Record<string, string> = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.xml': 'text/xml', '.json': 'application/json', '.wasm': 'application/wasm', '.svg': 'image/svg+xml', '.png': 'image/png' };

function site(dir: string): Promise<Server> {
  const s = createServer((req, res) => {
    const asked = normalize(decodeURIComponent(new URL(req.url!, 'http://x').pathname));
    const path = asked.endsWith('/') ? `${asked}index.html` : asked;
    try {
      const body = readFileSync(join(dir, path));
      res.writeHead(200, { 'content-type': TYPES[extname(path)] ?? 'application/octet-stream' }).end(body);
    } catch { res.writeHead(404).end('Not here'); }
  });
  return new Promise((done) => s.listen(0, '127.0.0.1', () => done(s)));
}
const url = (s: Server) => `http://127.0.0.1:${(s.address() as AddressInfo).port}`;

let dir: string, app: Server, courses: Server;

test.beforeEach(async () => {
  dir = mkdtempSync(join(tmpdir(), 'scormcraft-embed-'));
  cpSync('../sdk/embed', join(dir, 'app/embed'), { recursive: true });
  cpSync('../sdk/embed/frame', join(dir, 'courses'), { recursive: true });
  cpSync('../sdk/embed/frame', join(dir, 'courses/v1'), { recursive: true });
  writeFileSync(join(dir, 'app/index.html'), '<!doctype html><html lang="en"><title>My app</title><h1>My app</h1><button id="open">Open</button><div id="card" style="width:900px;height:560px"></div>');
  app = await site(join(dir, 'app'));
  courses = await site(join(dir, 'courses'));
});
test.afterEach(async () => {
  for (const s of [app, courses]) { s.closeAllConnections(); await new Promise((done) => s.close(done)); }
  rmSync(dir, { recursive: true, force: true });
});

/** Open a course in the page, which keeps the record and what it was told in `window.kept`. */
async function open(page: Page, options: Record<string, unknown>) {
  await page.evaluate(async ({ options, frame }) => {
    const w = window as any;
    w.kept ??= { record: null, saves: 0, told: [] };
    // An address the tools don't try to resolve.
    const at = '/embed/index.js';
    const { openCourse } = await import(at);
    const tell = (name: string) => (r: any) => w.kept.told.push([name, r instanceof Error ? r.message : r]);
    w.course = openCourse({
      frame, title: 'Safety', learner: { id: 'tess-7', name: 'Tess Tester' },
      load: async () => JSON.parse(w.kept.record),
      save: async (r: any) => { w.kept.saves += 1; if (w.kept.refuse) { w.kept.refuse -= 1; throw new Error('no network'); } w.kept.record = JSON.stringify(r); },
      onProgress: tell('progress'), onComplete: tell('complete'), onClose: tell('close'), onError: tell('error'),
      ...options, ...(options.into ? { into: document.querySelector(options.into as string) } : {}),
    });
  }, { options, frame: `${url(courses)}/scormcraft-frame.html` });
  return page.frameLocator('iframe').frameLocator('iframe');
}
const kept = (page: Page) => page.evaluate(() => (window as any).kept);
const told = async (page: Page, name: string) => (await kept(page)).told.filter((t: any[]) => t[0] === name).map((t: any[]) => t[1]);

test('courses on the app\'s own address are refused unless the app says so', async ({ page }) => {
  cpSync(join(dir, 'courses'), join(dir, 'app/courses'), { recursive: true });
  await page.goto(url(app));
  const frame = `${url(app)}/courses/scormcraft-frame.html`;
  await expect(open(page, { course: 'x/', frame })).rejects.toThrow('same address as the app');
  await expect(page.locator('iframe')).toHaveCount(0);
  await open(page, { course: 'x/', frame, sameOrigin: true });
  await expect(page.getByRole('dialog', { name: 'Safety' })).toBeVisible();
});

for (const format of ['scorm2004', 'scorm12', 'web']) {
  test(`a SCORMCraft course (${format}) in a dialog: left halfway, finished, taken again`, async ({ page }) => {
    execFileSync('unzip', ['-q', await exported(await importCourse(short()), format), '-d', join(dir, 'courses/safety')]);
    await page.goto(url(app));
    await page.locator('#open').focus();
    let it = await open(page, { course: 'safety' });
    await expect(page.getByRole('dialog', { name: 'Safety' })).toBeVisible();
    await expect(it.getByText('1 / 3')).toBeVisible();
    await it.getByRole('button', { name: /^Next/ }).click();
    await expect(it.getByText('2 / 3')).toBeVisible();
    if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT.replace('.png', '-embed.png') });
    await page.getByRole('button', { name: 'Close', exact: true }).click();
    await expect(page.getByRole('dialog')).toHaveCount(0);
    await expect.poll(() => told(page, 'close')).toMatchObject([{ completed: false, passed: null, attempt: 1 }]);
    await expect(page.locator('#open')).toBeFocused();

    // The app is opened again another day: the learner is where they were.
    const record = (await kept(page)).record;
    await page.goto(url(app));
    await page.evaluate((record) => { (window as any).kept = { record, saves: 0, told: [], refuse: 1 }; }, record);
    it = await open(page, { course: 'safety/' });
    await expect(it.getByText('2 / 3')).toBeVisible();
    await it.getByRole('button', { name: /^Next/ }).click();
    const quiz = it.getByRole('region', { name: 'Questions' });
    await quiz.getByText('False', { exact: true }).click();
    await quiz.getByRole('button', { name: 'Submit' }).click();
    await it.getByRole('alertdialog').getByRole('button', { name: 'Continue' }).click();
    await expect.poll(async () => (await told(page, 'complete')).length).toBe(1);
    // Leaving from inside closes the dialog.
    await it.locator('.scormcraft-exit').first().click();
    await it.getByRole('dialog', { name: 'Leave the course?' }).getByRole('button', { name: 'Exit course' }).click();
    await expect(page.getByRole('dialog')).toHaveCount(0);
    await expect.poll(() => told(page, 'close')).toMatchObject([{ completed: true, passed: true, score: 100, attempt: 1, retake: false, firstTry: true }]);
    expect(await told(page, 'error'), 'the save that failed was told, and tried again').toEqual(['no network']);
    expect(JSON.parse((await kept(page)).record).parts).toBeTruthy();

    it = await open(page, { course: 'safety/', retake: true });
    await expect(it.getByText('1 / 3')).toBeVisible();
    const last = await page.evaluate(() => (window as any).course.close());
    expect(last).toMatchObject({ completed: false, passed: null, attempt: 2, retake: true, best: { attempt: 1, passed: true, score: 100 } });
  });
}

const PART = (n: number) => `<!doctype html><title>Part ${n}</title><h1>Part ${n}</h1><p id="who"></p><button id="pass">Pass</button><button id="end">End</button><script>
  // As packages do: look up the windows, and never past the top one.
  function find(w) { while (!w.API && w.parent && w.parent !== w) w = w.parent; return w.API; }
  const api = find(window); let over = false;
  api.LMSInitialize('');
  who.textContent = [api.LMSGetValue('cmi.core.student_name'), api.LMSGetValue('cmi.core.lesson_location'), api.LMSGetValue('cmi.launch_data'), location.search].join('|');
  api.LMSSetValue('cmi.core.lesson_status', 'incomplete');
  pass.onclick = () => { api.LMSSetValue('cmi.core.score.raw', '${n === 1 ? 90 : 40}'); api.LMSSetValue('cmi.core.lesson_location', 'end'); api.LMSSetValue('cmi.core.lesson_status', 'completed'); api.LMSCommit(''); };
  function bye() { if (!over) { over = true; api.LMSSetValue('cmi.core.exit', 'suspend'); api.LMSFinish(''); } }
  end.onclick = bye; addEventListener('pagehide', bye);
  try { parent.parent.document.title = 'taken over'; } catch { document.body.dataset.apart = 'yes'; }
</script>`;

function otherPackage(to: string) {
  mkdirSync(join(to, 'pages'), { recursive: true });
  writeFileSync(join(to, 'pages/one.html'), PART(1));
  writeFileSync(join(to, 'pages/two.html'), PART(2));
  writeFileSync(join(to, 'imsmanifest.xml'), `<?xml version="1.0"?>
<manifest identifier="m" xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2" xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2">
  <metadata><schema>ADL SCORM</schema><schemaversion>1.2</schemaversion></metadata>
  <organizations default="o"><organization identifier="o"><title>Two parts</title>
    <item identifier="i1" identifierref="r1" parameters="?lang=en"><title>The first</title><adlcp:datafromlms>hello</adlcp:datafromlms><adlcp:masteryscore>80</adlcp:masteryscore></item>
    <item identifier="i0"><title>A chapter</title><item identifier="i2" identifierref="r2"><title>The second</title><adlcp:masteryscore>30</adlcp:masteryscore></item></item>
    <item identifier="i3" identifierref="r3"><title>Elsewhere</title></item>
  </organization></organizations>
  <resources xml:base="pages/">
    <resource identifier="r1" type="webcontent" adlcp:scormtype="sco" href="one.html"/><resource identifier="r2" type="webcontent" adlcp:scormtype="sco" href="two.html"/>
    <resource identifier="r3" type="webcontent" adlcp:scormtype="sco" href="../../../app/index.html"/>
  </resources>
</manifest>`);
}

test('a package from another tool, in two parts, inside the page', async ({ page }) => {
  otherPackage(join(dir, 'courses/other'));
  await page.goto(url(app));
  let it = await open(page, { course: 'other/', show: 'inline', into: '#card' });
  const frame = page.frameLocator('iframe');
  await expect(it.locator('#who')).toHaveText('Tess Tester||hello|?lang=en');
  await expect(it.locator('body')).toHaveAttribute('data-apart', 'yes');
  await expect(page).toHaveTitle('My app');
  // The part whose page is outside the course isn't one of its parts.
  await expect(frame.getByRole('combobox').locator('option')).toHaveText(['The first', 'The second']);
  await it.getByRole('button', { name: 'Pass' }).click();
  await it.getByRole('button', { name: 'End' }).click();
  await expect(frame.getByRole('combobox').locator('option').first()).toHaveText('✓ The first');
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT.replace('.png', '-parts.png') });
  await frame.getByRole('button', { name: 'Next' }).click();
  await expect(it.getByRole('heading')).toHaveText('Part 2');
  await it.getByRole('button', { name: 'Pass' }).click();
  await expect.poll(async () => (await told(page, 'complete')).length).toBe(1);
  // The page is let go by moving on, without its End button.
  const last = await page.evaluate(() => (window as any).course.close());
  expect(last).toMatchObject({ completed: true, passed: true, score: 65, attempt: 1, firstTry: null });
  await expect(page.locator('#card iframe')).toHaveCount(0);

  it = await open(page, { course: 'other/', show: 'fullscreen' });
  await expect(it.locator('#who')).toHaveText('Tess Tester|end||');
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('the frame works in any folder', async ({ page }) => {
  otherPackage(join(dir, 'courses/v1/other'));
  await page.goto(url(app));
  const it = await open(page, { course: 'other/', frame: `${url(courses)}/v1/scormcraft-frame.html` });
  await expect(it.locator('#who')).toHaveText('Tess Tester||hello|?lang=en');
});

test('what can’t be opened says so, and nothing outside the courses is', async ({ page }) => {
  otherPackage(join(dir, 'courses/other'));
  await page.goto(url(app));
  for (const [course, why] of [['nothing/', 'There is no course here.'], ['../secret/', 'There is no course here.'], [`${url(app)}/`, 'The course isn’t in the folder of this page.'], ['javascript:alert(1)//.html', 'The course isn’t in the folder of this page.'], ['//example.com/x/', 'The course isn’t in the folder of this page.']]) {
    await page.evaluate(() => { (window as any).kept = undefined; });
    await open(page, { course });
    await expect.poll(() => told(page, 'error'), course).toEqual([why]);
    await expect(page.getByRole('dialog').getByRole('status')).toHaveText(why);
    expect(await page.evaluate(() => (window as any).course.close())).toBeNull();
  }
  // A place that can't be read isn't written over with a new start.
  await page.evaluate(() => { (window as any).kept = { record: '{broken', saves: 0, told: [] }; });
  await open(page, { course: 'other/' });
  await expect.poll(async () => (await told(page, 'error')).length).toBe(1);
  expect((await kept(page)).saves).toBe(0);
  await page.evaluate(() => (window as any).course.close());

  // Nor is one it can't make sense of: text, or from a later version.
  for (const record of ['"{}"', '{"format":2,"parts":{}}']) {
    await page.evaluate((record) => { (window as any).kept = { record, saves: 0, told: [] }; }, record);
    await open(page, { course: 'other/' });
    await expect.poll(async () => (await told(page, 'error')).join()).toContain('The saved place can’t be read.');
    expect((await kept(page)).saves).toBe(0);
    await page.evaluate(() => (window as any).course.close());
  }

  // Only the sites the frame names, when it names any.
  const file = join(dir, 'courses/scormcraft-frame.html');
  writeFileSync(file, readFileSync(file, 'utf8').replace('name="scormcraft-hosts" content=""', 'name="scormcraft-hosts" content="https://app.example.com"'));
  await page.evaluate(() => { (window as any).kept = undefined; });
  await open(page, { course: 'other/' });
  await expect.poll(() => told(page, 'error')).toEqual(['This site may not show courses from here.']);
});
