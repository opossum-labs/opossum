import { test, expect } from '@playwright/test';
import {
  connectElements,
  dragElementByOffset,
  addNode,
  getEdges,
  getVisibleNodes,
} from './helpers/editor_actions';

test.describe('Check 10: File lifecycle', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('new project clears the editor and the undo history', async ({ page }) => {
    const nodes = getVisibleNodes(page);
    const edges = getEdges(page);

    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);
    await dragElementByOffset(page, node_0, -300, 0);
    await connectElements(
      page,
      node_0.getByTestId('port-output-output_1'),
      node_1.getByTestId('port-input-input_1')
    );
    await expect(nodes).toHaveCount(2);
    await expect(edges).toHaveCount(1);

    await page.getByRole('button', { name: 'File', exact: true }).click();
    await page.getByText('New Project').click();
    await expect(page.getByRole('heading', { name: 'Unsaved Changes' })).toBeVisible();

    await page.getByRole('button', { name: 'Yes' }).click();

    await expect(nodes).toHaveCount(0);
    await expect(edges).toHaveCount(0);

    await page.keyboard.press('Control+z');
    await page.keyboard.press('Control+y');
    await expect(nodes).toHaveCount(0);
    await expect(edges).toHaveCount(0);
  });
});