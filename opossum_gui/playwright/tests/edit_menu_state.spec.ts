import { test, expect, Page, Locator } from '@playwright/test';
import { addNode, getVisibleNodes } from './helpers/editor_actions';

function getEditMenuItems(page: Page): {
  editButton: Locator;
  undoItem: Locator;
  redoItem: Locator;
} {
  const editButton = page.locator('#navbarDropdownEditMenuLink');
  const dropdown = page.locator('#navbarDropdownEditMenuLink + ul.dropdown-menu');
  const undoItem = dropdown.getByRole('button', { name: /^Undo/ });
  const redoItem = dropdown.getByRole('button', { name: /^Redo/ });
  return { editButton, undoItem, redoItem };
}

async function expectEditMenuState(
  page: Page,
  expected: { canUndo: boolean; canRedo: boolean }
): Promise<void> {
  const { editButton, undoItem, redoItem } = getEditMenuItems(page);
  await editButton.click();
  await expect(undoItem).toBeVisible();
  await expect(undoItem).toHaveAttribute('aria-disabled', expected.canUndo ? 'false' : 'true');
  await expect(redoItem).toHaveAttribute('aria-disabled', expected.canRedo ? 'false' : 'true');
  // Close dropdown again so subsequent canvas/menu interactions start clean.
  await editButton.click();
  await expect(undoItem).not.toBeVisible();
}

test.describe('Edit menu Undo/Redo state', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('Undo and Redo start disabled on a fresh project', async ({ page }) => {
    await expectEditMenuState(page, { canUndo: false, canRedo: false });
  });

  test('tracks document edits, menu-triggered Undo/Redo, and clears Redo on a new edit', async ({ page }) => {
    const nodes = getVisibleNodes(page);
    await expectEditMenuState(page, { canUndo: false, canRedo: false });

    // 1. First edit enables Undo and keeps Redo disabled
    await addNode(page, 'Dummy', 0);
    await expect(nodes).toHaveCount(1);
    await expectEditMenuState(page, { canUndo: true, canRedo: false });

    // 2. Click Edit -> Undo directly from the menu
    const { editButton, undoItem, redoItem } = getEditMenuItems(page);
    await editButton.click();
    await expect(undoItem).toHaveAttribute('aria-disabled', 'false');
    await undoItem.click();
    await expect(nodes).toHaveCount(0);
    await expectEditMenuState(page, { canUndo: false, canRedo: true });

    // 3. Click Edit -> Redo directly from the menu
    await editButton.click();
    await expect(redoItem).toHaveAttribute('aria-disabled', 'false');
    await redoItem.click();
    await expect(nodes).toHaveCount(1);
    await expectEditMenuState(page, { canUndo: true, canRedo: false });

    // 4. Add a second node, undo once (both Undo and Redo enabled), then add another node -> Redo clears
    await addNode(page, 'Dummy', 1);
    await expect(nodes).toHaveCount(2);
    await page.keyboard.press('Control+z');
    await expect(nodes).toHaveCount(1);
    await expectEditMenuState(page, { canUndo: true, canRedo: true });

    await addNode(page, 'Dummy');
    await expect(nodes).toHaveCount(2);
    await expectEditMenuState(page, { canUndo: true, canRedo: false });
  });

  test('canvas zoom updates Edit menu state locally and undoes/redoes without backend /delta calls', async ({ page }) => {
    const editor = page.locator('.graph-editor:visible').first();
    const transformLayer = editor.locator('[style*="transform-origin: 0 0"]').first();
    await expect(editor).toBeVisible();
    await expect(transformLayer).toBeVisible();

    const initialTransform = await transformLayer.getAttribute('style');
    const editorBox = await editor.boundingBox();
    if (!editorBox) {
      throw new Error('Failed to retrieve bounding box for .graph-editor.');
    }

    // Zoom with mouse wheel and wait for the 120ms debounce to push the local GuiAction::SetViewport step.
    await page.mouse.move(editorBox.x + editorBox.width / 2, editorBox.y + editorBox.height / 2);
    await page.mouse.wheel(0, -240);

    await expect(async () => {
      const zoomedTransform = await transformLayer.getAttribute('style');
      expect(zoomedTransform).not.toBe(initialTransform);
    }).toPass();

    // Auto-retries while the 120ms zoom debounce commits to UNDO_HISTORY
    const { editButton, undoItem, redoItem } = getEditMenuItems(page);
    await editButton.click();
    await expect(undoItem).toHaveAttribute('aria-disabled', 'false');
    await expect(redoItem).toHaveAttribute('aria-disabled', 'true');

    // Track backend delta requests: pure viewport undo/redo must stay entirely in the frontend
    let deltaRequests = 0;
    const onRequest = (req: { url: () => string; method: () => string }) => {
      if (req.url().includes('/api/document/delta') && req.method() === 'POST') {
        deltaRequests += 1;
      }
    };
    page.on('request', onRequest);

    await undoItem.click();
    await expect(async () => {
      expect(await transformLayer.getAttribute('style')).toBe(initialTransform);
    }).toPass();
    await expectEditMenuState(page, { canUndo: false, canRedo: true });

    await editButton.click();
    await expect(redoItem).toHaveAttribute('aria-disabled', 'false');
    await redoItem.click();
    await expect(async () => {
      expect(await transformLayer.getAttribute('style')).not.toBe(initialTransform);
    }).toPass();
    await expectEditMenuState(page, { canUndo: true, canRedo: false });

    page.off('request', onRequest);
    expect(deltaRequests).toBe(0);
  });

  test('New Project resets both Undo and Redo availability', async ({ page }) => {
    await addNode(page, 'Dummy', 0);
    await addNode(page, 'Dummy', 1);
    await page.keyboard.press('Control+z');
    await expectEditMenuState(page, { canUndo: true, canRedo: true });

    await page.getByRole('button', { name: 'File', exact: true }).click();
    await page.getByText('New Project').click();
    await expect(page.getByRole('heading', { name: 'Unsaved Changes' })).toBeVisible();
    await page.getByRole('button', { name: 'Yes' }).click();

    await expect(getVisibleNodes(page)).toHaveCount(0);
    await expectEditMenuState(page, { canUndo: false, canRedo: false });
  });
});
