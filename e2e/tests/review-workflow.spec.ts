import { readFileSync } from 'fs';
import { test, expect, openCourse, savedCourse, waitSaved } from './helpers';

test('approve a slide, see the progress, and an edit puts it back in review', async ({ page }) => {
  const id = await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: 'Review', exact: true }).click();
  await page.getByRole('tab', { name: 'Progress' }).click();
  const status = page.getByRole('combobox', { name: 'Status of Welcome', exact: true });
  await expect(status).toHaveValue('draft');

  // Approved straight after an edit, before it is saved: it is the edited slide that is approved.
  const before = (await savedCourse(id)).revision;
  await page.getByRole('button', { name: 'Add a text box' }).click();
  await status.selectOption('approved');
  await expect(page.getByText(/^1 of \d+ slides approved$/)).toBeVisible();
  await waitSaved(page);
  expect((await savedCourse(id)).revision).toBeGreaterThan(before);
  await expect(status).toHaveValue('approved');
  await expect(page.getByText('Edited since it was approved')).toBeHidden();
  // The whole pane fits: nothing runs off its side.
  const pane = (await page.getByRole('tab', { name: 'Progress' }).locator('xpath=ancestor::section[1]').boundingBox())!;
  const csv = (await page.getByRole('button', { name: 'Download report (CSV)' }).boundingBox())!;
  expect(csv.x + csv.width).toBeLessThanOrEqual(pane.x + pane.width);

  await page.getByRole('button', { name: 'Add a text box' }).or(page.getByRole('button', { name: /^Insert text, shapes/ })).first().click();
  const item = page.getByRole('menuitem', { name: 'Text box' });
  if (await item.isVisible()) await item.click();
  await waitSaved(page);
  await expect(page.getByText('Edited since it was approved')).toBeVisible({ timeout: 20_000 });
  await expect(status).toHaveValue('in_review');
  await expect(page.getByText(/^0 of \d+ slides approved$/)).toBeVisible();

  // The library lists it as waiting.
  await page.goto('/');
  const queue = page.getByRole('region', { name: 'Waiting on review' });
  await expect(queue.locator(`a[href*="${id}"]`)).toContainText('1 in review');
});

test('a reviewer reacts to a reply, the team sees it, and the report has it all', async ({ page, browser }) => {
  await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Review', exact: true }).click();
  await page.getByRole('tab', { name: /Reviewers/ }).click();
  await page.getByRole('textbox', { name: 'Name' }).fill('Grace');
  await page.getByRole('textbox', { name: 'Email' }).fill('grace@example.com');
  await page.getByRole('button', { name: 'Share for review' }).click();
  const url = await page.getByRole('textbox', { name: 'Review link' }).inputValue();

  const reviewer = await browser.newContext({ storageState: { cookies: [], origins: [] } });
  const r = await reviewer.newPage();
  await r.goto(url);
  await r.getByRole('textbox').first().fill('=1+1 <b>typo</b>');
  await r.getByRole('button', { name: 'Send' }).click();
  await expect(r.getByText(/Sent\./)).toBeVisible();
  await r.getByRole('button', { name: 'Add a reaction' }).first().click();
  await r.getByRole('button', { name: 'Heart', exact: true }).click();
  await expect(r.getByRole('button', { name: 'Heart, 1' })).toHaveAttribute('aria-pressed', 'true');
  await reviewer.close();

  await page.reload();
  await page.getByRole('button', { name: /^Review.*1 new/ }).click();
  const heart = page.getByRole('button', { name: /^Heart, / });
  await expect(heart).toHaveAttribute('aria-pressed', 'false');
  await heart.click();
  await expect(page.getByRole('button', { name: 'Heart, 2' })).toHaveAttribute('aria-pressed', 'true');

  await page.getByRole('tab', { name: 'Progress' }).click();
  for (const [kind, part] of [['HTML', '=1+1 &lt;b&gt;typo&lt;/b&gt;'], ['CSV', "'=1+1 <b>typo</b>"]]) {
    const download = page.waitForEvent('download');
    await page.getByRole('button', { name: `Download report (${kind})` }).click();
    expect(readFileSync(await (await download).path(), 'utf8')).toContain(part);
  }
});

test('File > History compares an earlier version with the current one', async ({ page }) => {
  await openCourse(page, 'customer-service');
  await page.getByRole('button', { name: 'Add a text box' }).click();
  await waitSaved(page);
  await page.getByRole('button', { name: 'File', exact: true }).click();
  await page.getByRole('button', { name: 'History', exact: true }).click();
  await page.getByRole('button', { name: 'Compare version 1 with the current version' }).click();
  const changes = page.getByRole('region', { name: 'Changes between versions' });
  await expect(changes).toContainText('Welcome');
  await expect(changes).toContainText('Changed: ');
});
