import { test, expect } from '@playwright/test';
import { openCourse } from './helpers';

test('the library lists the imported courses and opens one', async ({ page }) => {
  await page.goto('/');
  for (const title of ['Workplace Safety Essentials', 'Spotting Phishing Emails', 'Customer Service Basics']) {
    await expect(page.getByRole('link', { name: new RegExp(title) })).toBeVisible();
  }
  await openCourse(page, 'workplace-safety');
  await expect(page.getByRole('textbox', { name: 'Course title' })).toHaveValue('Workplace Safety Essentials');
});
