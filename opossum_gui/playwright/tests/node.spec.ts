import { test, expect } from '@playwright/test';
import { dragElementByOffset, connectElements, addNode, getEdges } from './helpers/editor_actions';

test.describe('Opossum checklist: 1. Nodes', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('add a node, undo removes it and redo restores it at the same position', async ({ page }) => {
    const node_0 = await addNode(page, 'Dummy', 0);
    const startBox = await node_0.boundingBox();
    expect(startBox).not.toBeNull();

    await node_0.click();

    await page.keyboard.press('Control+z');
    await expect(node_0).not.toBeVisible();

    await page.keyboard.press('Control+y');
    await expect(node_0).toBeVisible();
    await expect(async () => {
      const box = await node_0.boundingBox();
      expect(Math.abs(box!.x - startBox!.x)).toBeLessThan(5);
      expect(Math.abs(box!.y - startBox!.y)).toBeLessThan(5);
    }).toPass();
  });

  test('delete a connected node, undo restores node and connection, redo deletes again', async ({ page }) => {
    const nodes = page.locator('[data-testid^="node-"]');
    const edges = getEdges(page);

    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);
    await dragElementByOffset(page, node_0, -300, 0);

    const sourcePort = node_0.getByTestId('port-output-output_1');
    const targetPort = node_1.getByTestId('port-input-input_1');
    await connectElements(page, sourcePort, targetPort);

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
    const startBox = await node_0.boundingBox();
    expect(startBox).not.toBeNull();

    await dragElementByOffset(page, node_0, 200, 100);
    const movedBox = await node_0.boundingBox();
    expect(movedBox).not.toBeNull();
    expect(movedBox!.x).toBeGreaterThan(startBox!.x + 150);
    expect(movedBox!.y).toBeGreaterThan(startBox!.y + 50);

    await page.keyboard.press('Control+z');
    await expect(async () => {
      const box = await node_0.boundingBox();
      expect(Math.abs(box!.x - startBox!.x)).toBeLessThan(5);
      expect(Math.abs(box!.y - startBox!.y)).toBeLessThan(5);
    }).toPass();

    await page.keyboard.press('Control+y');
    await expect(async () => {
      const box = await node_0.boundingBox();
      expect(Math.abs(box!.x - movedBox!.x)).toBeLessThan(5);
      expect(Math.abs(box!.y - movedBox!.y)).toBeLessThan(5);
    }).toPass();
  });

  test('delete two nodes together, one undo brings both back, one redo deletes both again', async ({ page }) => {
    const nodes = page.locator('[data-testid^="node-"]');
    const edges = getEdges(page);

    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);
    const node_2 = await addNode(page, 'Dummy', 2);
    const node_3 = await addNode(page, 'Dummy', 3);

    await dragElementByOffset(page, node_3, 300, 0);
    await dragElementByOffset(page, node_2, 100, 0);
    await dragElementByOffset(page, node_1, -100, 0);
    await dragElementByOffset(page, node_0, -300, 0);

    const row_0 = await node_0.boundingBox();
    const row_1 = await node_1.boundingBox();
    const row_2 = await node_2.boundingBox();
    const row_3 = await node_3.boundingBox();
    expect(row_0).not.toBeNull();
    expect(row_1).not.toBeNull();
    expect(row_2).not.toBeNull();
    expect(row_3).not.toBeNull();

    await connectElements(page, node_0.getByTestId('port-output-output_1'), node_1.getByTestId('port-input-input_1'));
    await connectElements(page, node_1.getByTestId('port-output-output_1'), node_2.getByTestId('port-input-input_1'));
    await connectElements(page, node_2.getByTestId('port-output-output_1'), node_3.getByTestId('port-input-input_1'));

    await expect(nodes).toHaveCount(4);
    await expect(edges).toHaveCount(3);

    const left = (row_0!.x + row_0!.width + row_1!.x) / 2;
    const right = (row_2!.x + row_2!.width + row_3!.x) / 2;
    const top = Math.min(row_1!.y, row_2!.y) - 30;
    const bottom = Math.max(row_1!.y + row_1!.height, row_2!.y + row_2!.height) + 30;

    await page.mouse.move(left, top);
    await page.mouse.down();
    await page.mouse.move(right, bottom, { steps: 10 });
    await page.mouse.up();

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