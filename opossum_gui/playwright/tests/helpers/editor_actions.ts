import { Page, Locator, expect } from '@playwright/test';

/**
 * Returns a locator matching all edge paths while excluding their inline distance input fields.
 *
 * @param page - The active Playwright Page instance.
 */
export function getEdges(page: Page): Locator {
  return page.locator('[data-testid^="edge-"]:not([data-testid^="edge-input-"])');
}

/**
 * Reads the integer canvas coordinates (x, y) of a node relative to its parent transform layer.
 * Immune to sidebar resizing, viewport scrolling, and canvas zoom/pan.
 *
 * @param node - Locator pointing to the target node element.
 */
export async function getNodeCanvasPos(node: Locator): Promise<{ x: number; y: number }> {
  return await node.evaluate((el) => ({
    x: (el as HTMLElement).offsetLeft,
    y: (el as HTMLElement).offsetTop,
  }));
}

/**
 * Drags a DOM element by a relative pixel offset (deltaX, deltaY).
 *
 * @param page - The active Playwright Page instance.
 * @param element - The Playwright Locator pointing to the element to drag.
 * @param deltaX - The horizontal distance to move in pixels (positive = right, negative = left).
 * @param deltaY - The vertical distance to move in pixels (positive = down, negative = up).
 * @param steps - Number of intermediate mousemove events (default: 5) to trigger drag handlers.
 */
export async function dragElementByOffset(
  page: Page,
  element: Locator,
  deltaX: number,
  deltaY: number,
  steps: number = 5
): Promise<void> {
  await expect(element).toBeVisible();
  const box = await element.boundingBox();
  if (!box) {
    throw new Error('Failed to retrieve bounding box for the target element.');
  }
  const startX = box.x + box.width / 2;
  const startY = box.y + box.height / 2;
  const targetX = startX + deltaX;
  const targetY = startY + deltaY;
  await page.mouse.move(startX, startY);
  await page.mouse.down();
  await page.mouse.move(targetX, targetY, { steps });
  await page.mouse.up();
}

/**
 * Performs a drag-and-drop connection between a source port and a target port.
 *
 * @param page - The active Playwright Page instance.
 * @param sourceElement - Locator for the drag origin (e.g., output port).
 * @param targetElement - Locator for the drag destination (e.g., input port).
 * @param steps - Number of intermediate mousemove events (default: 5) for smooth dragging.
 */
export async function connectElements(
  page: Page,
  sourceElement: Locator,
  targetElement: Locator,
  steps: number = 5
): Promise<void> {
  await expect(sourceElement).toBeVisible();
  await expect(targetElement).toBeVisible();
  const sourceBox = await sourceElement.boundingBox();
  const targetBox = await targetElement.boundingBox();
  if (!sourceBox || !targetBox) {
    throw new Error('Failed to retrieve bounding box for source or target element.');
  }
  const fromX = sourceBox.x + sourceBox.width / 2;
  const fromY = sourceBox.y + sourceBox.height / 2;
  const toX = targetBox.x + targetBox.width / 2;
  const toY = targetBox.y + targetBox.height / 2;
  await page.mouse.move(fromX, fromY);
  await page.mouse.down();
  await page.mouse.move(toX, toY, { steps });
  await page.mouse.up();
}

/**
 * Deletes an edge element by directly focusing its SVG path and pressing the 'Delete' key.
 * Bypasses Playwright's actionability checks when foreignObject overlays are present.
 *
 * @param page - The active Playwright Page instance.
 * @param edgeElement - Locator for the SVG path edge element.
 */
export async function deleteEdge(
  page: Page,
  edgeElement: Locator
): Promise<void> {
  await expect(edgeElement).toBeVisible();
  await edgeElement.focus();
  await page.keyboard.press('Delete');
  await expect(edgeElement).not.toBeVisible();
}

/**
 * Adds a new optical node to the scenery editor workspace via the Node menu.
 * Tracks existing visible node test-ids before insertion so the newly created node
 * is identified deterministically regardless of HashMap iteration order or hidden tabs.
 *
 * @param page - The active Playwright Page instance.
 * @param nodeType - The type of node to create (e.g., 'Dummy', 'Lens', 'Mirror'). Defaults to 'Dummy'.
 * @param expectedIndex - Optional expected node index (e.g., 0 for "node-0") to assert its specific test-id.
 * @returns The Playwright Locator pointing to the newly created visible node.
 */
export async function addNode(
  page: Page,
  nodeType: string = 'Dummy',
  expectedIndex?: number
): Promise<Locator> {
  const visibleNodes = page.locator('[data-testid^="node-"]:visible');
  const existingIds = new Set(
    await visibleNodes.evaluateAll((els) =>
      els.map((el) => el.getAttribute('data-testid')).filter((id): id is string => id !== null)
    )
  );

  // 1. Open the Node menu
  const nodeMenu = page.getByRole('button', { name: 'Node', exact: true });
  await expect(nodeMenu).toBeVisible();
  await nodeMenu.click();

  // 2. Click the 'Add Node' menu item
  const addNodeOption = page.getByRole('button', { name: 'Add Node', exact: true });
  await expect(addNodeOption).toBeVisible();
  await addNodeOption.click();

  // 3. Select the requested node type option
  const nodeOption = page.getByRole('button', { name: nodeType });
  await expect(nodeOption).toBeVisible();
  await nodeOption.click();

  // 4. Wait for the new visible node to appear
  await expect(visibleNodes).toHaveCount(existingIds.size + 1);

  if (expectedIndex !== undefined) {
    const createdNode = page.locator(`[data-testid="node-${expectedIndex}"]:visible`);
    await expect(createdNode).toBeVisible();
    return createdNode;
  }

  // Find the exact new data-testid that did not exist before
  const currentIds = await visibleNodes.evaluateAll((els) =>
    els.map((el) => el.getAttribute('data-testid')).filter((id): id is string => id !== null)
  );
  const newId = currentIds.find((id) => !existingIds.has(id));
  if (!newId) {
    throw new Error('Could not determine data-testid of the newly added node.');
  }

  const createdNode = page.locator(`[data-testid="${newId}"]:visible`);
  await expect(createdNode).toBeVisible();
  return createdNode;
}

/**
 * Selects multiple nodes by dragging a marquee selection box around their combined bounding box.
 * Validates that the selection rectangle lies completely within the visible `.graph-editor` viewport
 * and waits for Dioxus to apply `.node-selection` to all target nodes before releasing the mouse.
 *
 * @param page - The active Playwright Page instance.
 * @param targetNodes - Array of node Locators to enclose in the selection box.
 * @param padding - Margin in pixels added around the combined bounding box (default: 20).
 */
export async function selectNodesWithBox(
  page: Page,
  targetNodes: Locator[],
  padding: number = 20
): Promise<void> {
  if (targetNodes.length === 0) {
    throw new Error('selectNodesWithBox requires at least one target node.');
  }

  const editor = page.locator('.graph-editor:visible').first();
  await expect(editor).toBeVisible();
  const editorBox = await editor.boundingBox();
  if (!editorBox) {
    throw new Error('Failed to retrieve bounding box for .graph-editor.');
  }

  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;

  for (const node of targetNodes) {
    await expect(node).toBeVisible();
    const box = await node.boundingBox();
    if (!box) {
      throw new Error('Failed to retrieve bounding box for one of the target nodes.');
    }
    minX = Math.min(minX, box.x);
    minY = Math.min(minY, box.y);
    maxX = Math.max(maxX, box.x + box.width);
    maxY = Math.max(maxY, box.y + box.height);
  }

  const startX = minX - padding;
  const startY = minY - padding;
  const endX = maxX + padding;
  const endY = maxY + padding;

  // Fail fast with a clear diagnostic message if the selection box exceeds the visible editor area
  const editorRight = editorBox.x + editorBox.width;
  const editorBottom = editorBox.y + editorBox.height;
  if (startX < editorBox.x || startY < editorBox.y || endX > editorRight || endY > editorBottom) {
    throw new Error(
      `Selection box [${startX.toFixed(1)}, ${startY.toFixed(1)} -> ${endX.toFixed(1)}, ${endY.toFixed(1)}] ` +
      `exceeds visible .graph-editor bounds [${editorBox.x.toFixed(1)}, ${editorBox.y.toFixed(1)} -> ` +
      `${editorRight.toFixed(1)}, ${editorBottom.toFixed(1)}]. Move nodes further inside the canvas before selecting.`
    );
  }

  await page.mouse.move(startX, startY);
  await page.mouse.down();
  await page.mouse.move(endX, endY, { steps: 10 });
  await expect(page.locator('.node-selection')).toHaveCount(targetNodes.length);
  await page.mouse.up();
}