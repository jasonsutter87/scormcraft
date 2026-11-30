import { test, expect, openCourse } from './helpers';

test('the Phone view shows a flow slide as one column, and a click selects a block', async ({ page }) => {
  await openCourse(page, 'phishing-awareness');
  const bar = page.getByRole('group', { name: 'Show the slide on' });
  await bar.getByRole('button', { name: 'Phone' }).click();
  await expect(bar.getByRole('button', { name: 'Phone' })).toHaveAttribute('aria-pressed', 'true');

  const phone = page.getByRole('main', { name: 'Slide on a phone' });
  await expect(phone).toBeVisible();
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeHidden();
  await expect(phone.getByText(/becomes one column you scroll/)).toBeVisible();
  // Laid out a phone's width: the page is narrower than it is tall.
  const screen = page.locator('#phone-screen');
  const box = (await screen.boundingBox())!;
  expect(box.height).toBeGreaterThan(box.width);

  // Clicking a block selects it, and it is outlined.
  const block = screen.locator('[data-id]').last();
  await block.click({ force: true });
  await expect(screen.locator('.phone-picked')).toHaveCount(1);

  await phone.getByRole('button', { name: 'Back to Desktop' }).click();
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeVisible();
});

test('the Phone view says when a slide keeps its shape', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await page.getByRole('group', { name: 'Show the slide on' }).getByRole('button', { name: 'Phone' }).click();
  const phone = page.getByRole('main', { name: 'Slide on a phone' });
  await expect(phone.getByText(/build it from rows and columns|becomes one column/)).toBeVisible();
});

test('the font box names the theme font text follows', async ({ page }) => {
  await openCourse(page, 'phishing-awareness');
  await page.getByRole('group', { name: 'Show the slide on' }).getByRole('button', { name: 'Phone' }).click();
  await page.locator('#phone-screen [data-id]').nth(3).click({ force: true });
  const font = page.getByRole('combobox', { name: 'Font', exact: true });
  expect(await font.evaluate((s: HTMLSelectElement) => s.options[s.selectedIndex].text)).toMatch(/^Theme (heading|body) \(/);
});

test('on a long phone page, a full-height edge bar runs the length of the page', async ({ page }) => {
  await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: /^Slide 2:/ }).click();
  await page.getByRole('group', { name: 'Show the slide on' }).getByRole('button', { name: 'Phone' }).click();
  const stage = page.locator('#phone-screen .scormcraft-stage');
  await expect(stage).toBeVisible();
  const [pageHeight, tallest] = await stage.evaluate((s) => {
    const blocks = [...s.querySelectorAll('[data-id]')].filter((b) => getComputedStyle(b).position === 'absolute');
    return [s.getBoundingClientRect().height, Math.max(...blocks.map((b) => b.getBoundingClientRect().height))];
  });
  expect(Math.abs(pageHeight - tallest)).toBeLessThan(2);
});
