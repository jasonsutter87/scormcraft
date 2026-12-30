import { test, expect, importCourse, sample } from './helpers';

test('pictures of a program become a demo, a try and a test', async ({ page, crashes }) => {
  // Two pictures of a pretend program.
  const picture = async (color: string, word: string) => {
    await page.setContent(`<body style="margin:0;background:${color};font:60px sans-serif">${word}</body>`);
    return page.screenshot();
  };
  const files = [
    { name: '1.png', mimeType: 'image/png', buffer: await picture('#cde', 'File') },
    { name: '2.png', mimeType: 'image/png', buffer: await picture('#dec', 'Opened') },
  ];
  const c = sample('customer-service');
  c.scenes = [{ ...c.scenes[0], slides: [c.scenes[0].slides[0]] }];
  await page.goto(`/courses/${await importCourse(c)}`);
  await page.getByRole('button', { name: 'Add a question slide' }).click();
  await page.getByRole('menuitem', { name: 'Software simulation…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Software simulation' });
  // A browser can't record other programs.
  await expect(dialog.getByRole('button', { name: 'Record the screen…' })).toHaveCount(0);
  await dialog.getByLabel('Add pictures of the program').setInputFiles([{ name: 'x.png', mimeType: 'image/png', buffer: Buffer.from('no') }]);
  await expect(dialog.getByRole('alert')).toContainText('couldn\'t be read');
  await dialog.getByLabel('Add pictures of the program').setInputFiles(files.reverse());
  await expect(dialog.getByRole('button', { name: /^Step \d/ })).toHaveCount(2);

  await dialog.getByRole('textbox', { name: 'What to do in this step' }).fill('Open the File menu');
  await dialog.getByRole('checkbox', { name: 'The learner clicks somewhere to go on' }).check();
  const area = dialog.getByRole('button', { name: 'Click here' });
  const before = (await area.boundingBox())!;
  await area.focus();
  await page.keyboard.press('Shift+ArrowLeft');
  await expect.poll(async () => (await area.boundingBox())!.x).toBeLessThan(before.x);
  await dialog.getByRole('button', { name: 'Cover something private' }).click();
  await expect(dialog.getByRole('button', { name: 'Covered 1' })).toBeVisible();
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });

  // Work isn't lost by a slip.
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await dialog.getByRole('button', { name: 'Keep working' }).click();
  await dialog.getByRole('checkbox', { name: /^A test/ }).check();
  await dialog.getByRole('button', { name: 'Add 4 slide(s)' }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByRole('button', { name: /^Slide 5:/ })).toBeVisible();

  // Played from the first of them.
  await page.getByRole('button', { name: /^Preview/ }).first().click();
  const player = page.locator('.scormcraft-player');
  const next = player.getByRole('button', { name: 'Next slide' });
  await expect(player.getByText('Open the File menu')).toBeVisible();
  await player.getByRole('button', { name: 'Somewhere else in the program' }).click({ position: { x: 5, y: 5 } });
  await expect(player.getByText(/^Not there\. Click the marked place/)).toBeVisible();
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT.replace('.png', '-try.png') });
  // The mark lies over the place to click, and does the same.
  await player.getByRole('button', { name: 'Click here' }).click();
  await expect(player.getByRole('img', { name: 'Try it, step 2' })).toBeVisible();
  await next.click();
  // The test has no way round it.
  await expect(player.getByRole('img', { name: 'Test, step 1' })).toBeVisible();
  await expect(next).toHaveCount(0);
  await player.getByRole('button', { name: 'Click here' }).click();
  await expect(player.getByRole('img', { name: 'Test, step 2' })).toBeVisible();
  await expect(player.getByRole('dialog')).toHaveCount(0);
});
