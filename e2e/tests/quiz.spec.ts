import { test, expect, importCourse, openCourse, sample, savedCourse, waitSaved } from './helpers';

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

test('several questions on one slide: asked in the order set, each says how it went, and Continue waits for the rest', async ({ page }) => {
  const id = await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Add a question slide' }).click();
  await page.getByRole('menuitem', { name: /Question pool from slides/ }).click();
  const dialog = page.getByRole('dialog', { name: 'Question pool from slides' });
  await dialog.getByRole('checkbox').nth(0).check();
  await dialog.getByRole('checkbox').nth(1).check();
  await dialog.getByRole('checkbox', { name: 'Ask all of them, in this order' }).check();
  await dialog.getByRole('button', { name: /Make the pool/ }).click();
  await waitSaved(page);
  const prompts = (c: any) => c.questionPools[0].questions.map((q: any) => q.prompt.en);
  const before = (await savedCourse(id)).course;
  expect(before.questionPools[0]).toMatchObject({ inOrder: true, drawCount: 2 });

  // Put the second question first, in the Format pane.
  if (!(await page.locator('.studio-inspector').isVisible())) await page.locator('.statusbar').getByRole('button', { name: 'Format', exact: true }).click();
  await page.getByRole('button', { name: 'Move question 2 up' }).click();
  await waitSaved(page);
  const course = (await savedCourse(id)).course;
  expect(prompts(course)).toEqual(prompts(before).reverse());

  // Play it: the preview opens on the slide being edited.
  await page.getByRole('button', { name: 'Preview', exact: true }).click();
  const asked = page.locator('.scormcraft-player .scormcraft-asked');
  await expect(asked).toHaveCount(2);
  for (const [i, prompt] of prompts(course).entries()) await expect(asked.nth(i)).toContainText(prompt);
  // Answer the first. The other is still to do, so Continue stays here.
  const answer = async (i: number) => {
    await asked.nth(i).locator('input').first().check({ force: true });
    await asked.nth(i).getByRole('button', { name: 'Submit' }).click();
    await expect(asked.nth(i).locator('.scormcraft-verdict')).toHaveText(/Correct|Not quite/);
    await page.locator('.scormcraft-player').getByRole('button', { name: /^Continue$/ }).click();
  };
  await answer(0);
  await expect(asked).toHaveCount(2);
  await expect(asked.nth(1).locator('.scormcraft-verdict')).toHaveCount(0);
  await answer(1);
  // On to the next slide, which asks one question.
  await expect(asked).toHaveCount(1);
});

test('feedback can be a layer of the slide: it has the slide to itself, then gives the question back', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: 'Add a question slide' }).click();
  await page.getByRole('menuitem', { name: 'Multiple choice' }).click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  await page.getByRole('combobox', { name: 'Tries' }).selectOption({ label: '2 tries' });
  const told = page.getByText('What learners are told');
  await told.click();
  await page.getByRole('combobox', { name: 'After a wrong answer with tries left, show' }).selectOption({ label: 'A new layer\u2026' });
  await waitSaved(page);
  const slide = allSlides(await savedCourse(id)).find((s: any) => s.question?.feedback?.tryAgainLayer);
  expect(slide.layers.map((l: any) => l.id)).toEqual([slide.question.feedback.tryAgainLayer]);
  const wrong = slide.question.choices.findIndex((c: any) => !c.correct);

  await page.getByRole('button', { name: 'Preview', exact: true }).click();
  const player = page.locator('.scormcraft-player');
  const answers = player.locator('.scormcraft-quiz input');
  await answers.nth(wrong).check({ force: true });
  await player.getByRole('button', { name: 'Submit' }).click();
  const layer = player.locator('.scormcraft-layer');
  await expect(layer).toContainText('Not quite');
  await expect(player.getByRole('alertdialog')).toHaveCount(0);
  await expect(player.locator('.scormcraft-quiz')).toBeHidden();
  await layer.getByRole('button', { name: 'Try again' }).click();
  await expect(layer).toHaveCount(0);
  await expect(answers.nth(wrong)).not.toBeChecked();
  await expect(answers.first()).toBeFocused();
});

test('a sequence question: written in order, answered shuffled, by mouse and by keyboard', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: 'Add a question slide' }).click();
  await page.getByRole('menuitem', { name: 'Sequence', exact: true }).click();
  await page.getByRole('button', { name: 'Format', exact: true }).last().click();
  const step = (n: number) => page.getByRole('textbox', { name: `Step ${n}`, exact: true });
  await step(1).fill('Aim');
  await step(2).fill('Pull');
  await step(3).fill('Squeeze');
  await page.getByRole('button', { name: '+ Step' }).click();
  await step(4).fill('Sweep');
  await page.getByRole('button', { name: 'Move step 2 up' }).click();
  await expect(step(1)).toHaveValue('Pull');
  await waitSaved(page);
  const q = allSlides(await savedCourse(id)).map((s: any) => s.question).find((q: any) => q?.type === 'sequence');
  const order = ['Pull', 'Aim', 'Squeeze', 'Sweep'];
  expect(q.steps.map((s: any) => s.text.en)).toEqual(order);

  await page.getByRole('button', { name: 'Preview', exact: true }).click();
  const player = page.locator('.scormcraft-player');
  const tile = (name: string) => player.getByRole('button', { name, exact: true });
  const shown = await player.locator('.scormcraft-tile').allTextContents();
  expect([...shown].sort()).toEqual([...order].sort());
  expect(shown).not.toEqual(order);

  // Not every step placed: no try is used up.
  await player.getByRole('button', { name: 'Submit' }).click();
  await expect(player.getByRole('alertdialog')).toHaveCount(0);

  // The first by dragging, the rest from the keyboard.
  const place = (n: number) => player.getByRole('group', { name: `Step ${n}`, exact: true });
  const from = (await tile('Pull').boundingBox())!;
  const to = (await place(1).boundingBox())!;
  await page.mouse.move(from.x + 10, from.y + 10);
  await page.mouse.down();
  await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2, { steps: 8 });
  await page.mouse.up();
  await expect(place(1).locator('.scormcraft-tile')).toHaveText('Pull');
  for (const [i, name] of order.entries()) {
    if (i === 0) continue;
    await tile(name).focus();
    await page.keyboard.press('Enter');
    await player.getByRole('button', { name: `Put “${name}” in “Step ${i + 1}”` }).focus();
    await page.keyboard.press('Enter');
    await expect(place(i + 1).locator('.scormcraft-tile')).toHaveText(name);
    // The focus follows it, a moment later.
    await expect(tile(name)).toBeFocused();
    if (i === 2 && process.env.E2E_SHOTS) await page.screenshot({ path: `${process.env.E2E_SHOTS}/Sequence.png` });
  }
  await player.getByRole('button', { name: 'Submit' }).click();
  await expect(player.getByRole('alertdialog')).toContainText('Correct');
});

// The question's own Submit button used to stop the player here.
test('an answer can send the learner to another slide', async ({ page }) => {
  const c = sample('phishing-awareness');
  const slides = allSlides({ course: c });
  slides[8].triggers = [{ id: '0000aaaa-0000-4000-8000-000000000002', event: { type: 'quizFail' }, actions: [{ type: 'goToSlide', slideId: slides[3].id }] }];
  const id = await importCourse(c);
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: /^Slide 9:/ }).click();
  await page.keyboard.press('Shift+F5');
  const show = page.getByRole('dialog', { name: 'Slide show' });
  await expect(show.getByText('9 / 12')).toBeVisible();
  await show.getByText(/^Click the link quickly/).click();
  await show.getByRole('button', { name: /^Submit/ }).click();
  await expect(show.getByText('4 / 12')).toBeVisible();
});
