import { test, expect } from '@playwright/test';

test.describe('dioxus_uom_input component behavior', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
    await expect(page.locator('#input-focal-length')).toBeVisible({ timeout: 15_000 });
  });

  test('applies default unit when entering a bare number and commits on Enter', async ({ page }) => {
    const focalInput = page.locator('#input-focal-length');
    await expect(focalInput).toHaveValue('500 mm');

    await focalInput.fill('250');
    await focalInput.press('Enter');

    await expect(focalInput).toHaveValue('250 mm');
    await expect(focalInput).not.toHaveClass(/uom-input--invalid/);
    await expect(page.locator('#display-focal-m')).toHaveText('0.25 m');
  });

  test('keeps user-entered unit in KeepUnit mode and commits on blur', async ({ page }) => {
    const focalInput = page.locator('#input-focal-length');

    await focalInput.fill('0,75 m');
    await focalInput.blur();

    await expect(focalInput).toHaveValue('0.75 m');
    await expect(page.locator('#display-focal-mm')).toHaveText('750 mm');
  });

  test('auto-scales SI prefixes in AutoSiPrefix mode', async ({ page }) => {
    const pathInput = page.locator('#input-beam-path');

    await pathInput.fill('2500 m');
    await pathInput.press('Enter');
    await expect(pathInput).toHaveValue('2.5 km');

    await pathInput.fill('532e-9 m');
    await pathInput.press('Enter');
    await expect(pathInput).toHaveValue('532 nm');
  });

  test('parses compound squared units (mJ/mm²) and converts live displays', async ({ page }) => {
    const fluenceInput = page.locator('#input-fluence');

    await fluenceInput.fill('15 mJ/mm²');
    await fluenceInput.press('Enter');

    await expect(fluenceInput).toHaveValue('15 mJ/mm²');
    await expect(fluenceInput).not.toHaveClass(/uom-input--invalid/);
    // 15 mJ/mm² = 1.5 J/cm²
    await expect(page.locator('.uom-display', { hasText: '1.5 J/cm²' })).toBeVisible();
  });

  test('marks dimension mismatches and malformed inputs as invalid', async ({ page }) => {
    const fluenceInput = page.locator('#input-fluence');

    // Wrong dimension: mJ/mm (missing square) instead of mJ/mm²
    await fluenceInput.fill('15 mJ/mm');
    await fluenceInput.press('Enter');

    await expect(fluenceInput).toHaveClass(/uom-input--invalid/);
    await expect(fluenceInput).toHaveAttribute('aria-invalid', 'true');

    // Recover with valid input
    await fluenceInput.fill('3 J/cm²');
    await fluenceInput.press('Enter');
    await expect(fluenceInput).not.toHaveClass(/uom-input--invalid/);
    await expect(fluenceInput).toHaveValue('3 J/cm²');
  });

  test('dynamically locks and unlocks editing when readonly is toggled', async ({ page }) => {
    const focalInput = page.locator('#input-focal-length');
    const toggle = page.locator('#toggle-readonly');

    await expect(focalInput).toBeEditable();

    // Lock input via readonly toggle
    await toggle.check();
    await expect(focalInput).not.toBeEditable();
    await expect(focalInput).toHaveAttribute('readonly', 'true');
    await expect(focalInput).toHaveClass(/uom-input--readonly/);

    // Unlock input again and verify editing works
    await toggle.uncheck();
    await expect(focalInput).toBeEditable();
    await expect(focalInput).not.toHaveClass(/uom-input--readonly/);

    await focalInput.fill('300');
    await focalInput.press('Enter');
    await expect(focalInput).toHaveValue('300 mm');
  });
  test('reverts uncommitted or invalid edits back to the last valid value on Escape', async ({ page }) => {
    const focalInput = page.locator('#input-focal-length');
    await expect(focalInput).toHaveValue('500 mm');

    // 1. Live invalid state while typing, reverted via Escape
    await focalInput.fill('999 mW');
    await expect(focalInput).toHaveClass(/uom-input--invalid/);
    await expect(focalInput).toHaveAttribute('aria-invalid', 'true');

    await focalInput.press('Escape');
    await expect(focalInput).toHaveValue('500 mm');
    await expect(focalInput).not.toHaveClass(/uom-input--invalid/);
    await expect(focalInput).toHaveAttribute('aria-invalid', 'false');

    // 2. Uncommitted valid edit with different unit, reverted via Escape + blur
    await focalInput.fill('1.2 m');
    await focalInput.press('Escape');
    await focalInput.blur();

    await expect(focalInput).toHaveValue('500 mm');
    await expect(page.locator('#display-focal-mm')).toHaveText('500 mm');
  });
});