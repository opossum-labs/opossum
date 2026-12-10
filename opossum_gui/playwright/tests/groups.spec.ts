import { test, expect } from '@playwright/test';
import {
  dragElementByOffset,
  connectElements,
  addNode,
  getEdges,
  getVisibleNodes,
  groupNodes,
} from './helpers/editor_actions';

test.describe('Check 4: Groups', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test.describe('Creating a group', () => {
    test('convert two connected nodes to a group, undo brings them back, redo creates the group again', async ({ page }) => {
      const nodes = getVisibleNodes(page);
      const edges = getEdges(page);

      const node_0 = await addNode(page, 'Dummy', 0);
      const node_1 = await addNode(page, 'Dummy', 1);
      await dragElementByOffset(page, node_0, -150, 0);

      await connectElements(
        page,
        node_0.getByTestId('port-output-output_1'),
        node_1.getByTestId('port-input-input_1')
      );
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);

      const group = await groupNodes(page, [node_0, node_1]);
      await expect(nodes).toHaveCount(1);

      await group.dblclick();
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);

      await page.getByRole('tab', { name: 'unsaved' }).click();
      await group.click();

      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);
      await expect(group).not.toBeVisible();

      await page.keyboard.press('Control+y');
      await expect(group).toBeVisible();
      await expect(nodes).toHaveCount(1);
    });
  });

  test.describe('Preserving existing mappings', () => {
    test('convert the inner nodes of a group to a subgroup, the group keeps its connection', async ({ page }) => {
      const nodes = getVisibleNodes(page);
      const edges = getEdges(page);

      const node_0 = await addNode(page, 'Dummy', 0);
      const node_1 = await addNode(page, 'Dummy', 1);
      const node_2 = await addNode(page, 'Dummy', 2);

      await dragElementByOffset(page, node_2, 450, 0);
      await dragElementByOffset(page, node_1, 150, 0);
      await dragElementByOffset(page, node_0, -150, 0);

      await connectElements(page, node_0.getByTestId('port-output-output_1'), node_1.getByTestId('port-input-input_1'));
      await connectElements(page, node_1.getByTestId('port-output-output_1'), node_2.getByTestId('port-input-input_1'));
      await expect(nodes).toHaveCount(3);
      await expect(edges).toHaveCount(2);

      const group = await groupNodes(page, [node_0, node_1]);
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);

      await group.dblclick();
      await expect(nodes).toHaveCount(2);

      await groupNodes(page, [nodes.nth(0), nodes.nth(1)]);
      await expect(nodes).toHaveCount(1);
    });
  });

  test.describe('Drag and drop into a group', () => {
    test('drag a node onto a group, undo brings it back outside, redo puts it inside again', async ({ page }) => {
      const nodes = getVisibleNodes(page);

      const node_0 = await addNode(page, 'Dummy', 0);
      const node_1 = await addNode(page, 'Dummy', 1);
      const node_2 = await addNode(page, 'Dummy', 2);

      await dragElementByOffset(page, node_2, 450, 0);
      await dragElementByOffset(page, node_1, 150, 0);
      await dragElementByOffset(page, node_0, -150, 0);

      await connectElements(page, node_0.getByTestId('port-output-output_1'), node_1.getByTestId('port-input-input_1'));

      const group = await groupNodes(page, [node_0, node_1]);
      const lone = nodes.filter({ hasText: 'dummy' });
      await expect(lone).toHaveCount(1);
      await expect(nodes).toHaveCount(2);

      const groupBox = await group.boundingBox();
      const loneBox = await lone.boundingBox();
      expect(groupBox).not.toBeNull();
      expect(loneBox).not.toBeNull();

      const offsetX = groupBox!.x + groupBox!.width / 2 - (loneBox!.x + loneBox!.width / 2);
      const offsetY = groupBox!.y + groupBox!.height / 2 - (loneBox!.y + loneBox!.height / 2);
      await dragElementByOffset(page, lone, offsetX, offsetY);

      await expect(nodes).toHaveCount(1);
      await expect(lone).toHaveCount(0);

      await group.click();
      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(2);
      await expect(lone).toHaveCount(1);

      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(1);
      await expect(lone).toHaveCount(0);
    });
  });
});