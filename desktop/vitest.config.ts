import { defineConfig } from "vitest/config";

/** The tests that need no window: what is decided in `src/`, and the settings of this package. */
export default defineConfig({
  test: {
    environment: "node",
    include: ["src/**/*.test.ts", "tooling/**/*.test.ts", "scripts/**/*.test.ts"],
  },
});
