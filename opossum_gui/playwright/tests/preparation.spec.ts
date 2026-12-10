import { test, expect } from '@playwright/test';
import { getEdges, getVisibleNodes } from './helpers/editor_actions';

test.describe('Check 0: Preparation', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('editor starts with an empty project and no errors in the log', async ({ page }) => {
    const nodeMenu = page.getByRole('button', { name: 'Node', exact: true });
    await expect(nodeMenu).toBeVisible();

    await expect(getVisibleNodes(page)).toHaveCount(0);
    await expect(getEdges(page)).toHaveCount(0);
    await expect(page.getByText('Failed to')).toHaveCount(0);
  });
});