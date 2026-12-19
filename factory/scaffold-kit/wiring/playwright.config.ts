import { defineConfig } from '@playwright/test';

// The app under test is started here, on a port and database of its own (bin/journeys sets them), and stopped
// after. One worker: the app is one database, emptied before each test, so tests take turns.
const port = process.env.PORT ?? '4100';
const out = process.env.JOURNEYS_OUT ?? 'test-results';

export default defineConfig({
  testDir: 'test/journeys',
  outputDir: `${out}/playwright`,
  fullyParallel: false,
  workers: 1,
  retries: 0,
  forbidOnly: true,
  timeout: 60_000,
  expect: { timeout: 5_000 },
  // CTRF is what the build line reads: each test's name, pass or fail, and what it failed with.
  reporter: [['list'], ['./test/support/ctrf-reporter.ts', { file: `${out}/journeys.ctrf.json` }]],
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    actionTimeout: 10_000,
    trace: 'retain-on-failure',
    // The demo is Playwright's own recording: one video a stage, in the output folder.
    video: process.env.JOURNEYS_VIDEO ? 'on' : 'off',
  },
  webServer: {
    command: 'mix phx.server',
    url: `http://127.0.0.1:${port}`,
    reuseExistingServer: false,
    timeout: 120_000,
    stdout: 'ignore',
    stderr: 'pipe',
  },
});
