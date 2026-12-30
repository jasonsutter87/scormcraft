import { randomUUID } from 'crypto';
import { test, expect, importCourse, sample } from './helpers';

const live = (p: any) => p.getByRole('region', { name: 'Live session' });

test('a team shares a slide: moves, locked pieces, and one answer', async ({ page, browser }) => {
  const course = sample('phishing-awareness');
  const slides = course.scenes.flatMap((s: any) => s.slides);
  // A scenario in a layer, and a board to sort.
  const [button, layer, shown] = [randomUUID(), randomUUID(), randomUUID()];
  course.navigation = { ...course.navigation, mode: 'linear' };
  const box = (x: number) => ({ position: { x, y: 560 }, size: { width: 200, height: 50 }, layerOrder: 90 });
  slides[1].blocks.push({ id: button, type: 'button', label: { en: 'Ask Sam' }, ...box(80) });
  slides[1].layers = [{ id: layer, name: 'Sam', visible: false, blocks: [{ id: shown, type: 'button', label: { en: 'Sam says no' }, ...box(400) }] }];
  const site = randomUUID();
  slides[1].blocks.push({ id: site, type: 'button', label: { en: 'Our policy' }, ...box(720) });
  slides[1].triggers = [{ id: randomUUID(), event: { type: 'click', targetId: site }, actions: [{ type: 'openUrl', url: 'https://policy.example/', target: '_blank' }] }, { id: randomUUID(), event: { type: 'click', targetId: button }, actions: [{ type: 'showLayer', layerId: layer }] }];
  const quiz = slides.find((s: any) => s.type === 'quiz');
  const items = ['Odd sender', 'Known sender'].map((en, i) => ({ id: randomUUID(), label: { en }, zone: ['bad', 'good'][i] }));
  const { id: qid, points } = quiz.question;
  quiz.question = { id: qid, type: 'drag-drop', points, prompt: { en: 'Sort these' }, items, zones: [{ id: 'bad', label: { en: 'Suspicious' } }, { id: 'good', label: { en: 'Fine' } }] };

  const id = await importCourse(course);
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'File', exact: true }).click();
  const file = page.getByRole('dialog', { name: 'File' });
  await file.getByRole('button', { name: 'Export', exact: true }).click();
  await file.getByRole('button', { name: 'Create a link' }).click();
  await file.getByRole('button', { name: 'Start a live session' }).click();
  const link = await file.getByRole('textbox', { name: 'Link to the live session' }).inputValue();
  const [trainer] = await Promise.all([page.context().waitForEvent('page'), file.getByRole('link', { name: 'Open your page and lead the session' }).click()]);
  const errors: string[] = [];
  trainer.on('pageerror', (e) => errors.push(e.message));
  let cut = async () => {};
  let byHand = (_: any) => {};
  const join = async (name: string) => {
    const context = await browser.newContext({ storageState: { cookies: [], origins: [] } });
    await context.route('https://policy.example/**', (r) => r.fulfill({ body: 'policy' }));
    const p = await context.newPage();
    p.on('pageerror', (e) => errors.push(e.message));
    await p.routeWebSocket(/\/live$/, (ws) => {
      const server = ws.connectToServer();
      if (name === 'Bo') byHand = (act) => server.send(JSON.stringify({ type: 'act', act: JSON.stringify({ from: 1, n: 1, ...act }) }));
      if (name === 'Cy') cut = async () => { await server.close(); await ws.close({ code: 3000, reason: 'cut' }); };
    });
    await p.goto(link);
    await p.getByLabel('Your name').fill(name);
    await p.getByRole('button', { name: 'Join', exact: true }).click();
    await expect(live(p)).toContainText('Your trainer changes the slides.');
    return p;
  };
  // Two teams of two: Bo and Di, Cy and Ed.
  const bo = await join('Bo'), cy = await join('Cy'), di = await join('Di'), ed = await join('Ed');
  const teams = async () => {
    await live(trainer).getByRole('button', { name: 'Make teams' }).click();
    await live(trainer).getByLabel('People in a team').fill('2');
    await live(trainer).getByRole('button', { name: 'Start' }).click();
    await expect(live(bo)).toContainText('Team 1: Bo, Di.');
    await expect(live(cy)).toContainText('Team 2: Cy, Ed.');
  };

  await trainer.getByRole('button', { name: /How this course works/ }).first().click();
  await expect(di.getByRole('button', { name: 'Ask Sam' })).toBeVisible();
  await teams();
  // A page from the web opens for whoever asked for it only.
  await bo.getByRole('button', { name: 'Our policy' }).click();
  await expect.poll(() => bo.context().pages().length).toBe(2);
  byHand({ slide: slides[1].id, what: { input: { type: 'click', blockId: button } } });
  for (const p of [bo, di]) await expect(p.getByRole('button', { name: 'Sam says no' })).toBeVisible();
  // Messages written by hand work, then, but lead nobody to a slide that is still closed.
  byHand({ slide: slides.at(-1).id, what: { input: { type: 'next' } } });
  await di.waitForTimeout(1000);
  for (const p of [bo, di]) await expect(p.getByRole('button', { name: 'Sam says no' })).toBeVisible();
  for (const p of [cy, ed, trainer]) await expect(p.getByRole('button', { name: 'Sam says no' })).toHaveCount(0);
  expect(di.context().pages()).toHaveLength(1);

  // The next slide brings the class together again.
  await trainer.getByRole('button', { name: /Exam question 1/ }).first().click();
  await expect(live(bo)).toContainText('Your trainer changes the slides.');
  await expect(live(trainer)).toContainText('0 of 4 have answered');
  await teams();
  const tile = (p: any, name: string) => p.locator('.scormcraft-tile', { hasText: name });
  const place = (p: any, name: string) => p.getByRole('group', { name, exact: true });
  // Cy picks one up: Ed can't, and Bo's team doesn't see it.
  await tile(cy, 'Odd sender').click();
  await expect(tile(ed, 'Odd sender')).toBeDisabled();
  await expect(tile(ed, 'Odd sender')).toContainText('Cy');
  await expect(tile(bo, 'Odd sender')).toBeEnabled();
  if (process.env.SHOT) await ed.screenshot({ path: process.env.SHOT.replace('.png', '-teams.png') });
  await place(cy, 'Suspicious').getByRole('button', { name: /^Put/ }).click();
  for (const p of [cy, ed]) await expect(tile(place(p, 'Suspicious'), 'Odd sender')).toBeEnabled();
  await expect(tile(place(bo, 'Suspicious'), 'Odd sender')).toHaveCount(0);

  // Ed drags the other one, while Cy's connection has dropped.
  await cut();
  await expect(live(ed)).toContainText('Team 2: Ed.');
  await tile(ed, 'Known sender').dragTo(place(ed, 'Fine'));
  await expect(tile(place(ed, 'Fine'), 'Known sender')).toBeVisible();
  await expect(live(cy)).toContainText('Team 2: Cy, Ed.');
  await expect(tile(place(cy, 'Fine'), 'Known sender')).toBeVisible();
  await expect(tile(place(cy, 'Suspicious'), 'Odd sender')).toBeVisible();

  // One submits, and it is both of theirs.
  await ed.getByRole('button', { name: 'Submit' }).click();
  for (const p of [cy, ed]) await expect(p.getByRole('alertdialog', { name: 'Correct' })).toBeVisible();
  await expect(bo.getByRole('alertdialog')).toHaveCount(0);
  if (process.env.SHOT) await trainer.screenshot({ path: process.env.SHOT.replace('.png', '-teams-trainer.png') });
  await live(trainer).getByRole('button', { name: 'End the teams' }).click();
  await expect(live(bo)).toContainText('Your trainer changes the slides.');
  expect(errors).toEqual([]);
  for (const p of [bo, cy, di, ed]) await p.context().close();
});
