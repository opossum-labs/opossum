import path from 'path';
import { defineConfig, devices } from '@playwright/test';

// Use the AppLocker-approved browser cache on Windows unless overridden externally
if (
  !process.env.PLAYWRIGHT_BROWSERS_PATH &&
  process.platform === 'win32' &&
  process.env.LOCALAPPDATA
) {
  process.env.PLAYWRIGHT_BROWSERS_PATH = path.join(
    process.env.LOCALAPPDATA,
    '0_gsi_executables',
    'ms-playwright'
  );
}

export default defineConfig({
  outputDir: path.join(__dirname, 'test-results'),
  testDir: './tests',
  timeout: 60 * 1000,
  expect: {
    timeout: 10 * 1000,
  },
  // Sequential execution prevents race conditions on the single backend instance
  workers: 1,
  fullyParallel: false,
  use: {
    actionTimeout: 20 * 1000,
    navigationTimeout: 60 * 1000,
    baseURL: 'http://127.0.0.1:8085',
    trace: 'on-first-retry',
  },
  projects: [
    {
      name: 'firefox',
      use: { ...devices['Desktop Firefox'] },
    },
  ],
  webServer: {
    command: 'dx serve --platform web --port 8085 --addr 127.0.0.1',
    url: 'http://127.0.0.1:8085',
    reuseExistingServer: !process.env.CI,
    timeout: 180 * 1000,
    stdout: 'pipe',
    stderr: 'pipe',
  },
});