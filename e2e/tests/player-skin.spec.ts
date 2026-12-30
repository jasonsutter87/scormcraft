import { test, expect, importCourse, sample, uploadAsset } from './helpers';

test('a course plays inside a skin: hot zones, keys, displays, and a small window', async ({ page, browser }) => {
  // A script in the artwork must not run.
  const svg = (inner: string, w: number, h: number) =>
    Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}">${inner}<script>window.top.pwned = window.pwned = 1</script></svg>`);
  const art = await uploadAsset('radio.svg', 'image/svg+xml',
    svg('<rect width="1600" height="1000" rx="60" fill="#8a3b12"/><rect x="180" y="40" width="1240" height="715" rx="20" fill="#2b1206"/><circle cx="450" cy="890" r="60" fill="#e8c39e"/><circle cx="1150" cy="890" r="60" fill="#e8c39e"/><rect x="560" y="850" width="140" height="80" fill="#e8c39e"/><rect x="880" y="850" width="160" height="80" fill="#e8c39e"/>', 1600, 1000));
  const lit = await uploadAsset('lit.svg', 'image/svg+xml', svg('<circle cx="60" cy="60" r="60" fill="#ffe14d"/>', 120, 120));
  const course = sample('phishing-awareness');
  // The sample keeps the learner on each slide for some seconds.
  for (const slide of course.scenes.flatMap((x: any) => x.slides)) delete slide.completionRule;
  const rect = (x: number, y: number, width: number, height: number) => ({ x, y, width, height });
  course.theme.player = { ...course.theme.player, skin: {
    name: 'Radio', art: art.src ?? art.path ?? art.url, width: 1600, height: 1000, background: '#1a1a1a', screenColor: '#000000',
    screen: rect(200, 60, 1200, 675),
    zones: [
      { action: 'back', rect: rect(390, 830, 120, 120), shape: 'ellipse' },
      { action: 'menu', rect: rect(560, 850, 140, 80), keys: ['F2'] },
      { action: 'submit', rect: rect(880, 850, 160, 80) },
      { action: 'next', rect: rect(1090, 830, 120, 120), shape: 'ellipse', keys: ['PageDown'], images: { hover: lit.src ?? lit.path ?? lit.url } },
    ],
    displays: [
      { shows: 'slide', rect: rect(200, 775, 800, 48), color: '#ffffff', background: '#2b1206' },
      { shows: 'counter', rect: rect(1200, 775, 200, 48), color: '#ffffff', background: '#2b1206', align: 'right' },
    ],
  } };
  const id = await importCourse(course);
  await page.goto(`/courses/${id}`);
  await page.getByRole('button', { name: 'File', exact: true }).click();
  const file = page.getByRole('dialog', { name: 'File' });
  await file.getByRole('button', { name: 'Export', exact: true }).click();
  await file.getByRole('button', { name: 'Create a link' }).click();
  const link = await file.getByRole('textbox', { name: /link/i }).first().inputValue();

  const context = await browser.newContext({ storageState: { cookies: [], origins: [] }, viewport: { width: 1280, height: 800 } });
  const p = await context.newPage();
  const errors: string[] = [];
  p.on('pageerror', (e) => errors.push(e.message));
  await p.goto(link);
  const next = p.getByRole('button', { name: 'Next slide' });
  const counter = (at: number) => p.getByRole('img', { name: `Slide ${at} of 12` });
  await expect(counter(1)).toBeVisible();
  await expect(p.locator('.scormcraft-bar')).toHaveCount(0);

  // The slide is on the screen, whole, and the artwork loaded.
  const screen = (await p.locator('.scormcraft-skin-screen').boundingBox())!;
  const slide = (await p.locator('.scormcraft-scaler').boundingBox())!;
  expect(slide.width).toBeGreaterThan(screen.width - 2);
  expect(slide.x).toBeGreaterThanOrEqual(screen.x - 1);
  expect(await p.locator('.scormcraft-skin-picture').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBeGreaterThan(0);
  await next.hover();
  await expect(next.locator('img.hover')).toBeVisible();
  if (process.env.SHOT) await p.screenshot({ path: process.env.SHOT.replace('.png', '-player.png') });

  await next.click();
  await expect(counter(2)).toBeVisible();
  await p.getByRole('button', { name: 'Previous slide' }).click();
  await expect(counter(1)).toBeVisible();
  await p.keyboard.press('PageDown');
  await expect(counter(2)).toBeVisible();
  await p.keyboard.press('ArrowRight');
  await expect(counter(3)).toBeVisible();
  // No questions here, so there is nothing to submit.
  await expect(p.getByRole('button', { name: 'Submit', exact: true })).toBeDisabled();

  await p.keyboard.press('F2');
  const menu = p.getByRole('dialog', { name: 'Menu' });
  await expect(menu).toBeVisible();
  // A key does nothing behind a dialog.
  await p.keyboard.press('PageDown');
  await p.keyboard.press('Escape');
  await expect(menu).toHaveCount(0);
  // Focus goes back to what had it, a moment later.
  await expect(p.getByRole('button', { name: 'Previous slide' })).toBeFocused();
  await expect(counter(3)).toBeVisible();

  // Tab reaches a zone, and its ring shows.
  await next.focus();
  await p.keyboard.press('Shift+Tab');
  await p.keyboard.press('Tab');
  await expect(next).toBeFocused();
  expect(await next.evaluate((e) => getComputedStyle(e).outlineStyle)).toBe('solid');

  // Too small for the slide: the standard player, on the same slide.
  await p.setViewportSize({ width: 820, height: 360 });
  await expect(p.locator('.scormcraft-skin')).toHaveCount(0);
  await expect(p.locator('.scormcraft-bar').first()).toBeVisible();
  await p.setViewportSize({ width: 1280, height: 800 });
  await expect(counter(3)).toBeVisible();

  expect(await p.evaluate(() => (window as any).pwned)).toBeUndefined();
  expect(errors).toEqual([]);
  await context.close();
});

test('questions and languages work inside a skin', async ({ page, browser }) => {
  const art = await uploadAsset('plain.svg', 'image/svg+xml', Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 1000"><rect width="1600" height="1000" fill="#234"/></svg>'));
  const make = async (submit: boolean) => {
    const course = sample('phishing-awareness');
    const quiz = course.scenes.flatMap((s: any) => s.slides).find((s: any) => s.type === 'quiz');
    delete quiz.completionRule;
    course.scenes = [{ ...course.scenes[0], slides: [quiz] }];
    course.metadata.title.es = 'Correos falsos';
    course.metadata.supportedLocales = ['en', 'es'];
    quiz.question.prompt.es = '¿Qué haces?';
    const zone = (action: string, x: number) => ({ action, rect: { x, y: 850, width: 160, height: 100 } });
    course.theme.player = { skin: { name: 'Plain', art: art.path, width: 1600, height: 1000, screen: { x: 100, y: 20, width: 1400, height: 788 },
      zones: [zone('next', 1300), ...(submit ? [zone('submit', 700)] : [])],
      displays: [{ shows: 'title', rect: { x: 100, y: 810, width: 900, height: 36 }, color: '#ffffff' }] } };
    await page.goto(`/courses/${await importCourse(course)}`);
    await page.getByRole('button', { name: 'File', exact: true }).click();
    const file = page.getByRole('dialog', { name: 'File' });
    await file.getByRole('button', { name: 'Export', exact: true }).click();
    await file.getByRole('button', { name: 'Create a link' }).click();
    const p = await (await browser.newContext({ storageState: { cookies: [], origins: [] }, viewport: { width: 1280, height: 860 } })).newPage();
    await p.goto(await file.getByRole('textbox', { name: /link/i }).first().inputValue());
    return p;
  };
  // With a zone for it, that is the only Submit; without one, the question has its own.
  for (const submit of [true, false]) {
    const p = await make(submit);
    const quiz = p.getByRole('region', { name: 'Questions' });
    await expect(quiz).toBeVisible();
    await expect(quiz.getByRole('button', { name: /^Submit/ })).toHaveCount(submit ? 0 : 1);
    await quiz.getByRole('radio').first().check();
    await p.getByRole('button', { name: /^Submit/ }).click();
    await expect(p.getByRole('alertdialog')).toBeVisible();
    await p.keyboard.press('Escape');
    if (submit) {
      const pick = p.getByRole('combobox', { name: 'Language' });
      await pick.selectOption('es');
      await expect(p.locator('.scormcraft-skin-display')).toHaveText('Correos falsos');
      await expect(p.getByRole('button', { name: 'Diapositiva siguiente' })).toBeVisible();
    }
    await p.context().close();
  }
});
