import { test, expect } from '@playwright/test';
import {
  dragElementByOffset,
  connectElements,
  addNode,
  getNodeCanvasPos,
  deleteEdge,
} from './helpers/editor_actions';

test.describe('Basic node handling', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('add dummy node and verify type in general settings', async ({ page }) => {
    await addNode(page, 'Dummy', 0);

    const generalTab = page.getByRole('button', { name: 'General' });
    await expect(generalTab).toBeVisible();
    await generalTab.click();

    const nodeTypeInput = page.getByRole('textbox', { name: 'Node Type' });
    await expect(nodeTypeInput).toHaveValue('dummy');
  });

  test('add two dummy nodes and change the name', async ({ page }) => {
    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);

    await dragElementByOffset(page, node_0, -300, 0);

    await node_0.click();
    await page.getByRole('button', { name: 'General' }).click();
    await page.getByRole('textbox', { name: 'Node Name' }).fill('blah');

    await node_1.click();
    await expect(node_0).toContainText('blah');
    await expect(node_1).toContainText('dummy');
  });

  test('add two nodes and delete first one afterwards', async ({ page }) => {
    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);

    await node_0.click();
    await page.keyboard.press('Delete');

    await expect(node_0).not.toBeVisible();
    await expect(node_1).toBeVisible();
  });

  test('should drag a new node to a new position by mouse', async ({ page }) => {
    const node_0 = await addNode(page, 'Dummy', 0);
    const initialPos = await getNodeCanvasPos(node_0);

    await dragElementByOffset(page, node_0, 200, 100);

    const updatedPos = await getNodeCanvasPos(node_0);
    expect(updatedPos.x).toBeGreaterThan(initialPos.x + 150);
    expect(updatedPos.y).toBeGreaterThan(initialPos.y + 50);
  });

  test('should add two nodes and connect them by mouse', async ({ page }) => {
    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);

    await dragElementByOffset(page, node_0, -300, 0);
    await connectElements(
      page,
      node_0.getByTestId('port-output-output_1'),
      node_1.getByTestId('port-input-input_1')
    );

    await expect(page.getByTestId('edge-0')).toBeVisible();
  });

  test('add three connected nodes and delete first connection', async ({ page }) => {
    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);
    const node_2 = await addNode(page, 'Dummy', 2);

    await dragElementByOffset(page, node_0, -300, 0);
    await dragElementByOffset(page, node_2, 300, 0);

    await connectElements(
      page,
      node_0.getByTestId('port-output-output_1'),
      node_1.getByTestId('port-input-input_1')
    );
    const createdEdge_0 = page.getByTestId('edge-0');
    await expect(createdEdge_0).toBeVisible();

    await connectElements(
      page,
      node_1.getByTestId('port-output-output_1'),
      node_2.getByTestId('port-input-input_1')
    );
    const createdEdge_1 = page.getByTestId('edge-1');
    await expect(createdEdge_1).toBeVisible();

    await deleteEdge(page, createdEdge_0);
    await expect(createdEdge_1).toBeVisible();
  });

  test('should update connection distance and revert on negative or invalid input', async ({ page }) => {
    const node_0 = await addNode(page, 'Dummy', 0);
    const node_1 = await addNode(page, 'Dummy', 1);

    await dragElementByOffset(page, node_0, -300, 0);
    await connectElements(
      page,
      node_0.getByTestId('port-output-output_1'),
      node_1.getByTestId('port-input-input_1')
    );
    await expect(page.getByTestId('edge-0')).toBeVisible();

    const distanceInput = page.getByTestId('edge-input-0').locator('input');
    await expect(distanceInput).toBeVisible();

    // 1. Set a valid positive distance and wait for backend confirmation (HTTP 200 + EncodedDocumentDelta)
    const validPatchPromise = page.waitForResponse(
      (resp) => resp.url().includes('/connections') && resp.request().method() === 'PATCH'
    );
    await distanceInput.click();
    await distanceInput.fill('0.2 m');
    await distanceInput.press('Enter');
    const validResponse = await validPatchPromise;
    expect(validResponse.status()).toBe(200);

    const confirmedValidValue = await distanceInput.inputValue();
    expect(confirmedValidValue).not.toContain('-');

    // 2. Negative distance: backend rejects with HTTP 400 and UI reverts
    const invalidPatchPromise = page.waitForResponse(
      (resp) => resp.url().includes('/connections') && resp.request().method() === 'PATCH'
    );
    await distanceInput.click();
    await distanceInput.fill('-0.05 m');
    await distanceInput.press('Enter');
    const invalidResponse = await invalidPatchPromise;
    expect(invalidResponse.status()).toBe(400);
    await expect(distanceInput).toHaveValue(confirmedValidValue);

    // 3. Malformed value without unit: frontend validation reverts immediately
    await distanceInput.click();
    await distanceInput.fill('42');
    await distanceInput.press('Enter');
    await expect(distanceInput).toHaveValue(confirmedValidValue);
  });
});