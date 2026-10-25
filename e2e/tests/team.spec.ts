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

test('the Team page invites, re-roles and removes people', async ({ page }) => {
  const tag = randomBytes(4).toString('hex');
  // Someone with an account of their own, on this throwaway server.
  const api = await request.newContext({ baseURL: BASE });
  const mate = `mate-${tag}@podium.test`;
  const r = await api.post('/api/v1/auth/signup', {
    data: { email: mate, password: randomBytes(12).toString('hex'), name: `Mate ${tag}`, organization: `Mate ${tag}` },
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
  const invitee = `invitee-${tag}@podium.test`;
  await page.getByRole('textbox', { name: 'Email' }).fill(invitee);
  await page.getByRole('combobox', { name: 'Role' }).selectOption('reviewer');
  await page.getByRole('button', { name: 'Add to team' }).click();
  await expect(page.getByText(`We've emailed ${invitee}`)).toBeVisible();
  const invited = page.getByRole('list', { name: 'Invitations' });
  await expect(invited).toContainText(invitee);
  await page.getByRole('button', { name: `Withdraw the invitation to ${invitee}` }).click();
  await expect(page.getByText(invitee, { exact: true })).toBeHidden();

  // Someone with an account joins at once; their role can change; they can be removed.
  await page.getByRole('textbox', { name: 'Email' }).fill(mate);
  await page.getByRole('combobox', { name: 'Role' }).selectOption('author');
  await page.getByRole('button', { name: 'Add to team' }).click();
  await expect(list).toContainText(`Mate ${tag}`);
  await page.getByRole('combobox', { name: `Role for Mate ${tag}` }).selectOption('viewer');
  await expect.poll(async () => (await members()).members.find((m: any) => m.email === mate)?.role).toBe('viewer');
  await page.getByRole('button', { name: `Remove Mate ${tag}` }).click();
  await page.getByRole('button', { name: `Remove Mate ${tag}` }).click();
  await expect(list).not.toContainText(`Mate ${tag}`);
  expect((await members()).members.some((m: any) => m.email === mate)).toBe(false);
});
