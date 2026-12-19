import { defineConfig } from '@playwright/test';

// The journeys, walked in a real browser. `just walk` starts the app on a
// database of the walk's own and names it in BASE_URL.
export default defineConfig({
  testDir: 'tests',
  fullyParallel: false, // a journey's stages run in order
  timeout: 60_000,
  expect: { timeout: 5_000 },
  // The loop reads each stage's result from a CTRF report in the folder it names; one file a walk.
  reporter: process.env.WALK_REPORT_DIR
    ? [['list'], ['./ctrf-reporter.ts', { file: `${process.env.WALK_REPORT_DIR}/walk-${process.pid}.ctrf.json` }]]
    : [['list']],
  use: {
    baseURL: process.env.BASE_URL,
    trace: 'retain-on-failure',
  },
});
