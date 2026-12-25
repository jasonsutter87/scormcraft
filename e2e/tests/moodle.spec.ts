// SCORMCraft's exports in a real Moodle, on this computer. Start it first with
// e2e/moodle/up.sh, then run these with MOODLE=1.
import { execFileSync } from 'child_process';
import { FrameLocator, Page, request } from '@playwright/test';
import { BASE } from '../playwright.config';
import { expect as patient, exported, fixture, importCourse, importFile, short, test, patiently } from './helpers';

const MOODLE = 'http://127.0.0.1:8097';
test.skip(!process.env.MOODLE, 'needs e2e/moodle/up.sh, and MOODLE=1');
test.setTimeout(300_000);
const expect = patient.configure({ timeout: 40_000 });
test.use({ actionTimeout: 40_000, navigationTimeout: 60_000 });

const php = (...args: string[]) => {
  const out = execFileSync('docker', ['exec', '-u', 'www-data', 'scormcraft-moodle', 'php', ...args], { encoding: 'utf8', maxBuffer: 1 << 26, stdio: ['ignore', 'pipe', 'pipe'] });
  return JSON.parse(out.trim().split('\n').pop()!);
};

/** Put an export into a new Moodle course, with a learner on it. */
function add(kind: 'scorm' | 'imscc', file: string, ...more: string[]) {
  const there = `/tmp/${Date.now()}-${Math.random().toString(36).slice(2)}.${kind === 'scorm' ? 'zip' : 'imscc'}`;
  execFileSync('docker', ['cp', '-q', file, `scormcraft-moodle:${there}`]);
  execFileSync('docker', ['exec', 'scormcraft-moodle', 'chmod', 'a+r', there]);
  return php('admin/cli/add.php', kind, there, ...more);
}
const administrator = () => ({ learner: 'admin', word: execFileSync('docker', ['exec', 'scormcraft-moodle', 'cat', '/etc/moodle-admin'], { encoding: 'utf8' }).trim() });
const results = (made: any) => php('admin/cli/results.php', String(made.scorm), String(made.learnerid));

async function signIn(page: Page, made: any) {
  await page.goto(`${MOODLE}/login/index.php`);
  await page.locator('#username').fill(made.learner);
  await page.locator('#password').fill(made.word);
  await page.locator('#loginbtn').click();
  await expect(page).not.toHaveURL(/login/);
}

type Course = Page | FrameLocator;
async function open(page: Page, made: any): Promise<FrameLocator> {
  await page.goto(`${MOODLE}/mod/scorm/view.php?id=${made.cmid}`);
  await page.getByRole('button', { name: 'Enter' }).click();
  return page.frameLocator('#scorm_object');
}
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

/** The learner's only attempt, once Moodle has what `want` says. */
async function recorded(made: any, want: object) {
  await expect.poll(() => { const r = results(made); return { ...r, ...Object.values<any>(r.attempts)[0] }; }, { timeout: 40_000 }).toMatchObject(want);
  expect(Object.keys(results(made).attempts)).toEqual(['1']);
}
// Moodle's names for a result: SCORM 2004 keeps passing apart from finishing.
const passed = (format: string) => (format === 'scorm12' ? { 'cmi.core.lesson_status': 'passed' } : { 'cmi.completion_status': 'completed', 'cmi.success_status': 'passed' });
const failed = (format: string) => (format === 'scorm12' ? { 'cmi.core.lesson_status': 'failed' } : { 'cmi.completion_status': 'completed', 'cmi.success_status': 'failed' });

for (const format of ['scorm12', 'scorm2004']) {
  test.describe(`${format} in Moodle`, () => {
    test('a learner stops halfway, comes back, passes, and stays passed', async ({ page }) => {
      const made = add('scorm', await exported(await importCourse(short()), format));
      await signIn(page, made);
      let it = await open(page, made);
      await expect(it.getByText('1 / 3')).toBeVisible();
      await next(it);
      await expect(it.getByText('2 / 3')).toBeVisible();
      await leave(it);
      await recorded(made, { status: 'incomplete', grade: null, completion: 0 });

      it = await open(page, made);
      await expect(it.getByText('2 / 3')).toBeVisible();
      await next(it);
      await answer(it, 'False');
      await leave(it);
      await recorded(made, { ...passed(format), grade: '100.00000', completion: 1 });

      // The time spent shows that this visit was recorded too.
      const time = () => results(made).attempts[1].total_time;
      const before = time();
      it = await open(page, made);
      await expect(it.getByText(/^\d \/ 3$/)).toBeVisible();
      await leave(it);
      await expect.poll(time).not.toBe(before);
      await recorded(made, { ...passed(format), grade: '100.00000', completion: 1 });
    });

    test('a wrong answer is a fail, with its score', async ({ page }) => {
      const made = add('scorm', await exported(await importCourse(short()), format));
      await signIn(page, made);
      const it = await open(page, made);
      await next(it);
      await next(it);
      await answer(it, 'True');
      await leave(it);
      await recorded(made, { ...failed(format), grade: '0.00000' });
    });

    test('in a new window, just closed, the place is kept', async ({ page }) => {
      const made = add('scorm', await exported(await importCourse(short()), format), 'popup');
      await signIn(page, made);
      const launch = async () => {
        const popup = page.waitForEvent('popup');
        await page.getByRole('button', { name: 'Enter' }).click();
        return popup;
      };
      await page.goto(`${MOODLE}/mod/scorm/view.php?id=${made.cmid}`);
      let win = await launch();
      const course = (w: Page) => w.frameLocator('#scorm_object');
      await expect(course(win).getByText('1 / 3')).toBeVisible();
      await next(course(win));
      await expect(course(win).getByText('2 / 3')).toBeVisible();
      await win.close({ runBeforeUnload: true });
      // Moodle opens its page again when the window goes.
      await page.waitForURL(/preventskip/);
      await recorded(made, { status: 'incomplete' });
      win = await launch();
      await expect(course(win).getByText('2 / 3')).toBeVisible();
    });
  });
}

test('a Common Cartridge becomes pages with their narration, and a quiz that marks', async ({ page, browser }) => {
  const course = await importFile('../examples/courses/phishing-awareness-narrated.zip');
  const made = add('imscc', await exported(course, 'imscc'));
  expect(made.format).toBe('imscc11');
  const content: any[] = Object.values<any>(made.content).flat().filter((c) => c.type !== 'qbank');
  expect(content.map((c) => c.type)).toEqual([...Array(content.length - 1).fill('page'), 'quiz']);
  await signIn(page, made);

  const plays = (media: string) => page.locator(media).first().evaluate((a: HTMLMediaElement) => new Promise((done) => {
    if (a.readyState) return done(true);
    a.onloadedmetadata = () => done(true);
    setTimeout(() => done(false), 10_000);
    a.load();
  }));
  await page.goto(`${MOODLE}/mod/page/view.php?id=${content[0].cmid}`);
  await expect(page.locator('#region-main').getByText('Learn the red flags, check before you click')).toBeVisible();
  expect(await plays('#region-main audio')).toBe(true);

  // What docs/development.md asks of the teacher: Moodle's import counts
  // every quiz as four marks and hides its feedback, whatever the file says.
  const quiz = content.at(-1);
  const teacher = await browser.newPage();
  await signIn(teacher, administrator());
  await teacher.goto(`${MOODLE}/mod/quiz/edit.php?cmid=${quiz.cmid}`);
  const total = teacher.locator('.mod_quiz_summarks');
  await expect(total).toHaveText('4');
  for (const mark of ['2', '1']) {
    await teacher.getByTitle('Edit maximum mark').first().click();
    const box = teacher.locator('input[name=maxmark]:visible');
    await box.fill(mark);
    await box.press('Enter');
    await expect(teacher.locator('.instancemaxmark').first()).toHaveText(mark);
  }
  await expect(total).toHaveText('3');
  await teacher.goto(`${MOODLE}/course/modedit.php?update=${quiz.cmid}`);
  await teacher.locator('#id_reviewoptionshdr a[data-bs-toggle]').first().click();
  for (const what of ['attempt', 'correctness', 'marks', 'specificfeedback']) await teacher.locator(`#id_${what}immediately`).check();
  await teacher.locator('#id_submitbutton').click();
  await expect(teacher).toHaveURL(/quiz\/view/);
  await teacher.close();

  await page.goto(`${MOODLE}/mod/quiz/view.php?id=${quiz.cmid}`);
  await page.getByRole('button', { name: 'Attempt quiz' }).click();
  // Moodle makes a player of the link to each question's narration.
  await expect(page.locator('.qtext audio')).toHaveCount(3);
  expect(await plays('.qtext audio')).toBe(true);

  await page.locator('.multichoice').getByText('Do not click. Report it as phishing').click();
  await page.locator('.truefalse').getByLabel('False').check();
  await page.locator('.shortanswer input[type=text]').fill('url');
  await page.getByRole('button', { name: 'Finish attempt' }).click();
  await page.getByRole('button', { name: 'Submit all and finish' }).click();
  // Moodle asks whether you're sure, unless the click came before its script did.
  const sure = page.getByRole('dialog').getByRole('button', { name: 'Submit all and finish' });
  await expect(sure.or(page.locator('.quizreviewsummary'))).toBeVisible();
  if (await sure.isVisible()) await sure.click();
  await expect(page.locator('.specificfeedback').first()).toContainText('Correct. Report it to your security team');
  await expect(page.locator('.que.correct')).toHaveCount(3);
  await expect(page.locator('.quizreviewsummary')).toContainText('10 out of 10');
});

/** The steps of docs/lti.md, as Moodle's administrator does them. */
async function connect(admin: Page, api: any, course: string) {
  const made = await (await api.post('lti-platforms', { data: { name: 'Moodle' } })).json();
  await signIn(admin, administrator());
  await admin.goto(`${MOODLE}/mod/lti/toolconfigure.php`);
  await admin.getByRole('link', { name: 'configure a tool manually' }).click();
  const name = `SCORMCraft ${made.id}`;
  await admin.getByRole('textbox', { name: 'Tool name' }).fill(name);
  await admin.getByRole('textbox', { name: 'Tool URL' }).fill(`${BASE}/lti/course/${course}`);
  await admin.locator('#id_lti_ltiversion').selectOption('LTI 1.3');
  await admin.locator('#id_lti_keytype').selectOption('Keyset URL');
  // Moodle fetches this one itself, from inside Docker.
  await admin.getByRole('textbox', { name: 'Public keyset URL' }).fill(made.toolKeysUrl.replace(new URL(BASE).hostname, 'host.docker.internal'));
  await admin.getByRole('textbox', { name: 'Initiate login URL' }).fill(made.toolLoginUrl);
  await admin.getByRole('textbox', { name: 'Redirection URI(s)' }).fill(made.toolLaunchUrl);
  await admin.getByRole('checkbox', { name: 'Supports Deep Linking' }).check();
  await admin.getByRole('textbox', { name: 'Content Selection URL' }).fill(made.toolLaunchUrl);
  await admin.locator('.collapseexpand').first().click();
  await admin.locator('#id_ltiservice_gradesynchronization').selectOption('Use this service for grade sync and column management');
  await admin.locator('#id_ltiservice_memberships').selectOption({ index: 1 });
  await admin.locator('#id_lti_sendname').selectOption('Always');
  await admin.locator('#id_lti_acceptgrades').selectOption('Always');
  await admin.getByRole('button', { name: 'Save changes' }).click();

  const card = admin.locator('.tool-card', { hasText: name });
  await card.locator('a.viewdetails').click();
  const details = admin.getByRole('dialog');
  await expect(details.getByText('Deployment ID')).toBeVisible();
  const told = await details.innerText();
  const at = (label: string) => told.match(new RegExp(`${label}:?\\s+(\\S+)`))![1];
  const saved = await api.put(`lti-platforms/${made.id}`, { data: {
    name: 'Moodle', issuer: at('Platform ID'), clientId: at('Client ID'), deployments: [at('Deployment ID')],
    keysUrl: at('Public keyset URL'), tokenUrl: at('Access token URL'), loginUrl: at('Authentication request URL'),
  } });
  expect(saved.status(), await saved.text()).toBe(200);
  return { ...made, tool: at('Deployment ID') };
}

test('LTI: a learner opens a course, the score and class arrive, and a teacher picks a course', async ({ browser }) => {
  const f = fixture();
  const api = await request.newContext({ baseURL: `${BASE}/api/v1/tenants/${f.tenant}/`, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  const course = await importCourse(short());
  expect((await patiently(() => api.put(`courses/${course}/publication`, { data: {} }))).status()).toBe(200);
  const admin = await browser.newPage();
  const lms = await connect(admin, api, course);
  const made = php('admin/cli/add.php', 'lti', `${BASE}/lti/course/${course}`, lms.tool);
  const grade = (link: number) => php('admin/cli/results.php', String(link), String(made.learnerid), 'lti').grade;

  // Moodle and the learner each have cookies of their own.
  const learner = await (await browser.newContext()).newPage();
  await signIn(learner, made);
  const launch = async (cmid: number) => {
    await learner.goto(`${MOODLE}/mod/lti/view.php?id=${cmid}`);
    return learner.frameLocator('#contentframe');
  };
  let it = await launch(made.cmid);
  await expect(it.getByText('1 / 3')).toBeVisible();
  await next(it);
  await expect(it.getByText('2 / 3')).toBeVisible();
  it = await launch(made.cmid);
  await expect(it.getByText('2 / 3')).toBeVisible();
  await next(it);
  await answer(it, 'False');
  await expect.poll(() => grade(made.lti)).toBe('100.00000');
  const [group] = await (await api.get(`lti-platforms/${lms.id}/classes`)).json();
  expect(group).toMatchObject({ courseId: course, gradebook: true, classList: true, started: 1, finished: 1 });
  const list = await (await api.get(`lti-platforms/${lms.id}/classes/${group.id}`)).json();
  expect(list.learners).toMatchObject([{ name: 'Lee Arner', enrolled: true, passed: true, score: 100, grade: { state: 'sent' } }]);

  // Deep Linking.
  await admin.goto(`${MOODLE}/course/modedit.php?add=lti&course=${made.course}&section=0&typeid=${lms.tool}`);
  await admin.getByRole('button', { name: 'Select content' }).click();
  const picker = admin.frameLocator('iframe[name=contentitem-page-iframe], .modal iframe');
  await expect(picker.getByRole('heading', { name: 'Add a course' })).toBeVisible();
  await picker.locator('li', { has: admin.locator(`[id="name-${course}"]`) }).getByRole('button', { name: /^Add / }).click();
  await expect(admin.locator('#id_name')).toHaveValue('Customer Service Basics');
  await admin.getByRole('button', { name: 'Save and return to course' }).click();
  const link = admin.locator('.activity a', { hasText: 'Customer Service Basics' }).first();
  const cmid = Number(new URL((await link.getAttribute('href'))!).searchParams.get('id'));
  it = await launch(cmid);
  await expect(it.getByText('1 / 3')).toBeVisible();
  await next(it);
  await next(it);
  await answer(it, 'True');
  // Its column in the gradebook was made with the link.
  await expect(async () => {
    await learner.goto(`${MOODLE}/grade/report/user/index.php?id=${made.course}`);
    await expect(learner.getByRole('row', { name: 'Customer Service Basics' })).toContainText(/\s0\.00\s/, { timeout: 1000 });
  }).toPass({ timeout: 40_000 });
  await api.delete(`lti-platforms/${lms.id}`);
});
