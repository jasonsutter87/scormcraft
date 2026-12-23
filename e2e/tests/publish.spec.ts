import { createServer } from 'http';
import { test, expect, importCourse, sample, savedCourse, waitSaved } from './helpers';

async function exportPage(page: any) {
  await page.getByRole('button', { name: 'File', exact: true }).click();
  const file = page.getByRole('dialog', { name: 'File' });
  await file.getByRole('button', { name: 'Export', exact: true }).click();
  return file;
}

test('a course is shared by link, walled off from the studio, and taken down again', async ({ page, browser }) => {
  const id = await importCourse(sample('phishing-awareness'));
  await page.goto(`/courses/${id}`);
  let file = await exportPage(page);
  await file.getByRole('button', { name: 'Create a link' }).click();
  const url = await file.getByRole('textbox', { name: 'Link to the course' }).inputValue();
  expect(url).toMatch(/^http.*\/play\/[\w-]+\/$/);
  const code = await file.getByRole('textbox', { name: 'Code to show the course in another website' }).inputValue();
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });

  // Someone with no account.
  const visitor = await (await browser.newContext({ storageState: { cookies: [], origins: [] } })).newPage();
  const errors: string[] = [];
  visitor.on('pageerror', (e) => errors.push(e.message));
  await visitor.goto(url);
  const next = visitor.getByRole('button', { name: /^(Next|Start)/ }).first();
  await expect(next).toBeVisible();
  await expect(visitor.locator('.scormcraft-error')).toHaveCount(0);
  await next.click();

  // In another site's page, by the code the studio gave.
  const intranet = createServer((_, res) => res.setHeader('content-type', 'text/html').end(`<h1>Intranet</h1>${code}`));
  await new Promise<void>((done) => intranet.listen(0, '127.0.0.1', done));
  await visitor.goto(`http://127.0.0.1:${(intranet.address() as any).port}/`);
  await expect(visitor.frameLocator('iframe').getByRole('button', { name: /^(Next|Start)/ }).first()).toBeVisible();
  if (process.env.SHOT) await visitor.screenshot({ path: process.env.SHOT.replace('.png', '-framed.png') });
  intranet.close();
  expect(errors).toEqual([]);

  // Its author, signed in, opens it: scripts in the course can't be them.
  const own = await page.context().newPage();
  expect((await own.request.get('/api/v1/me')).status()).toBe(200);
  await own.goto(url);
  const reach = await own.evaluate(async () => {
    const tried = async (f: () => any) => { try { return String(await f()); } catch { return 'refused'; } };
    return {
      origin: self.origin,
      cookies: await tried(() => document.cookie),
      storage: await tried(() => localStorage.length),
      api: await tried(async () => (await fetch('/api/v1/me', { credentials: 'include' })).status),
    };
  });
  expect(reach).toEqual({ origin: 'null', cookies: 'refused', storage: 'refused', api: 'refused' });
  await own.close();

  // An older version, from History.
  const before = (await savedCourse(id)).revision;
  await file.getByRole('button', { name: 'Back to the course' }).click();
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  await page.keyboard.press('Control+d');
  await waitSaved(page);
  await expect.poll(async () => (await savedCourse(id)).revision).toBeGreaterThan(before);
  file = await exportPage(page);
  await expect(file.getByText('You have changed the course since.')).toBeVisible();
  await file.getByRole('button', { name: 'Publish the latest version' }).click();
  await expect(file.getByText('You have changed the course since.')).toHaveCount(0);
  await file.getByRole('button', { name: 'History', exact: true }).click();
  await file.getByRole('button', { name: `Publish version ${before} at the course's link` }).click();
  await expect(file.getByText(`Version ${before} is on the shared page now.`)).toBeVisible();

  await file.getByRole('button', { name: 'Export', exact: true }).click();
  await file.getByRole('button', { name: 'Stop sharing…' }).click();
  await file.getByRole('button', { name: /^Stop sharing: / }).click();
  await expect(file.getByRole('button', { name: 'Create a link' })).toBeVisible();
  await visitor.goto(url);
  await expect(visitor.getByRole('heading', { name: /This course isn.t here/ })).toBeVisible();
  await visitor.context().close();
});
