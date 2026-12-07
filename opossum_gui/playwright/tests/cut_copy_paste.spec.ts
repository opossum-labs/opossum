import { test, expect } from '@playwright/test';
import {
  dragElementByOffset,
  connectElements,
  addNode,
  getEdges,
  getNodeCanvasPos,
  selectNodesWithBox
} from './helpers/editor_actions';

test.describe('Opossum checklist: 5. Cut / Copy / Paste', () => {
  test.beforeEach(async ({ page }) => {
    // Open the editor before every test
    await page.goto('/');
  });

  test.describe('Copy -> Paste', () => {
    test('copy a node and paste it, undo removes the copy and redo brings it back', async ({ page }) => {
      // Helper to count all visible nodes on the screen
      const nodes = page.locator('[data-testid^="node-"]:visible');

      // Add one node
      const node_0 = await addNode(page, 'Dummy', 0);
      await expect(nodes).toHaveCount(1);

      // Select the node and press Ctrl+C
      await node_0.click();
      await page.keyboard.press('Control+c');

      // Press Ctrl+V: a duplicate appears
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(2);

      // Press Ctrl+Z: the pasted node disappears, the original stays
      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(1);

      // Press Ctrl+Y: the pasted node comes back
      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(2);
    });
  });

  test.describe('Cut -> Paste', () => {
    test('cut a node and paste it elsewhere, one undo reverses both and redo moves it again', async ({ page }) => {
      // Helper to count all visible nodes on the screen
      const nodes = page.locator('[data-testid^="node-"]:visible');

      // Add one node and remember where it is
      const node_0 = await addNode(page, 'Dummy', 0);
      const startBox = await node_0.boundingBox();
      expect(startBox).not.toBeNull();
      const startCanvasPos = await getNodeCanvasPos(node_0);

      // Select the node and press Ctrl+X (marks node as cut until pasted)
      await node_0.click();
      await page.keyboard.press('Control+x');

      // Move the mouse to another place and press Ctrl+V: the node moves there
      await page.mouse.move(startBox!.x + 250, startBox!.y + 100);
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(1);

      // The node should be at the new place
      const pastedCanvasPos = await getNodeCanvasPos(nodes.first());
      expect(pastedCanvasPos.x).toBeGreaterThan(startCanvasPos.x + 150);

      // Press Ctrl+Z only once: paste and cut are reversed together, the node is back at the start
      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(1);
      await expect(async () => {
        const pos = await getNodeCanvasPos(nodes.first());
        expect(Math.abs(pos.x - startCanvasPos.x)).toBeLessThanOrEqual(1);
        expect(Math.abs(pos.y - startCanvasPos.y)).toBeLessThanOrEqual(1);
      }).toPass();

      // Press Ctrl+Y: the node is moved again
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
      // Helpers to count all visible nodes and connections on the active canvas
      const nodes = page.locator('[data-testid^="node-"]:visible');
      const edges = getEdges(page);

      // Add two nodes
      const node_0 = await addNode(page, 'Dummy', 0);
      const node_1 = await addNode(page, 'Dummy', 1);

      // Move the first node away, so the two nodes do not sit on top of each other
      await dragElementByOffset(page, node_0, -150, 0);

      // Connect the two nodes with a line
      await connectElements(
        page,
        node_0.getByTestId('port-output-output_1'),
        node_1.getByTestId('port-input-input_1')
      );

      // Select both nodes by drawing a rectangle around them
      const box_0 = await node_0.boundingBox();
      const box_1 = await node_1.boundingBox();
      expect(box_0).not.toBeNull();
      expect(box_1).not.toBeNull();

      const minX = Math.min(box_0!.x, box_1!.x) - 30;
      const minY = Math.min(box_0!.y, box_1!.y) - 30;
      const maxX = Math.max(box_0!.x + box_0!.width, box_1!.x + box_1!.width) + 30;
      const maxY = Math.max(box_0!.y + box_0!.height, box_1!.y + box_1!.height) + 30;

      await page.mouse.move(minX, minY);
      await page.mouse.down();
      await page.mouse.move(maxX, maxY, { steps: 10 });
      await page.mouse.up();

      // Click the green "Convert nodes to group" button
      await page.getByRole('button', { name: 'Convert nodes to group' }).click();
      const group = nodes.filter({ hasText: 'new group' });
      await expect(group).toBeVisible();
      await expect(nodes).toHaveCount(1);

      // Select the group, press Ctrl+C and Ctrl+V: a second group appears
      await group.click();
      await page.keyboard.press('Control+c');
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(2);

      // Open the pasted group: the line between the two inner nodes is still there
      await nodes.last().dblclick();
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);
      await page.getByRole('tab', { name: 'unsaved' }).click();

      // Select the pasted group so the editor listens to the keyboard
      await nodes.last().click();

      // Press Ctrl+Z: the pasted group disappears
      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(1);

      // Press Ctrl+Y: the pasted group comes back
      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(2);

      // The log must not show any Error 400
      await expect(page.getByText(/Error 400/)).toHaveCount(0);
    });
  });

  test.describe('Pasting a double-nested group', () => {
    test('copy and paste a group that contains another group, undo and redo work and the log shows no error', async ({ page }) => {
      // Helper to count all visible nodes on the screen
      const nodes = page.locator('[data-testid^="node-"]:visible');

      // Add two nodes
      const node_0 = await addNode(page, 'Dummy', 0);
      const node_1 = await addNode(page, 'Dummy', 1);

      // Move the first node away, so the two nodes do not sit on top of each other
      await dragElementByOffset(page, node_0, -150, 0);

      // Connect the two nodes with a line
      await connectElements(
        page,
        node_0.getByTestId('port-output-output_1'),
        node_1.getByTestId('port-input-input_1')
      );

      // Select both inner nodes via marquee box
      await selectNodesWithBox(page, [node_0, node_1]);
      await page.getByRole('button', { name: 'Convert nodes to group' }).click();
      const innerGroup = nodes.filter({ hasText: 'new group' });
      await expect(innerGroup).toBeVisible();

      // Add two more nodes (addNode now returns the exact new node regardless of index!)
      // and move them to the left where plenty of visible canvas space is available
      const node_2 = await addNode(page, 'Dummy');
      const node_3 = await addNode(page, 'Dummy');
      await dragElementByOffset(page, node_2, -200, -70);
      await dragElementByOffset(page, node_3, -200, 70);
      await expect(nodes).toHaveCount(3);

      // Select the inner group and both new nodes via marquee box
      await selectNodesWithBox(page, [innerGroup, node_2, node_3]);
      await page.getByRole('button', { name: 'Convert nodes to group' }).click();
      await expect(nodes).toHaveCount(1);

      // Select the outer group, press Ctrl+C and Ctrl+V: a second outer group appears
      await nodes.first().click();
      await page.keyboard.press('Control+c');
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(2);

      // Select the pasted group and press Ctrl+Z: the pasted group disappears
      await nodes.last().click();
      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(1);

      // Press Ctrl+Y: the pasted group comes back
      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(2);

      // The log must not show any Error 400
      await expect(page.getByText(/Error 400/)).toHaveCount(0);
    });
  });

  test.describe('Cut special cases', () => {
    test('cut one of two connected nodes, the connection is lost and undo restores node and connection', async ({ page }) => {
      // Helpers to count all visible nodes and all connections on the screen
      const nodes = page.locator('[data-testid^="node-"]:visible');
      const edges = getEdges(page);

      // Add two nodes
      const node_0 = await addNode(page, 'Dummy', 0);
      const node_1 = await addNode(page, 'Dummy', 1);

      // Move the first node away, so the two nodes do not sit on top of each other
      await dragElementByOffset(page, node_0, -300, 0);

      // Connect the two nodes with a line
      await connectElements(
        page,
        node_0.getByTestId('port-output-output_1'),
        node_1.getByTestId('port-input-input_1')
      );
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);

      // Select the second node and press Ctrl+X
      await node_1.click();
      await page.keyboard.press('Control+x');

      // Move the mouse to another place and press Ctrl+V: the node moves, the line is lost
      await page.mouse.move(600, 500);
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(0);

      // Press Ctrl+Z once: the node and its line are back as before
      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);
    });

    test('cut a node that a reference node points to, paste it back, the connection is there and undo and redo work', async ({ page }) => {
   // Helpers to count all visible nodes and all connections on the screen
   const nodes = page.locator('[data-testid^="node-"]:visible');
   const edges = getEdges(page);

   // Add target node (node_0) and a downstream node (node_1)
   const node_0 = await addNode(page, 'Dummy', 0);
   const node_1 = await addNode(page, 'Dummy', 1);
   await dragElementByOffset(page, node_0, -250, -100);
   await dragElementByOffset(page, node_1, 250, 100);

   // Right click node_0 and choose the reference node option
   await node_0.click({ button: 'right' });
   await page.getByText('Create reference').click();
   await expect(nodes).toHaveCount(3);

   // Connect the reference node to node_1 (avoids a direct self-loop node_0 -> ref(node_0))
   const referenceNode = nodes.filter({ hasText: 'ref (dummy)' });
   const sourcePort = referenceNode.getByTestId('port-output-output_1');
   const targetPort = node_1.getByTestId('port-input-input_1');
   await connectElements(page, sourcePort, targetPort);
   await expect(edges).toHaveCount(1);

   // Select node 0 (target of the reference node) and press Ctrl+X
   await node_0.click();
   await page.keyboard.press('Control+x');

   // Move the mouse to an empty place and press Ctrl+V: node_0 moves and the reference connection stays
   await page.mouse.move(400, 450);
   await page.keyboard.press('Control+v');
   await expect(nodes).toHaveCount(3);
   await expect(edges).toHaveCount(1);

   // Press Ctrl+Z once: node_0 is back at its original place and connection is intact
   await page.keyboard.press('Control+z');
   await expect(nodes).toHaveCount(3);
   await expect(edges).toHaveCount(1);

   // Press Ctrl+Y once: node_0 is moved again and the connection is still there
   await page.keyboard.press('Control+y');
   await expect(nodes).toHaveCount(3);
   await expect(edges).toHaveCount(1);
 });

    test('cut and paste a node twice in a row, undo and redo work for both', async ({ page }) => {
      // Helper to count all visible nodes on the screen
      const nodes = page.locator('[data-testid^="node-"]:visible');

      // Add one node
      const node_0 = await addNode(page, 'Dummy', 0);

      // First cut and paste
      await node_0.click();
      await page.keyboard.press('Control+x');
      await page.mouse.move(500, 400);
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(1);
      const firstCanvasPos = await getNodeCanvasPos(nodes.first());

      // Second cut and paste of the pasted node
      await nodes.first().click();
      await page.keyboard.press('Control+x');
      await page.mouse.move(800, 500);
      await page.keyboard.press('Control+v');
      await expect(nodes).toHaveCount(1);
      const secondCanvasPos = await getNodeCanvasPos(nodes.first());
      expect(secondCanvasPos.x).toBeGreaterThan(firstCanvasPos.x + 100);

      // Press Ctrl+Z once: the second move is undone, the node is at the first place
      await page.keyboard.press('Control+z');
      await expect(nodes).toHaveCount(1);
      await expect(async () => {
        const pos = await getNodeCanvasPos(nodes.first());
        expect(Math.abs(pos.x - firstCanvasPos.x)).toBeLessThanOrEqual(1);
      }).toPass();

      // Press Ctrl+Y: the second move is done again
      await page.keyboard.press('Control+y');
      await expect(nodes).toHaveCount(1);
      await expect(async () => {
        const pos = await getNodeCanvasPos(nodes.first());
        expect(Math.abs(pos.x - secondCanvasPos.x)).toBeLessThanOrEqual(1);
      }).toPass();
    });
  });
});