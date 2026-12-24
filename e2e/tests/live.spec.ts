import { request, type Page } from '@playwright/test';
import { BASE } from '../playwright.config';
import { expect, fixture, freshCourse, test } from './helpers';

/** A second person in the fixture's organisation, with a page of their own. */
async function teammate(browser: any, name: string): Promise<{ page: Page; close: () => Promise<void>; id: string }> {
  const f = fixture();
  const email = `${name.toLowerCase().replace(' ', '-')}-${Date.now()}@scormcraft.test`;
  const password = 'correct horse battery';
  const api = await request.newContext({ baseURL: BASE });
  const signup = await api.post('/api/v1/auth/signup', { data: { email, password, name, organization: name } });
  expect(signup.status()).toBe(201);
  const me = await signup.json();
  const owner = { Authorization: `Bearer ${f.token}`, 'x-scormcraft-csrf': '1' };
  const added = await api.post(`/api/v1/tenants/${f.tenant}/members`, { headers: owner, data: { email, role: 'author' } });
  expect(added.ok()).toBe(true);
  const { link, token } = await added.json();
  const joined = await api.post('/api/v1/invitations/accept', {
    headers: { Authorization: `Bearer ${me.token}`, 'x-scormcraft-csrf': '1' },
    data: { token: token ?? link.split('#')[1] },
  });
  expect(joined.ok()).toBe(true);
  // Signed in with the cookie the sign-up set.
  const context = await browser.newContext({ storageState: await api.storageState() });
  await api.dispose();
  return { page: await context.newPage(), close: () => context.close(), id: me.me.user.id };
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
