import { test, expect, importCourse, sample } from './helpers';

test('a class joins with a code and follows its trainer', async ({ page, browser }) => {
  const id = await importCourse(sample('phishing-awareness'));
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'File', exact: true }).click();
  const file = page.getByRole('dialog', { name: 'File' });
  await file.getByRole('button', { name: 'Export', exact: true }).click();
  await file.getByRole('button', { name: 'Create a link' }).click();
  await file.getByRole('button', { name: 'Start a live session' }).click();
  const link = await file.getByRole('textbox', { name: 'Link to the live session' }).inputValue();
  const code = link.split('/').at(-2)!;
  await expect(file.getByText(code, { exact: true })).toBeVisible();
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT.replace('.png', '-studio.png') });
  const [trainer] = await Promise.all([page.context().waitForEvent('page'), file.getByRole('link', { name: 'Open your page and lead the session' }).click()]);

  // A learner with no account types the code, badly at first.
  const errors: string[] = [];
  const learner = await (await browser.newContext({ storageState: { cookies: [], origins: [] } })).newPage();
  for (const p of [trainer, learner]) p.on('pageerror', (e) => errors.push(e.message));
  let cut = async () => {};
  let connections = 0;
  await learner.routeWebSocket(/\/live$/, (ws) => {
    const server = ws.connectToServer();
    connections++;
    cut = async () => { await server.close(); await ws.close({ code: 3000, reason: 'cut' }); };
  });
  await learner.goto('/join');
  await learner.getByLabel('The code your trainer gave you').fill('ZZZZZZZZ');
  await learner.getByRole('button', { name: 'Join' }).click();
  await expect(learner.getByRole('alert')).toContainText('no session with that code');
  await learner.getByLabel('The code your trainer gave you').fill(code.toLowerCase());
  await learner.getByRole('button', { name: 'Join' }).click();
  await learner.getByLabel('Your name').fill('Bo');
  await learner.getByRole('button', { name: 'Join', exact: true }).click();

  const bar = trainer.getByRole('region', { name: 'Live session' });
  const line = learner.getByRole('region', { name: 'Live session' });
  await expect(bar).toContainText(code);
  await expect(bar).toContainText('1 here');
  await expect(line).toContainText('Your trainer changes the slides.');

  // The trainer moves, and the learner's player with them.
  const at = async (p: any) => p.evaluate(() => document.querySelector('[data-slide-id]')?.getAttribute('data-slide-id'));
  const first = await at(learner);
  await trainer.getByRole('button', { name: /^(Next|Start)/ }).first().click();
  await expect.poll(async () => at(learner)).not.toBe(first);
  expect(await at(learner)).toBe(await at(trainer));
  if (process.env.SHOT) {
    await trainer.screenshot({ path: process.env.SHOT.replace('.png', '-trainer.png') });
    await learner.screenshot({ path: process.env.SHOT.replace('.png', '-learner.png') });
  }

  // Let go, look around, and be brought back.
  await bar.getByRole('button', { name: 'Let learners look around' }).click();
  await expect(line).toContainText('look around on your own');
  await learner.getByRole('button', { name: /^Previous/ }).first().click();
  await expect.poll(async () => at(learner)).toBe(first);
  await bar.getByRole('button', { name: 'Bring everyone back' }).click();
  await expect.poll(async () => at(learner)).toBe(await at(trainer));

  // A lost connection comes back as the same person.
  await cut();
  await expect.poll(() => connections).toBe(2);
  await expect(line).toContainText('Your trainer changes the slides.');
  await bar.getByRole('button', { name: 'Learners', exact: true }).click();
  const list = trainer.getByRole('dialog', { name: 'Learners' });
  await expect(list.getByRole('listitem')).toHaveCount(1);
  await expect(list.getByRole('listitem')).toContainText('Bo');
  await expect(list.getByRole('listitem')).toContainText('Slide 2 of 12');
  if (process.env.SHOT) await trainer.screenshot({ path: process.env.SHOT.replace('.png', '-list.png') });
  await list.getByRole('button', { name: 'Close' }).click();

  await bar.getByRole('button', { name: 'End the session' }).click();
  await bar.getByRole('button', { name: 'End it for everyone' }).click();
  await expect(line).toContainText('The live session is over');
  await line.getByRole('button', { name: 'Dismiss' }).click();
  await expect(line).toHaveCount(0);
  expect(errors).toEqual([]);
  await learner.context().close();
});
