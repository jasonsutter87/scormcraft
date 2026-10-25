import { defineConfig } from '@playwright/test';

export const BASE = 'http://127.0.0.1:8095';

export default defineConfig({
  testDir: './tests',
  // One server, one account: specs share courses, so run one at a time.
  workers: 1,
  timeout: 60_000,
  expect: { timeout: 10_000 },
  reporter: [['list'], ['html', { open: 'never' }]],
  globalSetup: './setup.ts',
  use: {
    // Never a visible window: tests run while people work.
    headless: true,
    baseURL: BASE,
    storageState: '.auth.json',
    viewport: { width: 1440, height: 900 },
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
  },
  webServer: {
    command: './serve.sh',
    url: `${BASE}/healthz`,
    reuseExistingServer: false,
    timeout: 30_000,
  },
});
