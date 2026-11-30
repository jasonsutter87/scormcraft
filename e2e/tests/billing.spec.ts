import { test, expect } from './helpers';

test('an owner finds Billing in the avatar menu; a server without Stripe charges nothing', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Courses' })).toBeVisible();
  // No trial notice where nothing is charged.
  await expect(page.getByText(/Free trial/)).toBeHidden();
  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('menuitem', { name: 'Billing' }).click();
  await expect(page.getByRole('heading', { name: 'Billing' })).toBeVisible();
  await expect(page.getByText("This copy of SCORMCraft doesn't charge.")).toBeVisible();
  await expect(page.getByRole('button', { name: /Choose/ })).toHaveCount(0);
});
