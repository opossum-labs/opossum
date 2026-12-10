import { test, expect } from '@playwright/test';
import {
  dragElementByOffset,
  addNode,
  getVisibleNodes,
  groupNodes,
} from './helpers/editor_actions';

test.describe('Check 3: Port mappings', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('map input and output port to the group, undo removes the handles one by one and redo brings them back', async ({ page }) => {
    const nodes = getVisibleNodes(page);

    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);
    await dragElementByOffset(page, node_0, -300, 0);

    const group = await groupNodes(page, [node_0, node_1]);
    await expect(nodes).toHaveCount(1);

    const handles = group.locator('[data-testid^="port-"]');
    const handlesBefore = await handles.count();

    // Double-click opens the group in the tab "new group"
    await group.dblclick();
    await expect(page.getByRole('tab', { name: 'new group' })).toBeVisible();

    // Map free input and output ports to the parent group
    await node_0.getByTestId('port-input-input_1').click({ button: 'right' });
    await page.getByText('Map Port to Group').click();

    await node_1.getByTestId('port-output-output_1').click({ button: 'right' });
    await page.getByText('Map Port to Group').click();

    // Return to the root tab: the group node now exposes two additional port handles
    await page.getByRole('tab', { name: 'unsaved' }).click();
    await expect(handles).toHaveCount(handlesBefore + 2);

    await group.click();

    // Undo removes the mapped handles one by one (switching into the group tab each time)
    await page.keyboard.press('Control+z');
    await expect(page.getByRole('tab', { name: 'new group' })).toBeVisible();
    await page.getByRole('tab', { name: 'unsaved' }).click();
    await expect(handles).toHaveCount(handlesBefore + 1);

    await page.keyboard.press('Control+z');
    await expect(page.getByRole('tab', { name: 'new group' })).toBeVisible();
    await page.getByRole('tab', { name: 'unsaved' }).click();
    await expect(handles).toHaveCount(handlesBefore);

    // Redo restores both handles one by one
    await page.keyboard.press('Control+y');
    await expect(page.getByRole('tab', { name: 'new group' })).toBeVisible();
    await page.getByRole('tab', { name: 'unsaved' }).click();
    await expect(handles).toHaveCount(handlesBefore + 1);

    await page.keyboard.press('Control+y');
    await expect(page.getByRole('tab', { name: 'new group' })).toBeVisible();
    await page.getByRole('tab', { name: 'unsaved' }).click();
    await expect(handles).toHaveCount(handlesBefore + 2);
  });
});