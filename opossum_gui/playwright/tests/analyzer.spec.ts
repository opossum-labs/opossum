import { test, expect } from '@playwright/test';
import {
  dragElementByOffset,
  addNode,
  addAnalyzer,
  getVisibleNodes,
  getNodeCanvasPos,
} from './helpers/editor_actions';

test.describe('Check 7: Analyzer', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('add an analyzer, undo removes it and redo adds it again', async ({ page }) => {
    const analyzer = await addAnalyzer(page, 'RayTracing');
    await expect(page.getByText('Analyzer Configuration')).toBeVisible();

    await analyzer.click();
    await page.keyboard.press('Control+z');
    await expect(analyzer).not.toBeVisible();

    await page.keyboard.press('Control+y');
    await expect(analyzer).toBeVisible();
  });

  test('delete an analyzer, undo restores it and redo deletes it again', async ({ page }) => {
    const analyzer = await addAnalyzer(page, 'RayTracing');

    await analyzer.click();
    await page.keyboard.press('Delete');
    await expect(analyzer).not.toBeVisible();

    await page.keyboard.press('Control+z');
    await expect(analyzer).toBeVisible();

    await page.keyboard.press('Control+y');
    await expect(analyzer).not.toBeVisible();
  });

  test('change an analyzer setting, undo shows the old value in the panel and redo shows the new value', async ({ page }) => {
    const analyzer = await addAnalyzer(page, 'RayTracing');

    const minEnergyInput = page.getByLabel('Minimum ray energy');
    await expect(minEnergyInput).toBeVisible();
    const initialValue = await minEnergyInput.inputValue();

    await minEnergyInput.click();
    await minEnergyInput.fill('1 uJ');
    await page.keyboard.press('Enter');
    await expect(minEnergyInput).not.toHaveValue(initialValue);
    const updatedValue = await minEnergyInput.inputValue();

    await analyzer.click();
    await page.keyboard.press('Control+z');
    await expect(minEnergyInput).toHaveValue(initialValue);

    await page.keyboard.press('Control+y');
    await expect(minEnergyInput).toHaveValue(updatedValue);
  });

  test('move an analyzer, undo restores the position and redo moves it again', async ({ page }) => {
    const analyzer = await addAnalyzer(page, 'RayTracing');
    const startPos = await getNodeCanvasPos(analyzer);

    await dragElementByOffset(page, analyzer, 200, 100);
    const movedPos = await getNodeCanvasPos(analyzer);
    expect(movedPos.x).toBeGreaterThan(startPos.x + 150);
    expect(movedPos.y).toBeGreaterThan(startPos.y + 50);

    await page.keyboard.press('Control+z');
    await expect(async () => {
      const pos = await getNodeCanvasPos(analyzer);
      expect(pos.x).toBeCloseTo(startPos.x, 2);
      expect(pos.y).toBeCloseTo(startPos.y, 2);
    }).toPass();

    await page.keyboard.press('Control+y');
    await expect(async () => {
      const pos = await getNodeCanvasPos(analyzer);
      expect(pos.x).toBeCloseTo(movedPos.x, 2);
      expect(pos.y).toBeCloseTo(movedPos.y, 2);
    }).toPass();
  });

  test('add a source port node, undo removes it and redo adds it again', async ({ page }) => {
    const analyzer = await addAnalyzer(page, 'RayTracing');
    const sourcePorts = getVisibleNodes(page).filter({ hasText: 'source port' });

    await expect(page.getByText('No Source Ports found.')).toBeVisible();

    await addNode(page, 'Source port');
    await expect(sourcePorts).toHaveCount(1);

    await analyzer.click();
    await expect(page.getByText('No Source Ports found.')).not.toBeVisible();

    await page.keyboard.press('Control+z');
    await expect(sourcePorts).toHaveCount(0);
    await analyzer.click();
    await expect(page.getByText('No Source Ports found.')).toBeVisible();

    await page.keyboard.press('Control+y');
    await expect(sourcePorts).toHaveCount(1);
  });

  test('delete a source port node, undo restores exactly one source port', async ({ page }) => {
    const analyzer = await addAnalyzer(page, 'RayTracing');
    const sourcePorts = getVisibleNodes(page).filter({ hasText: 'source port' });

    await addNode(page, 'Source port');
    await expect(sourcePorts).toHaveCount(1);

    await sourcePorts.first().click();
    await page.keyboard.press('Delete');
    await expect(sourcePorts).toHaveCount(0);

    await page.keyboard.press('Control+z');
    await expect(sourcePorts).toHaveCount(1);

    await analyzer.click();
    await expect(page.getByText('Analyzer Configuration')).toBeVisible();
  });
});