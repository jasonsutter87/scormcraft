import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

const allSlides = (c: any) => c.course.scenes.flatMap((s: any) => s.slides);

test('a multiple-choice question is added, edited and given a review slide', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: 'Add a question slide' }).click();
  await page.getByRole('menuitem', { name: 'Multiple choice' }).click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  const prompt = page.getByRole('textbox', { name: 'Prompt' });
  await prompt.fill('Which response shows ownership?');
  await page.getByRole('combobox', { name: 'Review slide when wrong' }).selectOption({ label: 'Welcome' });
  await waitSaved(page);
  const q = allSlides(await savedCourse(id)).find((s: any) => s.type === 'quiz' && s.question.prompt.en === 'Which response shows ownership?');
  expect(q, 'the new question').toBeTruthy();
  expect(q.question.remediation?.slideId).toBe(allSlides(await savedCourse(id))[0].id);
});

test('quiz slides become a question pool', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Add a question slide' }).click();
  await page.getByRole('menuitem', { name: /Question pool from slides/ }).click();
  const dialog = page.getByRole('dialog', { name: 'Question pool from slides' });
  const boxes = dialog.getByRole('checkbox');
  await boxes.nth(0).check();
  await boxes.nth(1).check();
  await dialog.getByRole('button', { name: /Make the pool \(2 questions\)/ }).click();
  await waitSaved(page);
  const c = (await savedCourse(id)).course;
  expect(c.questionPools?.length).toBe(1);
  expect(c.questionPools[0].questions.length).toBe(2);
  expect(allSlides({ course: c }).some((s: any) => s.type === 'quiz-pool')).toBe(true);
});

test('questions can be a knowledge check', async ({ page }) => {
  const id = await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: 'File' }).click();
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.getByRole('combobox', { name: 'Questions are' }).selectOption({ label: 'Knowledge check (practice)' });
  await waitSaved(page);
  expect((await savedCourse(id)).course.scoring?.mode).toBe('knowledge-check');
});

test('matching, fill-in-the-blank and drag-and-drop questions are authored in the Format pane', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  const add = async (kind: string) => {
    await page.getByRole('button', { name: 'Add a question slide' }).click();
    await page.getByRole('menuitem', { name: kind, exact: true }).click();
  };
  await add('Matching');
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  await page.getByRole('textbox', { name: 'Term 1' }).fill('Empathy');
  await page.getByRole('textbox', { name: 'Match 1' }).fill('Naming the feeling');
  await page.getByRole('button', { name: '+ Pair' }).click();
  await expect(page.getByRole('textbox', { name: 'Term 3' })).toBeVisible();

  await add('Fill in the blank');
  await page.getByRole('textbox', { name: 'Accepted answer 1' }).fill('refund');
  await page.getByRole('button', { name: '+ Answer' }).click();
  await page.getByRole('textbox', { name: 'Accepted answer 2' }).fill('a refund');

  await add('Drag and drop');
  await page.getByRole('button', { name: '+ Zone' }).click();
  await page.getByRole('textbox', { name: 'Zone 3' }).fill('Escalate');
  await page.getByRole('combobox', { name: 'Zone for item 1' }).selectOption({ label: 'Escalate' });
  await waitSaved(page);

  const qs = allSlides(await savedCourse(id)).filter((s: any) => s.type === 'quiz').map((s: any) => s.question);
  const matching = qs.find((q: any) => q.type === 'matching');
  expect(matching.pairs.length).toBe(3);
  expect(matching.pairs[0]).toMatchObject({ prompt: { en: 'Empathy' }, match: { en: 'Naming the feeling' } });
  const blank = qs.find((q: any) => q.type === 'fill-in-blank');
  expect(blank.acceptedAnswers.map((a: any) => a.value)).toEqual(['refund', 'a refund']);
  const drag = qs.find((q: any) => q.type === 'drag-drop');
  expect(drag.zones.length).toBe(3);
  expect(drag.items[0].zone).toBe(drag.zones[2].id);
});
