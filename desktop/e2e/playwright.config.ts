import { defineConfig } from "@playwright/test";

/**
 * The tests that start the app and drive it: `pnpm test:app` builds the app first and gives them a
 * screen that is nobody's. One app at a time, because each asks the system for the same shortcut.
 */
export default defineConfig({
  testDir: ".",
  outputDir: "../test-results",
  forbidOnly: true,
  fullyParallel: false,
  workers: 1,
  retries: 0,
  timeout: 60_000,
  reporter: [["list"]],
});
