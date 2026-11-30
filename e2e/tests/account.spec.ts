import { request } from '@playwright/test';
import { randomBytes } from 'crypto';
import { test, expect } from './helpers';
import { BASE } from '../playwright.config';

test('the Account page changes your name, email and password', async ({ browser }) => {
  // An account of its own: a new password signs out its other sessions,
  // which mustn't be the shared fixture's.
  const tag = randomBytes(4).toString('hex');
  const email = `acct-${tag}@scormcraft.test`;
  const password = randomBytes(12).toString('hex');
  const api = await request.newContext({ baseURL: BASE });
  expect((await api.post('/api/v1/auth/signup', {
    data: { email, password, name: `Acct ${tag}`, organization: `Acct ${tag}` },
  })).ok()).toBe(true);
  // A second device, signed in too.
  const other = await (await api.post('/api/v1/auth/login', { data: { email, password } })).json();

  const ctx = await browser.newContext({ storageState: { cookies: [], origins: [] } });
  const page = await ctx.newPage();
  const crashes: string[] = [];
  page.on('pageerror', (e) => crashes.push(e.message));
  await page.goto('/');
  await page.getByLabel('Email').fill(email);
  await page.getByLabel('Password').fill(password);
  await page.getByRole('button', { name: /^Sign in$/ }).click();
  await expect(page.getByRole('heading', { name: 'Courses' })).toBeVisible();

  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('menuitem', { name: 'Account' }).click();
  await expect(page.getByRole('heading', { name: 'Account', level: 1 })).toBeVisible();
  const details = page.getByRole('form', { name: 'Your details' });

  // The name needs no password, and shows in the menu at once.
  await details.getByLabel('Name').fill(`Renamed ${tag}`);
  await details.getByRole('button', { name: 'Save details' }).click();
  await expect(details.getByRole('status')).toHaveText('Saved.');
  await expect(page.getByRole('button', { name: 'Account' })).toHaveAttribute('title', `Renamed ${tag}`);

  // A new email asks for the current password, and a wrong one says so.
  const moved = `moved-${tag}@scormcraft.test`;
  await details.getByLabel('Email').fill(moved);
  await details.getByLabel('Current password').fill('not the password');
  await details.getByRole('button', { name: 'Save details' }).click();
  await expect(details.getByRole('status')).toHaveText("Your current password isn't right.");
  await details.getByLabel('Current password').fill(password);
  await details.getByRole('button', { name: 'Save details' }).click();
  await expect(details.getByRole('status')).toHaveText('Saved.');
  await expect(details.getByLabel('Current password')).toHaveCount(0);

  // A new password: mismatches are caught here, then it changes.
  const form = page.getByRole('form', { name: 'Change password' });
  const fresh = randomBytes(12).toString('hex');
  await form.getByLabel('Current password').fill(password);
  await form.getByLabel('New password', { exact: true }).fill(fresh);
  await form.getByLabel('Confirm new password').fill(fresh + 'x');
  await form.getByRole('button', { name: 'Change password' }).click();
  await expect(form.getByRole('status')).toHaveText("The new passwords don't match.");
  await form.getByLabel('Confirm new password').fill(fresh);
  await form.getByRole('button', { name: 'Change password' }).click();
  await expect(form.getByRole('status')).toContainText('Password changed.');

  // This window stays signed in; the other device doesn't.
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Account', level: 1 })).toBeVisible();
  const me = await api.get('/api/v1/me', { headers: { Authorization: `Bearer ${other.token}` } });
  expect(me.status()).toBe(401);
  // And the new email and password sign in.
  expect((await api.post('/api/v1/auth/login', { data: { email: moved, password: fresh } })).ok()).toBe(true);
  expect((await api.post('/api/v1/auth/login', { data: { email, password } })).status()).toBe(401);

  await api.dispose();
  await ctx.close();
  expect(crashes, 'the page threw').toEqual([]);
});
