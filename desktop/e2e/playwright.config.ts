import { defineConfig } from "@playwright/test";

/**
 * The tests that start the app and drive it: `pnpm test:app` builds the app first and gives them a
 * screen that is nobody's. One app at a time, because each asks the system for the same shortcut.
 *
 * Those of `server/` need a real server beside them, and have a file like this one of their own.
 */
export default defineConfig({
  testDir: ".",
  testIgnore: "server/**",
  outputDir: "../test-results",
  forbidOnly: true,
  fullyParallel: false,
  workers: 1,
  retries: 0,
  timeout: 60_000,
  // A new window is a new process, and a machine of CI may take seconds to start one. This is how long a
  // test waits for what it expects, and no test that passes takes longer for it.
  expect: { timeout: 20_000 },
  // When the app does not start at all, every test waits for it to the end of its time, and the job would
  // end before anything is said. A few failures tell as much as all of them.
  maxFailures: 5,
  reporter: [["list"]],
});
