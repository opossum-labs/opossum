import { test, expect } from '@playwright/test';
import {
  dragElementByOffset,
  connectElements,
  addNode,
  getEdges,
  getVisibleNodes,
  getNodeCanvasPos,
  groupNodes,
} from './helpers/editor_actions';

test.describe('Check 5: Cut/Copy/Paste', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test.describe('Copy -> Paste', () => {
    test('copy a node and paste it, undo removes the copy and redo brings it back', async ({ page }) => {
      const nodes = getVisibleNodes(page);

      const node_0 = await addNode(page, 'Dummy', 0);
      await expect(nodes).toHaveCount(1);

      await node_0.click();
      await page.keyboard.press('Control+c');
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(2);

      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(1);

      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(2);
    });
  });

  test.describe('Cut -> Paste', () => {
    test('cut a node and paste it elsewhere, one undo reverses both and redo moves it again', async ({ page }) => {
      const nodes = getVisibleNodes(page);

      const node_0 = await addNode(page, 'Dummy', 0);
      const startBox = await node_0.boundingBox();
      expect(startBox).not.toBeNull();
      const startCanvasPos = await getNodeCanvasPos(node_0);

      await node_0.click();
      await page.keyboard.press('Control+x');

      await page.mouse.move(startBox!.x + 250, startBox!.y + 100);
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(1);

      const pastedCanvasPos = await getNodeCanvasPos(nodes.first());
      expect(pastedCanvasPos.x).toBeGreaterThan(startCanvasPos.x + 150);

      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(1);
      await expect(async () => {
        const pos = await getNodeCanvasPos(nodes.first());
        expect(Math.abs(pos.x - startCanvasPos.x)).toBeLessThanOrEqual(1);
        expect(Math.abs(pos.y - startCanvasPos.y)).toBeLessThanOrEqual(1);
      }).toPass();

      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(1);
      await expect(async () => {
        const pos = await getNodeCanvasPos(nodes.first());
        expect(Math.abs(pos.x - pastedCanvasPos.x)).toBeLessThanOrEqual(1);
        expect(Math.abs(pos.y - pastedCanvasPos.y)).toBeLessThanOrEqual(1);
      }).toPass();
    });
  });

  test.describe('Pasting a group', () => {
    test('copy and paste a group, internal connection stays, undo removes the group and redo brings it back', async ({ page }) => {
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

      const group = await groupNodes(page, [node_0, node_1]);
      await expect(nodes).toHaveCount(1);

      await group.click();
      await page.keyboard.press('Control+c');
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(2);

      // Open the pasted group: the internal connection between both nodes is preserved
      await nodes.last().dblclick();
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);
      await page.getByRole('tab', { name: 'unsaved' }).click();

      await nodes.last().click();
      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(1);

      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(2);

      await expect(page.getByText(/Error 400/)).toHaveCount(0);
    });
  });

  test.describe('Pasting a double-nested group', () => {
    test('copy and paste a group that contains another group, undo and redo work and the log shows no error', async ({ page }) => {
      const nodes = getVisibleNodes(page);

      const node_0 = await addNode(page, 'Dummy', 0);
      const node_1 = await addNode(page, 'Dummy', 1);
      await dragElementByOffset(page, node_0, -150, 0);

      await connectElements(
        page,
        node_0.getByTestId('port-output-output_1'),
        node_1.getByTestId('port-input-input_1')
      );

      const innerGroup = await groupNodes(page, [node_0, node_1]);

      const node_2 = await addNode(page, 'Dummy');
      const node_3 = await addNode(page, 'Dummy');
      await dragElementByOffset(page, node_2, -200, -70);
      await dragElementByOffset(page, node_3, -200, 70);
      await expect(nodes).toHaveCount(3);

      await groupNodes(page, [innerGroup, node_2, node_3]);
      await expect(nodes).toHaveCount(1);

      await nodes.first().click();
      await page.keyboard.press('Control+c');
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(2);

      await nodes.last().click();
      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(1);

      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(2);

      await expect(page.getByText(/Error 400/)).toHaveCount(0);
    });
  });

  test.describe('Cut special cases', () => {
    test('cut one of two connected nodes, the connection is lost and undo restores node and connection', async ({ page }) => {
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

      await node_1.click();
      await page.keyboard.press('Control+x');

      await page.mouse.move(600, 500);
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(0);

      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);
    });

    test('cut a node that a reference node points to, paste it back, the connection is there and undo and redo work', async ({ page }) => {
      const nodes = getVisibleNodes(page);
      const edges = getEdges(page);

      const node_0 = await addNode(page, 'Dummy', 0);
      const node_1 = await addNode(page, 'Dummy', 1);
      await dragElementByOffset(page, node_0, -250, -100);
      await dragElementByOffset(page, node_1, 250, 100);

      await node_0.click({ button: 'right' });
      await page.getByText('Create reference').click();
      await expect(nodes).toHaveCount(3);

      const referenceNode = nodes.filter({ hasText: 'ref (dummy)' });
      await connectElements(
        page,
        referenceNode.getByTestId('port-output-output_1'),
        node_1.getByTestId('port-input-input_1')
      );
      await expect(edges).toHaveCount(1);

      await node_0.click();
      await page.keyboard.press('Control+x');

      await page.mouse.move(400, 450);
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(3);
      await expect(edges).toHaveCount(1);

      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(3);
      await expect(edges).toHaveCount(1);

      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(3);
      await expect(edges).toHaveCount(1);
    });

    test('cut and paste a node twice in a row, undo and redo work for both', async ({ page }) => {
      const nodes = getVisibleNodes(page);

      const node_0 = await addNode(page, 'Dummy', 0);

      await node_0.click();
      await page.keyboard.press('Control+x');
      await page.mouse.move(500, 400);
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(1);
      const firstCanvasPos = await getNodeCanvasPos(nodes.first());

      await nodes.first().click();
      await page.keyboard.press('Control+x');
      await page.mouse.move(800, 500);
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(1);
      const secondCanvasPos = await getNodeCanvasPos(nodes.first());
      expect(secondCanvasPos.x).toBeGreaterThan(firstCanvasPos.x + 100);

      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(1);
      await expect(async () => {
        const pos = await getNodeCanvasPos(nodes.first());
        expect(Math.abs(pos.x - firstCanvasPos.x)).toBeLessThanOrEqual(1);
      }).toPass();

      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(1);
      await expect(async () => {
        const pos = await getNodeCanvasPos(nodes.first());
        expect(Math.abs(pos.x - secondCanvasPos.x)).toBeLessThanOrEqual(1);
      }).toPass();
    });
  });
});