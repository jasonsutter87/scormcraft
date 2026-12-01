import AxeBuilder from '@axe-core/playwright';
import { test, expect, openCourse } from './helpers';

// What an automated WCAG checker (axe, the engine behind most of them) finds
// on each screen, at 2.2 AA. The canvas's selection boxes are the author's
// objects, drawn at the author's size, so they aren't the studio's targets.
const TAGS = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

async function expectNoViolations(page: any, include?: string) {
  let b = new AxeBuilder({ page }).withTags(TAGS).exclude('.canvas-overlay');
  if (include) b = b.include(include);
  // The canvas clips objects that run off the slide, but axe doesn't model
  // that clipping, so an off-slide shape's hit area looks to it as if it
  // covered the toolbar and side panes. Hide the hit areas while it scans.
  const hide = await page.addStyleTag({ content: '.canvas-overlay { visibility: hidden !important; }' });
  const { violations } = await b.analyze().finally(() => hide.evaluate((e: Element) => e.remove()));
  const found = violations.map((v: any) => `${v.id}: ${v.help}\n${v.nodes.slice(0, 3).map((n: any) => `  ${n.target.join(' ')}: ${n.failureSummary}`).join('\n')}`);
  expect(found, found.join('\n\n')).toEqual([]);
}

test('the sign-in page and the course library pass WCAG 2.2 AA', async ({ page, browser }) => {
  const anon = await browser.newContext({ storageState: { cookies: [], origins: [] } });
  const login = await anon.newPage();
  await login.goto('/');
  await expect(login.getByRole('button', { name: /sign in|log in/i }).first()).toBeVisible();
  await expectNoViolations(login);
  await anon.close();

  await page.goto('/');
  await expect(page.getByRole('heading').first()).toBeVisible();
  await expectNoViolations(page);
});

test('the editor and its panes pass WCAG 2.2 AA', async ({ page }) => {
  await openCourse(page, 'phishing-awareness');
  await expectNoViolations(page);
  await page.getByRole('button', { name: 'File', exact: true }).click();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(page.getByRole('combobox', { name: 'Meet WCAG' })).toBeVisible();
  await expectNoViolations(page);
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
  await expect(page.locator('.pack-card').first()).toBeVisible();
  await expectNoViolations(page);
  await page.getByRole('button', { name: 'Slide size, theme and background' }).click();
  await page.getByRole('button', { name: 'Timeline', exact: true }).first().click();
  await page.getByRole('button', { name: 'Layers', exact: true }).first().click();
  await expect(page.locator('.timeline')).toBeVisible();
  await expectNoViolations(page);
});

test('the player passes WCAG 2.2 AA, chrome and slides', async ({ page }) => {
  await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Present' }).click();
  const show = page.getByRole('dialog', { name: 'Slide show' });
  await expect(show.locator('.scormcraft-player')).toBeVisible();
  await page.waitForTimeout(2500);
  await expectNoViolations(page, '.scormcraft-player');
});

test('the review panel and a reviewer\'s page pass WCAG 2.2 AA', async ({ page, browser }) => {
  await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Review', exact: true }).click();
  await page.getByRole('tab', { name: /Reviewers/ }).click();
  await page.getByRole('textbox', { name: 'Name' }).fill('Grace');
  await page.getByRole('textbox', { name: 'Email' }).fill('grace@example.com');
  await page.getByRole('button', { name: 'Share for review' }).click();
  const url = await page.getByRole('textbox', { name: 'Review link' }).inputValue();
  await expectNoViolations(page);
  const reviewer = await browser.newContext({ storageState: { cookies: [], origins: [] } });
  const r = await reviewer.newPage();
  await r.goto(url);
  await expect(r.getByText('Reviewing as Grace')).toBeVisible();
  // The slide's entrance animations finish first: a fading title is
  // half-transparent on purpose.
  await r.waitForTimeout(2500);
  await expectNoViolations(r);
  await reviewer.close();
});
