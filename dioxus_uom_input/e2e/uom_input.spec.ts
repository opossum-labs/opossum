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
  test('handles dimensionless transmission ratios in percent and unitless form', async ({ page }) => {
    const transInput = page.locator('#input-transmission');
    await expect(transInput).toHaveValue('98.5 %');
    await expect(page.locator('#display-transmission-ratio')).toHaveText('0.985');

    await transInput.fill('99,25');
    await transInput.press('Enter');

    await expect(transInput).toHaveValue('99.25 %');
    await expect(page.locator('#display-transmission-pct')).toHaveText('99.25 %');
    await expect(page.locator('#display-transmission-ratio')).toHaveText('0.9925');
  });

  test('supports inch quote notation (2") for optic diameters', async ({ page }) => {
    const diameterInput = page.locator('#input-diameter');
    await expect(diameterInput).toHaveValue('2"');
    await expect(page.locator('#display-diameter-mm')).toHaveText('50.8 mm');

    await diameterInput.fill('1.5"');
    await diameterInput.press('Enter');
    await expect(diameterInput).toHaveValue('1.5"');
    await expect(page.locator('#display-diameter-mm')).toHaveText('38.1 mm');

    await diameterInput.fill('0,5');
    await diameterInput.press('Enter');
    await expect(diameterInput).toHaveValue('0.5"');
    await expect(page.locator('#display-diameter-mm')).toHaveText('12.7 mm');
  });

  test('parses grating line density in 1/mm and lines/mm', async ({ page }) => {
    const densityInput = page.locator('#input-line-density');
    await expect(densityInput).toHaveValue('1200 1/mm');
    await expect(page.locator('#display-density-per-cm')).toHaveText('12000 1/cm');

    await densityInput.fill('1800 lines/mm');
    await densityInput.press('Enter');

    await expect(densityInput).toHaveValue('1800 lines/mm');
    await expect(page.locator('#display-density-per-mm')).toHaveText('1800 1/mm');
    await expect(page.locator('#display-density-per-cm')).toHaveText('18000 1/cm');
  });
  test('parses and formats scientific power-of-10 notation (1.4*10^8 W/cm²)', async ({ page }) => {
    const irradianceInput = page.locator('#input-irradiance');
    await expect(irradianceInput).toHaveValue('1.4e8 W/cm²');
    await expect(page.locator('#display-irradiance-gwcm2')).toHaveText('0.14 GW/cm²');

    await irradianceInput.fill('2.5*10^9 W/cm²');
    await irradianceInput.press('Enter');

    await expect(irradianceInput).toHaveValue('2.5e9 W/cm²');
    await expect(page.locator('#display-irradiance-wcm2')).toHaveText('2.5e9 W/cm²');
    await expect(page.locator('#display-irradiance-gwcm2')).toHaveText('2.5 GW/cm²');
  });

  test('increments and decrements selected digit with ArrowUp/ArrowDown and publishes immediately', async ({ page }) => {
    const focalInput = page.locator('#input-focal-length');
    await expect(focalInput).toHaveValue('500 mm');

    // Select the hundreds digit ('5' at index 0..1) and press ArrowUp twice, then ArrowDown once.
    await focalInput.focus();
    await focalInput.evaluate((el: HTMLInputElement) => el.setSelectionRange(0, 1));
    await focalInput.press('ArrowUp');

    await expect(focalInput).toHaveValue('600 mm');
    await expect(page.locator('#display-focal-m')).toHaveText('0.6 m');

    // Selection should stay on the hundreds digit so a second ArrowUp steps to 700 mm.
    await focalInput.press('ArrowUp');
    await expect(focalInput).toHaveValue('700 mm');
    await expect(page.locator('#display-focal-m')).toHaveText('0.7 m');

    await focalInput.press('ArrowDown');
    await expect(focalInput).toHaveValue('600 mm');
    await expect(page.locator('#display-focal-m')).toHaveText('0.6 m');

    // Carry across digit count boundary: "99 mm" -> "109 mm" -> "119 mm"
    await focalInput.fill('99 mm');
    await focalInput.evaluate((el: HTMLInputElement) => el.setSelectionRange(0, 1));
    await focalInput.press('ArrowUp');
    await expect(focalInput).toHaveValue('109 mm');
    await focalInput.press('ArrowUp');
    await expect(focalInput).toHaveValue('119 mm');

    // Fractional digit stepping on transmission ("98.5 %" -> "98.6 %")
    const transInput = page.locator('#input-transmission');
    await expect(transInput).toHaveValue('98.5 %');
    await transInput.focus();
    await transInput.evaluate((el: HTMLInputElement) => el.setSelectionRange(3, 4));
    await transInput.press('ArrowUp');
    await expect(transInput).toHaveValue('98.6 %');
    await expect(page.locator('#display-transmission-ratio')).toHaveText('0.986');

    // Caret after digit ("5|00 mm") steps the digit before the cursor ('5' -> '6')
    await focalInput.fill('500 mm');
    await focalInput.evaluate((el: HTMLInputElement) => el.setSelectionRange(1, 1));
    await focalInput.press('ArrowUp');
    await expect(focalInput).toHaveValue('600 mm');

    // Exponent stepping on scientific notation ("1.4e8 W/cm²" -> "1.4e9 W/cm²")
    const irradianceInput = page.locator('#input-irradiance');
    await expect(irradianceInput).toHaveValue('1.4e8 W/cm²');
    await irradianceInput.focus();
    await irradianceInput.evaluate((el: HTMLInputElement) => el.setSelectionRange(5, 5));
    await irradianceInput.press('ArrowUp');
    await expect(irradianceInput).toHaveValue('1.4e9 W/cm²');
    await expect(page.locator('#display-irradiance-gwcm2')).toHaveText('1.4 GW/cm²');
  });

  test('does not step or publish when input is invalid', async ({ page }) => {
    const focalInput = page.locator('#input-focal-length');
    await focalInput.fill('999 mW');
    await expect(focalInput).toHaveClass(/uom-input--invalid/);

    await focalInput.evaluate((el: HTMLInputElement) => el.setSelectionRange(0, 1));
    await focalInput.press('ArrowUp');

    await expect(focalInput).toHaveValue('999 mW');
    await expect(focalInput).toHaveClass(/uom-input--invalid/);
    await expect(page.locator('#display-focal-m')).toHaveText('0.5 m');
  });
  test('preserves scientific notation for small vacuum pressures (1.3e-3 mBar)', async ({ page }) => {
    const pressureInput = page.locator('#input-pressure');
    await expect(pressureInput).toHaveValue('1.3e-3 mBar');
    await expect(page.locator('#display-pressure-pa')).toHaveText('1.3e-1 Pa');

    await pressureInput.fill('1E-5 mBar');
    await pressureInput.press('Enter');

    await expect(pressureInput).toHaveValue('1e-5 mBar');
    await expect(page.locator('#display-pressure-mbar')).toHaveText('1e-5 mBar');
    await expect(page.locator('#display-pressure-pa')).toHaveText('1e-3 Pa');
  });

  test('keeps caret before unit during rapid mid-string typing and reformats same-value bare input on Enter', async ({ page }) => {
    const focalInput = page.locator('#input-focal-length');
    await expect(focalInput).toHaveValue('500 mm');

    // Place caret right before " mm" ("500| mm") and type digits rapidly without delay.
    await focalInput.focus();
    await focalInput.evaluate((el: HTMLInputElement) => el.setSelectionRange(3, 3));
    await focalInput.pressSequentially('123', { delay: 0 });

    // Digits must stay before the unit, never jumping behind " mm".
    await expect(focalInput).toHaveValue('500123 mm');

    await focalInput.press('Enter');
    await expect(focalInput).toHaveValue('500123 mm');

    // Revert to 500 mm, then enter bare "500" (same formatted result as dom_value "500 mm")
    // and verify Enter still reformats the live DOM input via imperative sync.
    await focalInput.fill('500 mm');
    await focalInput.press('Enter');
    await expect(focalInput).toHaveValue('500 mm');

    await focalInput.fill('500');
    await focalInput.press('Enter');
    await expect(focalInput).toHaveValue('500 mm');
  });
});