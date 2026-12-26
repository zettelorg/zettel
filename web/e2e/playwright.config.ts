import { defineConfig, devices } from "@playwright/test";

import { ORIGIN } from "./support/app.ts";

/** Read in the container that `scripts/ci/e2e.sh` starts, once for each spec file. */
export default defineConfig({
  outputDir: "../test-results",
  forbidOnly: true,
  // The tests of a file share one server and one database, so they run in order.
  workers: 1,
  reporter: [["list"], ["./support/all-passed.ts"]],
  use: {
    ...devices["Desktop Chrome"],
    baseURL: ORIGIN,
    // Turns the transitions off, so that nothing is measured or clicked half way through one.
    contextOptions: { reducedMotion: "reduce" },
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
});
