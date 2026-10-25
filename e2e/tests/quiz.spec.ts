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
