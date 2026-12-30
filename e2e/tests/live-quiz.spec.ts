import { test, expect, importCourse, sample } from './helpers';

const live = (p: any) => p.getByRole('region', { name: 'Live session' });
const chart = (p: any) => p.locator('.scormcraft-live-results');

test('the class answers a question together, and sees how it went when the trainer shows it', async ({ page, browser }) => {
  const course = sample('phishing-awareness');
  const slide = course.scenes.flatMap((s: any) => s.slides).find((s: any) => s.type === 'quiz');
  const text = (right: boolean): string => slide.question.choices.find((c: any) => c.correct === right).text.en;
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
  const join = async (name: string) => {
    const p = await (await browser.newContext({ storageState: { cookies: [], origins: [] } })).newPage();
    p.on('pageerror', (e) => errors.push(e.message));
    await p.goto(link);
    await p.getByLabel('Your name').fill(name);
    await p.getByRole('button', { name: 'Join', exact: true }).click();
    await expect(live(p)).toContainText('Your trainer changes the slides.');
    return p;
  };
  const [bo, cy] = [await join('Bo'), await join('Cy')];

  await trainer.getByRole('button', { name: /Exam question 1/ }).first().click();
  await expect(live(trainer)).toContainText('0 of 2 have answered');
  const answer = async (p: any, right: boolean) => {
    await p.getByLabel(text(right)).first().check();
    await p.getByRole('button', { name: 'Submit' }).click();
    await expect(live(p)).toContainText('Your answer is in.');
  };
  await answer(bo, false);
  await answer(cy, true);
  await expect(live(trainer)).toContainText('2 of 2 have answered');
  // Nobody is told how it went yet, and the answer stands.
  await expect(bo.getByText('Not quite')).toHaveCount(0);
  await expect(bo.locator('.scormcraft-asked[inert]')).toHaveCount(1);
  await expect(chart(bo)).toHaveCount(0);

  await live(trainer).getByRole('button', { name: 'Show results' }).click();
  for (const p of [trainer, bo, cy]) {
    await expect(chart(p)).toContainText('1 of 2 right');
    await expect(chart(p).locator('.right')).toContainText(text(true));
    await expect(chart(p)).not.toContainText('Cy');
  }
  await expect(live(trainer)).toContainText('2 here, 2 done with this slide');
  await live(trainer).getByRole('button', { name: 'Show the leaderboard' }).click();
  await expect(chart(bo)).toContainText('First with the right answer: Cy');
  await expect(chart(bo).locator('ol li')).toHaveText([/^Cy\s*1$/]);
  if (process.env.SHOT) {
    await trainer.screenshot({ path: process.env.SHOT.replace('.png', '-quiz-trainer.png') });
    await bo.screenshot({ path: process.env.SHOT.replace('.png', '-quiz-learner.png') });
  }

  // On to the next question: a clean slate, and an answer the trainer never
  // shows counts all the same.
  await trainer.getByRole('button', { name: /Exam question 2/ }).first().click();
  await expect(chart(cy)).toHaveCount(0);
  await expect(live(trainer)).toContainText('0 of 2 have answered');
  await cy.getByRole('radio').or(cy.getByRole('checkbox')).first().check();
  await cy.getByRole('button', { name: 'Submit' }).click();
  await expect(live(trainer)).toContainText('1 of 2 have answered');
  await trainer.getByRole('button', { name: /^Results/ }).first().click();
  await expect(cy.locator('.scormcraft-results')).toContainText('%');
  await expect(cy.locator('.scormcraft-results')).not.toContainText(/^0%/);
  await expect(bo.locator('.scormcraft-results')).toContainText('0%');
  expect(errors).toEqual([]);
  await bo.context().close();
  await cy.context().close();
});
