import { test, expect } from '@playwright/test';
import {
  dragElementByOffset,
  connectElements,
  addNode,
  getEdges,
  getVisibleNodes,
  deleteEdge,
} from './helpers/editor_actions';

test.describe('Check 2: Connections', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('drag from an output port to an input port, a connection is created', async ({ page }) => {
    const edges = getEdges(page);

    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);
    await dragElementByOffset(page, node_0, -300, 0);

    await expect(edges).toHaveCount(0);

    await connectElements(
      page,
      node_0.getByTestId('port-output-output_1'),
      node_1.getByTestId('port-input-input_1')
    );

    await expect(page.getByTestId('edge-0')).toBeVisible();
    await expect(edges).toHaveCount(1);
  });

  test('connect two nodes, undo removes the connection and redo restores it', async ({ page }) => {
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
    await expect(edges).toHaveCount(1);

    await node_0.click();
    await page.keyboard.press('Control+z');
    await expect(edges).toHaveCount(0);
    await expect(nodes).toHaveCount(2);

    await page.keyboard.press('Control+y');
    await expect(edges).toHaveCount(1);
    await expect(nodes).toHaveCount(2);
  });

  test('delete a connection, undo restores it', async ({ page }) => {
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

    await deleteEdge(page, createdEdge);
    await expect(edges).toHaveCount(0);

    await node_0.click();
    await page.keyboard.press('Control+z');
    await expect(edges).toHaveCount(1);
    await expect(nodes).toHaveCount(2);
  });
});