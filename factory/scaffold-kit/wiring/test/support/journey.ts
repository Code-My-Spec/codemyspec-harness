import { execSync } from 'node:child_process';
import { test as base, expect } from '@playwright/test';

// Every test starts on an empty app: RESET_CMD (bin/journeys sets it) empties the database while the app serves.
export const test = base.extend<{ emptied: void }>({
  emptied: [
    async ({}, use) => {
      if (process.env.RESET_CMD) execSync(process.env.RESET_CMD, { stdio: 'pipe' });
      await use();
    },
    { auto: true },
  ],
});

export { expect };
