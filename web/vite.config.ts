import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

/**
 * `vite build` writes `dist/`, which `zettel-server` embeds with rust-embed when
 * built with `--features embed-ui`. `base: "/"` keeps deep links working on a
 * hard refresh behind the server's SPA fallback.
 *
 * In dev, `/api` is proxied to the Rust server (`mise run dev:server`).
 */
const apiTarget = process.env["ZETTEL_API_URL"] ?? "http://127.0.0.1:8080";

/**
 * One text per state of the sources, the same on every machine: the UI drops what an earlier build
 * saved in the browser (`src/lib/build.ts`), since any change may have changed what it means.
 */
function buildOf(): string {
  const root = fileURLToPath(new URL(".", import.meta.url));
  const sources = readdirSync(`${root}src`, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => `${entry.parentPath}/${entry.name}`.slice(root.length));
  const hash = createHash("sha256");
  for (const file of ["package.json", "pnpm-lock.yaml", ...sources.sort()]) {
    hash.update(file).update(readFileSync(`${root}${file}`));
  }
  return hash.digest("hex").slice(0, 16);
}

/**
 * In the place of ProseMirror's history, which the editor does not have, and which one import of
 * `@tiptap/core` would bring into its first file: see the module itself.
 */
const noHistory = fileURLToPath(new URL("src/editor/noHistory.ts", import.meta.url));

/** In the place of two modules of Yjs' library, for the same reason: see the module itself. */
const plainLib0 = fileURLToPath(new URL("src/editor/plainLib0.ts", import.meta.url));

export default defineConfig({
  base: "/",
  define: { __ZETTEL_BUILD__: JSON.stringify(buildOf()) },
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      // The same alias as `paths` in tsconfig.app.json.
      "@": fileURLToPath(new URL("src", import.meta.url)),
      "@tiptap/pm/history": noHistory,
      "prosemirror-history": noHistory,
      "lib0/dom": plainLib0,
      "lib0/logging": plainLib0,
    },
  },
  server: {
    proxy: {
      // `ws` forwards WebSocket upgrades. `changeOrigin: false` keeps the browser's `Host`, so
      // the server sees the same host and `Origin` as it does in production.
      "/api": { target: apiTarget, changeOrigin: false, ws: true },
      // The empty page in which a block shows its HTML.
      "/sandbox": { target: apiTarget, changeOrigin: false },
    },
  },
  // A worker is cut into files as the page is. The library that draws diagrams is in one, and of its
  // many kinds a reader fetches the one that a diagram is of: as one file it would be all of them.
  worker: { format: "es" },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    sourcemap: false,
    // `dist/.vite/manifest.json` says which chunk imports which, for checks on the bundle's size.
    manifest: true,
    // No `data:` URLs: the server's Content-Security-Policy refuses them for fonts.
    assetsInlineLimit: 0,
    rolldownOptions: {
      // The entry and all that it imports are one file. Left to itself the bundler cuts them into
      // as many as there are sets of screens that share a part of them, and cuts anew with every
      // screen that is added: each cut is another request, and bytes that compress worse apart.
      output: { codeSplitting: { groups: [{ name: "first", test: /\/src\/main\.tsx$/ }] } },
    },
  },
  test: {
    projects: [
      {
        extends: true,
        test: {
          name: "ui",
          environment: "jsdom",
          setupFiles: ["./src/test/setup.ts"],
          include: ["src/**/*.{test,spec}.{ts,tsx}"],
          css: false,
          // Longer than one wait in a test may take (src/test/setup.ts), or that would never be named.
          testTimeout: 60_000,
          // A test that ends waits for the code that it has asked for (src/test/setup.ts). The first
          // time in a file, that code takes as long to arrive as a first test takes.
          hookTimeout: 60_000,
        },
      },
      {
        // Tests of the lint and compiler configuration, of build scripts and of files outside web/.
        extends: true,
        test: {
          name: "tooling",
          environment: "node",
          include: ["{tooling,scripts}/**/*.test.ts"],
          // Each case type-checks a module; the first one also loads the project.
          testTimeout: 120_000,
        },
      },
    ],
  },
});
