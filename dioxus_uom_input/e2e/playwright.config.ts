import { defineConfig, devices } from '@playwright/test';

const PORT = 8095;
const BASE_URL = `http://127.0.0.1:${PORT}`;

export default defineConfig({
  testDir: '.',
  fullyParallel: true,
  workers: 2,
  forbidOnly: false,
  retries: 0,
  reporter: 'list',
  use: {
    baseURL: BASE_URL,
    trace: 'on-first-retry',
  },
  projects: [
    {
      name: 'chromium',
      use: { ...devices['Desktop Chrome'] },
    },
  ],
  webServer: {
    command: `dx build --example demo --platform web --features web && dx serve --example demo --platform web --features web --addr 127.0.0.1 --port ${PORT}`,
    cwd: '..',
    url: BASE_URL,
    reuseExistingServer: true,
    timeout: 180_000,
  },
});