import { test, expect, greeting, importCourse, sample } from './helpers';

test('the Variables dialog lists the slides that use a variable, and goes to one', async ({ page }) => {
  const c = sample('customer-service');
  const v = '00000000-0000-4000-8000-0000000000f1';
  c.variables = [{ id: v, name: 'score', type: 'number', defaultValue: 0 }];
  const third = c.scenes[0].slides[2];
  third.triggers = [{ id: '00000000-0000-4000-8000-0000000000f2', event: { type: 'slideStart' },
    actions: [{ type: 'setVariable', variableId: v, value: 1, operator: 'add' }] }];
  const id = await importCourse(c);
  await page.goto(`/courses/${id}`);
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeVisible();

  await page.getByRole('button', { name: /Triggers: make the slide react/ }).click();
  await page.getByRole('button', { name: 'Variables', exact: true }).click();
  await page.getByRole('button', { name: /^Used in 1 trigger/ }).click();
  const places = page.getByRole('list', { name: 'Where score is used' });
  await expect(places.getByText(`Slide 3: ${third.name}`)).toBeVisible();
  await places.getByRole('button', { name: `Go to Slide 3: ${third.name}` }).click();

  await expect(places).toBeHidden();
  await expect(page.getByRole('button', { name: /^Slide 3:/ })).toHaveAttribute('aria-current', 'true');
});

test('the learner’s name is added once, with words for when there is none', async ({ page }) => {
  const c = greeting();
  c.variables = [];
  await page.goto(`/courses/${await importCourse(c)}`);
  await page.getByRole('button', { name: /Triggers: make the slide react/ }).click();
  await page.getByRole('button', { name: 'Variables', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Variables' });
  await dialog.getByRole('button', { name: '+ Add learner\'s name' }).click();
  await expect(dialog.getByRole('button', { name: '+ Add learner\'s name' })).toBeHidden();
  await dialog.getByRole('textbox', { name: 'When there is no name' }).first().fill('friend');
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
  await dialog.getByRole('button', { name: 'Done' }).click();
  await page.getByRole('button', { name: /^Preview/ }).first().click();
  await expect(page.getByText('Hello friend, or Learner').last()).toBeVisible();
});
