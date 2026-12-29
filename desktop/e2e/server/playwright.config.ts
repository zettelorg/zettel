import { defineConfig } from "@playwright/test";

/**
 * The tests that drive the app against a real server, which `mise run test:desktop:server` starts beside
 * them. They are not among the others (`../playwright.config.ts`), which bring a stand-in of their own.
 */
export default defineConfig({
  testDir: ".",
  outputDir: "../../test-results",
  forbidOnly: true,
  fullyParallel: false,
  workers: 1,
  retries: 0,
  timeout: 120_000,
  reporter: [["list"]],
});
