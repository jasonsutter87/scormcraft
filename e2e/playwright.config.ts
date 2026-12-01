import { defineConfig } from '@playwright/test';

// A spare port (E2E_PORT) lets the suite run beside another copy of itself.
const PORT = process.env.E2E_PORT ?? '8095';
export const BASE = `http://127.0.0.1:${PORT}`;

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
    launchOptions: { executablePath: process.env.E2E_CHROMIUM || undefined },
    baseURL: BASE,
    storageState: '.auth.json',
    viewport: { width: 1440, height: 900 },
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
  },
  webServer: {
    command: './serve.sh',
    env: { E2E_PORT: PORT },
    url: `${BASE}/healthz`,
    reuseExistingServer: false,
    timeout: 30_000,
  },
});
