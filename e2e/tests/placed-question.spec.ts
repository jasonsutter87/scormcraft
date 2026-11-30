import { test, expect, importCourse, sample } from './helpers';

// A question laid out on its slide, as an imported Storyline quiz is: the
// choices sit where they were drawn and the slide's own button submits.
test('a placed question is answered on the slide and its own Submit button grades it', async ({ page }) => {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  c.scenes[1].locked = false;
  const slides = c.scenes.flatMap((s: any) => s.slides);
  const quiz = slides[9];
  const q = quiz.question;
  q.placement = {
    choices: q.choices.map((_: any, i: number) => ({ position: { x: 60, y: 200 + i * 50 }, size: { width: 700, height: 40 } })),
    style: { fontFamily: 'Montserrat', fontSize: 18, color: '#222222' },
    accent: '#29b494',
  };
  const submit = '0000aaaa-0000-4000-8000-000000000001';
  quiz.blocks = [...(quiz.blocks ?? []), {
    id: submit, type: 'button', label: { en: 'Check my answer' }, action: { type: 'submit' },
    position: { x: 60, y: 440 }, size: { width: 200, height: 44 }, layerOrder: 50,
  }];
  const id = await importCourse(c);
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'Present' }).click();
  const show = page.getByRole('dialog', { name: 'Slide show' });
  await expect(show.locator('.scormcraft-player')).toBeVisible();
  await show.getByRole('button', { name: /Exam question 2/ }).click();
  await expect(show.getByText('10 / 12')).toBeVisible();

  // No floating question panel: the choices are on the stage.
  await expect(show.getByRole('region', { name: 'Questions' })).toHaveCount(0);
  const right = q.choices.find((ch: any) => ch.correct).text.en;
  const choice = show.locator('.scormcraft-placed-choice', { hasText: right });
  await expect(choice).toBeVisible();
  if (process.env.PLACED_SHOT) await page.screenshot({ path: process.env.PLACED_SHOT.replace('.png', '-before.png') });
  await choice.click();
  await expect(choice.locator('input')).toBeChecked();
  await show.getByRole('button', { name: 'Check my answer' }).click();
  await expect(page.getByRole('dialog').filter({ hasText: 'Correct' }).getByRole('button', { name: 'Continue' })).toBeVisible();
  if (process.env.PLACED_SHOT) await page.screenshot({ path: process.env.PLACED_SHOT });
});
