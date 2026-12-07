import { test, expect } from '@playwright/test';
import {
  dragElementByOffset,
  connectElements,
  addNode,
  getEdges,
  getVisibleNodes,
  getNodeCanvasPos,
  selectNodesWithBox,
} from './helpers/editor_actions';

test.describe('Check 1: Nodes', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('add a node, undo removes it and redo restores it at the same position', async ({ page }) => {
    const node_0 = await addNode(page, 'Dummy', 0);
    const startPos = await getNodeCanvasPos(node_0);

    await node_0.click();
    await page.keyboard.press('Control+z');
    await expect(node_0).not.toBeVisible();

    await page.keyboard.press('Control+y');
    await expect(node_0).toBeVisible();
    await expect(async () => {
      const pos = await getNodeCanvasPos(node_0);
      expect(Math.abs(pos.x - startPos.x)).toBeLessThanOrEqual(1);
      expect(Math.abs(pos.y - startPos.y)).toBeLessThanOrEqual(1);
    }).toPass();
  });

  test('delete a connected node, undo restores node and connection, redo deletes again', async ({ page }) => {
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
    const createdEdge = page.getByTestId('edge-0');
    await expect(createdEdge).toBeVisible();

    await node_1.click();
    await page.keyboard.press('Delete');
    await expect(node_1).not.toBeVisible();
    await expect(createdEdge).not.toBeVisible();

    await page.keyboard.press('Control+z');
    await expect(nodes).toHaveCount(2);
    await expect(edges).toHaveCount(1);

    await page.keyboard.press('Control+y');
    await expect(nodes).toHaveCount(1);
    await expect(edges).toHaveCount(0);
  });

  test('move a node, undo restores the position and redo moves it again', async ({ page }) => {
    const node_0 = await addNode(page, 'Dummy', 0);
    const startPos = await getNodeCanvasPos(node_0);

    await dragElementByOffset(page, node_0, 200, 100);
    const movedPos = await getNodeCanvasPos(node_0);
    expect(movedPos.x).toBeGreaterThan(startPos.x + 150);
    expect(movedPos.y).toBeGreaterThan(startPos.y + 50);

    await page.keyboard.press('Control+z');
    await expect(async () => {
      const pos = await getNodeCanvasPos(node_0);
      expect(Math.abs(pos.x - startPos.x)).toBeLessThanOrEqual(1);
      expect(Math.abs(pos.y - startPos.y)).toBeLessThanOrEqual(1);
    }).toPass();

    await page.keyboard.press('Control+y');
    await expect(async () => {
      const pos = await getNodeCanvasPos(node_0);
      expect(Math.abs(pos.x - movedPos.x)).toBeLessThanOrEqual(1);
      expect(Math.abs(pos.y - movedPos.y)).toBeLessThanOrEqual(1);
    }).toPass();
  });

  test('delete two nodes together, one undo brings both back, one redo deletes both again', async ({ page }) => {
    const nodes = getVisibleNodes(page);
    const edges = getEdges(page);

    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);
    const node_2 = await addNode(page, 'Dummy', 2);
    const node_3 = await addNode(page, 'Dummy', 3);

    await dragElementByOffset(page, node_3, 300, 0);
    await dragElementByOffset(page, node_2, 100, 0);
    await dragElementByOffset(page, node_1, -100, 0);
    await dragElementByOffset(page, node_0, -300, 0);

    await connectElements(page, node_0.getByTestId('port-output-output_1'), node_1.getByTestId('port-input-input_1'));
    await connectElements(page, node_1.getByTestId('port-output-output_1'), node_2.getByTestId('port-input-input_1'));
    await connectElements(page, node_2.getByTestId('port-output-output_1'), node_3.getByTestId('port-input-input_1'));
    await expect(nodes).toHaveCount(4);
    await expect(edges).toHaveCount(3);

    await selectNodesWithBox(page, [node_1, node_2]);
    await page.keyboard.press('Delete');

    await expect(nodes).toHaveCount(2);
    await expect(edges).toHaveCount(0);
    await expect(node_0).toBeVisible();
    await expect(node_3).toBeVisible();

    await node_0.click();
    await page.keyboard.press('Control+z');
    await expect(nodes).toHaveCount(4);
    await expect(edges).toHaveCount(3);

    await page.keyboard.press('Control+y');
    await expect(nodes).toHaveCount(2);
    await expect(edges).toHaveCount(0);
  });
});