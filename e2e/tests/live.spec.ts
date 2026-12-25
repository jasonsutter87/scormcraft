import AxeBuilder from '@axe-core/playwright';
import { request, type Page } from '@playwright/test';
import { BASE } from '../playwright.config';
import { expect, fixture, freshCourse, importCourse, sample, savedCourse, test, waitSaved } from './helpers';

/** Signed-in people by name: the server takes few sign-ups an hour from one address. */
const people = new Map<string, { state: any; id: string }>();

/** A second person in the fixture's organisation, with a page of their own. */
async function teammate(browser: any, name: string, role = 'author'): Promise<{ page: Page; close: () => Promise<void>; id: string }> {
  const known = people.get(name) ?? (await signUp(name, role));
  people.set(name, known);
  const context = await browser.newContext({ storageState: known.state });
  return { page: await context.newPage(), close: () => context.close(), id: known.id };
}

async function signUp(name: string, role: string) {
  const f = fixture();
  const email = `${name.toLowerCase().replace(' ', '-')}-${Date.now()}@scormcraft.test`;
  const password = 'correct horse battery';
  const api = await request.newContext({ baseURL: BASE });
  const signup = await api.post('/api/v1/auth/signup', { data: { email, password, name, organization: name } });
  expect(signup.status()).toBe(201);
  const me = await signup.json();
  const owner = { Authorization: `Bearer ${f.token}`, 'x-scormcraft-csrf': '1' };
  const added = await api.post(`/api/v1/tenants/${f.tenant}/members`, { headers: owner, data: { email, role } });
  expect(added.ok()).toBe(true);
  const { link, token } = await added.json();
  const joined = await api.post('/api/v1/invitations/accept', {
    headers: { Authorization: `Bearer ${me.token}`, 'x-scormcraft-csrf': '1' },
    data: { token: token ?? link.split('#')[1] },
  });
  expect(joined.ok()).toBe(true);
  // Signed in with the cookie the sign-up set.
  const state = await api.storageState();
  await api.dispose();
  return { state, id: me.me.user.id as string };
}

test('people in the same course see each other, their slide and their pointer', async ({ page, browser }) => {
  const course = await freshCourse('hiking-safety');
  const bo = await teammate(browser, 'Bo Diaz');
  await page.goto(`/courses/${course}`);
  await expect(page.locator('.thumb-frame').first()).toBeVisible();
  const others = page.getByRole('list', { name: 'Also in this course' });
  await expect(others).toBeHidden();

  await bo.page.goto(`/courses/${course}`);
  await expect(others.getByRole('button', { name: 'Bo Diaz, on slide 1' })).toHaveText('BD');
  const boSees = bo.page.getByRole('list', { name: 'Also in this course' });
  await expect(boSees.getByRole('button')).toHaveCount(1);

  // Bo's pointer shows where Bo has it, on a window of another size.
  await bo.page.setViewportSize({ width: 1000, height: 700 });
  const theirs = bo.page.locator('.canvas-overlay');
  const cursor = page.locator('.live-cursor');
  await expect(async () => {
    const b = (await theirs.boundingBox())!;
    await bo.page.mouse.move(b.x + b.width * 0.24, b.y + b.height * 0.5);
    await bo.page.mouse.move(b.x + b.width * 0.25, b.y + b.height * 0.5);
    await expect(cursor).toContainText('Bo Diaz', { timeout: 1000 });
    await page.waitForTimeout(200);
    const m = (await page.locator('.canvas-overlay').boundingBox())!;
    const c = (await cursor.boundingBox())!;
    expect(Math.abs((c.x - m.x) / m.width - 0.25)).toBeLessThan(0.02);
    expect(Math.abs((c.y - m.y) / m.height - 0.5)).toBeLessThan(0.02);
  }).toPass({ timeout: 15_000 });
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });

  // On another slide: a mark on its thumbnail, and no pointer here.
  await bo.page.locator('.thumb-frame').nth(1).click();
  await expect(page.locator('li.thumb').nth(1).locator('.person-dot')).toHaveText('BD');
  await expect(cursor).toHaveCount(0);
  await others.getByRole('button', { name: 'Bo Diaz, on slide 2' }).click();
  await expect(page.locator('li.thumb').nth(1)).toHaveClass(/selected/);

  // A reload isn't leaving; closing the course is.
  await bo.page.reload();
  await expect(boSees.getByRole('button')).toHaveCount(1);
  await expect(others.getByRole('button')).toHaveCount(1);
  await bo.close();
  await expect(others).toBeHidden({ timeout: 10_000 });
});

test('the connection comes back by itself', async ({ page, browser }) => {
  const course = await freshCourse('hiking-safety');
  let drop = () => {};
  await page.routeWebSocket(/\/live$/, (ws) => {
    ws.connectToServer();
    drop = () => ws.close({ code: 1012 });
  });
  const bo = await teammate(browser, 'Bo Diaz');
  await bo.page.goto(`/courses/${course}`);
  await page.goto(`/courses/${course}`);
  const others = page.getByRole('list', { name: 'Also in this course' });
  await expect(others).toBeVisible();
  drop();
  await expect(others).toBeHidden();
  await expect(others).toBeVisible({ timeout: 10_000 });
  await bo.close();
});

/** A course whose first slide has three shapes side by side. */
async function shapes(): Promise<string> {
  const course = sample('customer-service');
  const slide = course.scenes[0].slides[0];
  slide.triggers = [];
  delete slide.timeline;
  slide.blocks = ['Red', 'Green', 'Blue'].map((name, n) => ({
    ...slide.blocks[n], name, position: { x: 100 + n * 300, y: 200 }, size: { width: 200, height: 200 },
  }));
  return importCourse(course);
}

const shape = (page: Page, name: string) => page.locator(`.canvas-hit[title="${name}"]`);
const left = (page: Page, name: string) => shape(page, name).evaluate((e) => parseFloat((e as HTMLElement).style.left));

/** Two people with the same course open, who see each other. */
async function together(page: Page, browser: any) {
  const id = await shapes();
  const bo = await teammate(browser, 'Bo Diaz');
  await page.goto(`/courses/${id}`);
  await bo.page.goto(`/courses/${id}`);
  for (const p of [page, bo.page]) await expect(p.getByRole('list', { name: 'Also in this course' }).getByRole('button')).toHaveCount(1);
  const saved = async () => (await savedCourse(id)).course.scenes[0].slides[0].blocks as any[];
  return { id, bo, saved };
}

async function nudge(page: Page, name: string, times: number) {
  await shape(page, name).click();
  for (let n = 0; n < times; n++) await page.keyboard.press('ArrowRight');
}

test('two people edit one slide at once, and both edits are seen and saved', async ({ page, browser }) => {
  const { id, bo, saved } = await together(page, browser);
  await Promise.all([nudge(page, 'Red', 12), nudge(bo.page, 'Blue', 12)]);
  const [red, blue] = [await left(page, 'Red'), await left(bo.page, 'Blue')];
  expect(red).toBeGreaterThan(100);
  expect(blue).toBeGreaterThan(700);
  // Each sees the other's before anything is saved, or soon after.
  await expect.poll(() => left(bo.page, 'Red')).toBe(red);
  await expect.poll(() => left(page, 'Blue')).toBe(blue);
  await waitSaved(page);
  await waitSaved(bo.page);
  await expect.poll(async () => (await saved()).map((b) => b.position.x)).toEqual([red, 400, blue]);

  // Undo takes back one's own edit only.
  await page.keyboard.press('ControlOrMeta+z');
  await expect.poll(() => left(bo.page, 'Red')).toBeLessThan(red);
  expect(await left(page, 'Blue')).toBe(blue);

  // Someone who comes now sees it all, saved or not.
  await page.keyboard.press('ControlOrMeta+Shift+z');
  await expect.poll(() => left(bo.page, 'Red')).toBe(red);
  await bo.page.reload();
  await expect.poll(() => left(bo.page, 'Red')).toBe(red);
  await waitSaved(page);
  expect((await savedCourse(id)).course.scenes[0].slides[0].blocks[0].position.x).toBe(red);
  await bo.close();
});

test('what someone has selected is theirs until they let go', async ({ page, browser }) => {
  const { bo } = await together(page, browser);
  await shape(bo.page, 'Green').click();
  await expect(shape(page, 'Green').locator('.held-by')).toHaveText('Bo Diaz');
  await expect(page.getByRole('button', { name: 'Green (Bo Diaz is working on it)' })).toBeVisible();
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT.replace('.png', '-lock.png') });
  // It can be looked at, not changed: not by keys, not by dragging, not with its slide.
  await nudge(page, 'Green', 3);
  await expect(page.getByRole('alert')).toHaveText('Bo Diaz is working on that');
  const box = (await shape(page, 'Green').boundingBox())!;
  await page.mouse.move(box.x + 50, box.y + 50);
  await page.mouse.down();
  await page.mouse.move(box.x + 150, box.y + 90, { steps: 4 });
  await page.mouse.up();
  expect(await left(page, 'Green')).toBe(400);
  // Selecting something else puts the message away, so the next one is new.
  await shape(page, 'Red').click();
  await expect(page.getByRole('alert')).toHaveCount(0);
  await page.getByRole('button', { name: /^Slide 1:/ }).focus();
  await page.keyboard.press('Delete');
  await expect(page.getByRole('alert')).toHaveText('Bo Diaz is working on that');
  await expect(shape(page, 'Green')).toBeVisible();

  // It stays held while selected, and is free once something else is.
  await page.waitForTimeout(6_000);
  await expect(shape(page, 'Green').locator('.held-by')).toBeVisible();
  await shape(bo.page, 'Blue').click();
  await expect(shape(page, 'Green').locator('.held-by')).toBeHidden();
  await nudge(page, 'Green', 3);
  await expect.poll(() => left(bo.page, 'Green')).toBeGreaterThan(400);
  // Someone who leaves holds nothing.
  await bo.close();
  await expect(page.locator('.held-by')).toHaveCount(0, { timeout: 10_000 });
});

test('work done while the connection is down is kept, and so is the other person\'s', async ({ page, browser }) => {
  let drop = () => {};
  let down = false;
  await page.routeWebSocket(/\/live$/, (ws) => {
    if (down) return void ws.close({ code: 1012 });
    ws.connectToServer();
    drop = () => ws.close({ code: 1012 });
  });
  const { bo, saved } = await together(page, browser);
  down = true;
  drop();
  await expect(page.getByRole('list', { name: 'Also in this course' })).toBeHidden();
  await nudge(page, 'Red', 5);
  await nudge(bo.page, 'Blue', 5);
  await waitSaved(bo.page);
  const [red, blue] = [await left(page, 'Red'), await left(bo.page, 'Blue')];
  down = false;
  await expect.poll(() => left(page, 'Blue'), { timeout: 15_000 }).toBe(blue);
  await expect.poll(() => left(bo.page, 'Red'), { timeout: 15_000 }).toBe(red);
  await expect.poll(async () => (await saved()).map((b) => b.position.x), { timeout: 15_000 }).toEqual([red, 400, blue]);
  await bo.close();
});

test('a save by a program goes together with unsaved work, unless both changed the same thing', async ({ page }) => {
  const id = await shapes();
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}`, 'x-scormcraft-csrf': '1' } });
  const put = async (change: (blocks: any[]) => void) => {
    const { revision, course } = await savedCourse(id);
    change(course.scenes[0].slides[0].blocks);
    expect((await api.put(`/api/v1/tenants/${f.tenant}/courses/${id}`, { data: { revision, course } })).status()).toBe(200);
  };
  await page.goto(`/courses/${id}`);
  await nudge(page, 'Red', 3);
  const red = await left(page, 'Red');
  await put((b) => { b[2].position.x = 900; });
  await expect.poll(() => left(page, 'Blue')).toBe(900);
  await waitSaved(page);
  await expect.poll(async () => (await savedCourse(id)).course.scenes[0].slides[0].blocks.map((b: any) => b.position.x)).toEqual([red, 400, 900]);

  await nudge(page, 'Red', 3);
  await put((b) => { b[0].position.x = 5; });
  await expect(page.getByText(/Someone else saved revision/)).toBeVisible();
  expect((await savedCourse(id)).course.scenes[0].slides[0].blocks[0].position.x).toBe(5);
  await api.dispose();
});

test('someone who may only view sees changes come in, and saves nothing', async ({ page, browser }) => {
  const id = await shapes();
  const vi = await teammate(browser, 'Vi Lund', 'viewer');
  await page.goto(`/courses/${id}`);
  await vi.page.goto(`/courses/${id}`);
  await expect(page.getByRole('list', { name: 'Also in this course' })).toBeVisible();
  await nudge(page, 'Red', 4);
  const red = await left(page, 'Red');
  await expect.poll(() => left(vi.page, 'Red')).toBe(red);
  // Unsaved work of someone who has gone is for those who may edit.
  await page.close();
  await vi.page.waitForTimeout(8_000);
  await expect(vi.page.getByText(/Save failed/)).toHaveCount(0);
  await vi.close();
});

test('people write to each other, and ask someone to look at a slide', async ({ page, browser }) => {
  const { bo } = await together(page, browser);
  await page.getByRole('button', { name: /^Slide 3:/ }).click();
  await page.getByRole('button', { name: 'Chat', exact: true }).click();
  const chat = page.getByRole('region', { name: 'Chat' });
  const line = chat.getByRole('textbox', { name: 'Message' });
  await expect(line).toBeFocused();
  // Typing is only typing, whatever is selected on the slide.
  await page.keyboard.type('Hello <b>Bo</b>');
  await page.keyboard.press('Enter');
  await expect(chat.getByRole('log')).toContainText('Hello <b>Bo</b>');
  await expect(line).toHaveValue('');
  await expect(bo.page.getByRole('button', { name: 'Chat, 1 new' })).toBeVisible();

  await line.fill('Is this one right?');
  await chat.getByRole('button', { name: 'Ask Bo Diaz to look at slide 3' }).click();
  const asked = bo.page.getByRole('alert').filter({ hasText: 'asks you to look at slide 3' });
  await expect(asked).toContainText('Is this one right?');
  // Only the one who is asked gets the note.
  await expect(page.getByRole('alert')).toHaveCount(0);
  if (process.env.SHOT) await bo.page.screenshot({ path: process.env.SHOT.replace('.png', '-asked.png') });
  await asked.getByRole('button', { name: 'Go to slide 3' }).click();
  await expect(bo.page.getByRole('button', { name: /^Slide 3:/ })).toHaveAttribute('aria-current', 'true');
  await expect(asked).toBeHidden();

  await bo.page.getByRole('button', { name: 'Chat, 2 new' }).click();
  const theirs = bo.page.getByRole('region', { name: 'Chat' });
  await expect(theirs.getByRole('button', { name: 'Asked you to look at slide 3' })).toBeVisible();
  await expect(theirs.getByRole('log')).toContainText('Tess Tester');
  if (process.env.SHOT) {
    await page.screenshot({ path: process.env.SHOT.replace('.png', '-chat.png') });
    await bo.page.screenshot({ path: process.env.SHOT.replace('.png', '-chat2.png') });
  }
  // Nothing of the editor lies over it, in either interface.
  for (const p of [page, bo.page]) {
    expect(await p.locator('.chat-panel').evaluate((n) => {
      const r = n.getBoundingClientRect();
      const hidden = [];
      for (let y = r.top + 4; y < r.bottom; y += 8) if (!n.contains(document.elementFromPoint(r.left + 30, y))) hidden.push(y);
      return hidden;
    })).toEqual([]);
  }
  const bad = await new AxeBuilder({ page: bo.page }).include('.chat-panel').analyze();
  expect(bad.violations.map((v) => v.id)).toEqual([]);
  // Someone who comes back sees what was said, and isn't asked again.
  await bo.page.reload();
  await bo.page.getByRole('button', { name: 'Chat', exact: true }).click();
  await expect(theirs.getByRole('log')).toContainText('Is this one right?');
  await expect(bo.page.getByRole('alert')).toHaveCount(0);
  await bo.page.keyboard.press('Escape');
  await expect(theirs).toBeHidden();
  await bo.close();
});
