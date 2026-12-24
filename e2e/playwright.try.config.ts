import { defineConfig, devices } from '@playwright/test';

// The studio with no server (tryscormcraft.com/try), in the three browser
// engines. Build it first: scripts/build-try.sh
const PORT = process.env.E2E_TRY_PORT ?? '8096';

export default defineConfig({
  testDir: './try',
  workers: 1,
  timeout: 120_000,
  expect: { timeout: 20_000 },
  reporter: [['list'], ['html', { open: 'never' }]],
  use: {
    headless: true,
    // A missing button fails here, not after the whole test's time.
    actionTimeout: 15_000,
    baseURL: `http://127.0.0.1:${PORT}`,
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
  },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'], viewport: { width: 1440, height: 900 } } },
    { name: 'firefox', use: { ...devices['Desktop Firefox'], viewport: { width: 1440, height: 900 } } },
    { name: 'webkit', use: { ...devices['Desktop Safari'], viewport: { width: 1440, height: 900 } } },
  ],
  webServer: {
    command: 'node try/serve.mjs',
    env: { E2E_TRY_PORT: PORT },
    url: `http://127.0.0.1:${PORT}/try/`,
    reuseExistingServer: false,
  },
});
