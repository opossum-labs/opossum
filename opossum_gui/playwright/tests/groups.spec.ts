import { test, expect } from '@playwright/test';
import { dragElementByOffset, connectElements, addNode, getEdges } from './helpers/editor_actions';

test.describe('Opossum checklist: 4. Groups', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test.describe('Creating a group', () => {
    test('convert two connected nodes to a group, undo brings them back, redo creates the group again', async ({ page }) => {
     // Helpers to count all visible nodes and connections on the active canvas
      const nodes = page.locator('[data-testid^="node-"]:visible');
      const edges = getEdges(page);

      const node_0 = await addNode(page, 'Dummy', 0);
      const node_1 = await addNode(page, 'Dummy', 1);
      await dragElementByOffset(page, node_0, -150, 0);

      const sourcePort = node_0.getByTestId('port-output-output_1');
      const targetPort = node_1.getByTestId('port-input-input_1');
      await connectElements(page, sourcePort, targetPort);
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);

      const box_0 = await node_0.boundingBox();
      const box_1 = await node_1.boundingBox();
      expect(box_0).not.toBeNull();
      expect(box_1).not.toBeNull();

      await page.mouse.move(box_0!.x - 30, box_0!.y - 30);
      await page.mouse.down();
      await page.mouse.move(box_1!.x + box_1!.width + 30, box_1!.y + box_1!.height + 30, { steps: 10 });
      await page.mouse.up();

      await page.getByRole('button', { name: 'Convert nodes to group' }).click();

      const group = nodes.filter({ hasText: 'new group' });
      await expect(group).toBeVisible();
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
      const nodes = page.locator('[data-testid^="node-"]');
      const edges = getEdges(page);
      const convertButton = page.getByRole('button', { name: 'Convert nodes to group' });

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

      const box_0 = await node_0.boundingBox();
      const box_1 = await node_1.boundingBox();
      expect(box_0).not.toBeNull();
      expect(box_1).not.toBeNull();

      const left = box_0!.x - 30;
      const right = box_1!.x + box_1!.width + 30;
      const top = Math.min(box_0!.y, box_1!.y) - 30;
      const bottom = Math.max(box_0!.y + box_0!.height, box_1!.y + box_1!.height) + 30;

      await page.mouse.move(left, top);
      await page.mouse.down();
      await page.mouse.move(right, bottom, { steps: 10 });
      await page.mouse.up();

      await expect(convertButton).toBeVisible();
      await convertButton.click();

      const group = nodes.filter({ hasText: 'new group' });
      await expect(group).toHaveCount(1);
      await expect(nodes).toHaveCount(2);
      await expect(edges).toHaveCount(1);

      await group.dblclick();

      const inner = page.locator('[data-testid^="node-"]:visible');
      await expect(inner).toHaveCount(2);

      const inner_0 = await inner.nth(0).boundingBox();
      const inner_1 = await inner.nth(1).boundingBox();
      expect(inner_0).not.toBeNull();
      expect(inner_1).not.toBeNull();

      const inner_left = Math.min(inner_0!.x, inner_1!.x) - 30;
      const inner_right = Math.max(inner_0!.x + inner_0!.width, inner_1!.x + inner_1!.width) + 30;
      const inner_top = Math.min(inner_0!.y, inner_1!.y) - 30;
      const inner_bottom = Math.max(inner_0!.y + inner_0!.height, inner_1!.y + inner_1!.height) + 30;

      await page.mouse.move(inner_left, inner_top);
      await page.mouse.down();
      await page.mouse.move(inner_right, inner_bottom, { steps: 10 });
      await page.mouse.up();

      await expect(convertButton).toBeVisible();
      await convertButton.click();

      await expect(inner).toHaveCount(1);
    });
  });

  test.describe('Drag and drop into a group', () => {
    test('drag a node onto a group, undo brings it back outside, redo puts it inside again', async ({ page }) => {
      const nodes = page.locator('[data-testid^="node-"]');
      const convertButton = page.getByRole('button', { name: 'Convert nodes to group' });

      const node_0 = await addNode(page, 'Dummy', 0);
      const node_1 = await addNode(page, 'Dummy', 1);
      const node_2 = await addNode(page, 'Dummy', 2);

      await dragElementByOffset(page, node_2, 450, 0);
      await dragElementByOffset(page, node_1, 150, 0);
      await dragElementByOffset(page, node_0, -150, 0);

      await connectElements(page, node_0.getByTestId('port-output-output_1'), node_1.getByTestId('port-input-input_1'));

      const box_0 = await node_0.boundingBox();
      const box_1 = await node_1.boundingBox();
      expect(box_0).not.toBeNull();
      expect(box_1).not.toBeNull();

      const left = box_0!.x - 30;
      const right = box_1!.x + box_1!.width + 30;
      const top = Math.min(box_0!.y, box_1!.y) - 30;
      const bottom = Math.max(box_0!.y + box_0!.height, box_1!.y + box_1!.height) + 30;

      await page.mouse.move(left, top);
      await page.mouse.down();
      await page.mouse.move(right, bottom, { steps: 10 });
      await page.mouse.up();

      await expect(convertButton).toBeVisible();
      await convertButton.click();

      const group = nodes.filter({ hasText: 'new group' });
      const lone = nodes.filter({ hasText: 'dummy' });
      await expect(group).toHaveCount(1);
      await expect(lone).toHaveCount(1);
      await expect(nodes).toHaveCount(2);

      const group_box = await group.boundingBox();
      const lone_box = await lone.boundingBox();
      expect(group_box).not.toBeNull();
      expect(lone_box).not.toBeNull();

      const offset_x = (group_box!.x + group_box!.width / 2) - (lone_box!.x + lone_box!.width / 2);
      const offset_y = (group_box!.y + group_box!.height / 2) - (lone_box!.y + lone_box!.height / 2);

      await dragElementByOffset(page, lone, offset_x, offset_y);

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