import { test, expect, openCourse } from './helpers';

test('share for review, comment as the reviewer, and the team sees it', async ({ page, browser }) => {
  await openCourse(page, 'phishing-awareness');
  await page.getByRole('button', { name: 'Review', exact: true }).click();
  await page.getByRole('tab', { name: /Reviewers/ }).click();
  await page.getByRole('textbox', { name: 'Name' }).fill('Grace');
  await page.getByRole('textbox', { name: 'Email' }).fill('grace@example.com');
  await page.getByRole('button', { name: 'Share for review' }).click();
  const url = await page.getByRole('textbox', { name: 'Review link' }).inputValue();
  expect(url).toMatch(/\/review\/[0-9a-f]{64}$/);

  // The reviewer, with no account.
  const reviewer = await browser.newContext({ storageState: { cookies: [], origins: [] } });
  const r = await reviewer.newPage();
  await r.goto(url);
  await expect(r.getByText('Reviewing as Grace')).toBeVisible();
  await r.getByRole('textbox').first().fill('The second bullet has a typo.');
  await r.getByRole('button', { name: 'Send' }).click();
  await expect(r.getByText(/Sent\./)).toBeVisible();
  await reviewer.close();

  // The team's Comments tab shows it (after the next fetch or a reload).
  await page.reload();
  // The Review button counts the new comment.
  await page.getByRole('button', { name: /^Review.*1 new/ }).click();
  await expect(page.getByText('The second bullet has a typo.')).toBeVisible();

  // Reply, resolve (the thread leaves the open list), and reopen.
  await page.getByRole('button', { name: 'Reply', exact: true }).first().click();
  await page.getByRole('textbox', { name: 'Your reply' }).fill('Fixed, thanks.');
  await page.getByRole('button', { name: 'Reply', exact: true }).last().click();
  await expect(page.getByText('Fixed, thanks.')).toBeVisible();
  await page.getByRole('button', { name: 'Resolve', exact: true }).click();
  await expect(page.getByText('The second bullet has a typo.')).toBeHidden();
  await page.getByRole('checkbox', { name: 'Resolved (1)' }).check();
  await expect(page.getByText('The second bullet has a typo.')).toBeVisible();
  await page.getByRole('button', { name: 'Reopen', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Resolve', exact: true })).toBeVisible();
});
