import { test, expect } from '@playwright/test';
import { addNode, getVisibleNodes } from './helpers/editor_actions';

test.describe('Check 8: Reference nodes', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('add a reference node, undo removes it and redo adds it again', async ({ page }) => {
    const nodes = getVisibleNodes(page);
    const referenceNode = nodes.filter({ hasText: 'ref (dummy)' });

    const node_0 = await addNode(page, 'Dummy', 0);
    await expect(nodes).toHaveCount(1);

    await node_0.click({ button: 'right' });
    await page.getByText('Create reference').click();
    await expect(referenceNode).toBeVisible();
    await expect(nodes).toHaveCount(2);

    await node_0.click();
    await page.keyboard.press('Control+z');
    await expect(referenceNode).toHaveCount(0);
    await expect(nodes).toHaveCount(1);
    await expect(node_0).toBeVisible();

    await page.keyboard.press('Control+y');
    await expect(referenceNode).toBeVisible();
    await expect(nodes).toHaveCount(2);
  });

  test('delete the target node of a reference, the reference node is deleted too and undo restores both', async ({ page }) => {
    const nodes = getVisibleNodes(page);
    const referenceNode = nodes.filter({ hasText: 'ref (dummy)' });

    const node_0 = await addNode(page, 'Dummy', 0);
    await node_0.click({ button: 'right' });
    await page.getByText('Create reference').click();
    await expect(nodes).toHaveCount(2);

    await node_0.click();
    await page.keyboard.press('Delete');
    await expect(nodes).toHaveCount(0);

    await page.keyboard.press('Control+z');
    await expect(nodes).toHaveCount(2);
    await expect(referenceNode).toHaveCount(1);
  });

  test('delete the reference node itself, undo restores it and redo deletes it again', async ({ page }) => {
    const nodes = getVisibleNodes(page);
    const referenceNode = nodes.filter({ hasText: 'ref (dummy)' });

    const node_0 = await addNode(page, 'Dummy', 0);
    await node_0.click({ button: 'right' });
    await page.getByText('Create reference').click();
    await expect(referenceNode).toBeVisible();
    await expect(nodes).toHaveCount(2);

    await referenceNode.click();
    await page.keyboard.press('Delete');
    await expect(referenceNode).toHaveCount(0);
    await expect(nodes).toHaveCount(1);
    await expect(node_0).toBeVisible();

    await page.keyboard.press('Control+z');
    await expect(referenceNode).toBeVisible();
    await expect(nodes).toHaveCount(2);

    await page.keyboard.press('Control+y');
    await expect(referenceNode).toHaveCount(0);
    await expect(nodes).toHaveCount(1);
    await expect(node_0).toBeVisible();
  });
});