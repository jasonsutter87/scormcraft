import { request } from '@playwright/test';
import { randomBytes } from 'crypto';
import { test, expect, fixture } from './helpers';
import { BASE } from '../playwright.config';

/** Members of the e2e organisation, from the API. */
async function members() {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  const body = await (await api.get(`/api/v1/tenants/${f.tenant}/members`)).json();
  await api.dispose();
  return body;
}

test('the Team page invites, re-roles, turns off and removes people', async ({ page, browser }) => {
  const tag = randomBytes(4).toString('hex');
  // Someone with an account of their own, on this throwaway server.
  const api = await request.newContext({ baseURL: BASE });
  const mate = `mate-${tag}@scormcraft.test`;
  const password = randomBytes(12).toString('hex');
  const r = await api.post('/api/v1/auth/signup', {
    data: { email: mate, password, name: `Mate ${tag}`, organization: `Mate ${tag}` },
  });
  expect(r.ok()).toBe(true);
  await api.dispose();

  await page.goto('/');
  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('menuitem', { name: 'Team' }).click();
  await expect(page.getByRole('heading', { name: 'Team' })).toBeVisible();
  const list = page.getByRole('list', { name: 'Members' });
  await expect(list).toContainText('Tess Tester (you)');

  // An email without an account is invited, and can be withdrawn.
  const invitee = `invitee-${tag}@scormcraft.test`;
  await page.getByRole('textbox', { name: 'Email' }).fill(invitee);
  await page.getByRole('combobox', { name: 'Role', exact: true }).selectOption('reviewer');
  await page.getByRole('button', { name: 'Add to team' }).click();
  // No email on this server: the link is shown to pass on.
  await expect(page.getByText(`send ${invitee} the link below`)).toBeVisible();
  const linkBox = page.getByRole('textbox', { name: 'Invitation link' });
  await expect(linkBox).toHaveValue(/\/invite#[0-9a-f]{64}$/);
  const first = await linkBox.inputValue();
  const invited = page.getByRole('list', { name: 'Invitations' });
  await expect(invited).toContainText(invitee);
  await page.getByRole('button', { name: `Withdraw the invitation to ${invitee}` }).click();
  await expect(page.getByText(invitee, { exact: true })).toBeHidden();

  // Someone with an account is invited too, and joins by opening the link
  // signed in as themselves; their role can change; they can be removed.
  await page.getByRole('textbox', { name: 'Email' }).fill(mate);
  await expect(page.getByRole('combobox', { name: 'Role', exact: true }).locator('option[value=author]')).toHaveText(/^Contributor:/);
  await page.getByRole('combobox', { name: 'Role', exact: true }).selectOption('author');
  await page.getByRole('button', { name: 'Add to team' }).click();
  // Their own link, once it replaces the last one.
  await expect(linkBox).not.toHaveValue(first);
  const link = await linkBox.inputValue();
  await expect(list).not.toContainText(`Mate ${tag}`);
  const theirs = await browser.newContext({ storageState: { cookies: [], origins: [] } });
  const them = await theirs.newPage();
  await them.goto(link);
  await expect(them.getByText(/You've been invited/)).toBeVisible();
  await them.getByRole('textbox', { name: 'Email' }).fill(mate);
  await them.getByLabel('Password').fill(password);
  await them.getByRole('button', { name: /^Sign in$/ }).click();
  await them.getByRole('button', { name: 'Join' }).click();
  await expect(them.getByRole('heading', { name: /Courses/ }).first()).toBeVisible();
  await page.reload();
  await expect(list).toContainText(`Mate ${tag}`);

  // Their access turns off, keeping them and their role, and back on.
  await page.getByRole('button', { name: `Turn off access for Mate ${tag}` }).click();
  await expect(list.getByRole('listitem').filter({ hasText: `Mate ${tag}` })).toContainText('Access off');
  await expect(page.getByText(/1 turned off/)).toBeVisible();
  // They land in their own organisation, told why the team's is gone, and
  // can't open it.
  await them.reload();
  await expect(them.getByText(/has turned off your access to it/)).toBeVisible();
  await them.getByRole('button', { name: 'Account' }).click();
  await them.getByRole('menuitemradio', { name: /access off/ }).click();
  await expect(them.getByRole('alert')).toContainText('has turned off your access');
  await page.getByRole('button', { name: `Turn on access for Mate ${tag}` }).click();
  await expect(list.getByRole('listitem').filter({ hasText: `Mate ${tag}` })).not.toContainText('Access off');
  // Back on, they start in the team's organisation, not their own.
  await them.reload();
  await expect(them.getByRole('heading', { name: /Courses/ }).first()).toBeVisible();
  await them.getByRole('button', { name: 'Account' }).click();
  await expect(them.getByRole('menuitemradio', { checked: true })).not.toHaveText(`Mate ${tag}`);
  await theirs.close();

  await page.getByRole('combobox', { name: `Role for Mate ${tag}` }).selectOption('viewer');
  await expect.poll(async () => (await members()).members.find((m: any) => m.email === mate)?.role).toBe('viewer');
  await page.getByRole('button', { name: `Remove Mate ${tag}` }).click();
  await page.getByRole('button', { name: `Remove Mate ${tag}` }).click();
  await expect(list).not.toContainText(`Mate ${tag}`);
  expect((await members()).members.some((m: any) => m.email === mate)).toBe(false);
});
