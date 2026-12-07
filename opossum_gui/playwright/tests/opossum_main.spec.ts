import { test, expect } from '@playwright/test';

test.describe('OPOSSUM GUI Main Features', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('has title', async ({ page }) => {
    await expect(page).toHaveTitle(/OPOSSUM/);
  });

  test('open About dialog', async ({ page }) => {
    await page.getByRole('button', { name: 'Help' }).click();
    await page.getByRole('button', { name: 'About' }).click();
    await expect(page.getByRole('button', { name: 'Close' })).toBeVisible();
  });
});