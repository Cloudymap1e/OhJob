import { test, expect } from '@playwright/test';

test('dashboard/profile/resume pages render', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'OhJob' })).toBeVisible();

  await page.goto('/profile');
  await expect(page.getByText('Profile Completeness')).toBeVisible();

  await page.goto('/resumes');
  await expect(page.getByText('Resume Library')).toBeVisible();
});
