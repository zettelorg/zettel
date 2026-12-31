import { fileURLToPath } from "node:url";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";

import { buildOf } from "./scripts/build-id.ts";
import { type BuiltFile, loadedWith } from "./scripts/loaded-with.ts";

/**
 * `vite build` writes `dist/`, which `zettel-server` embeds with rust-embed when
 * built with `--features embed-ui`. `base: "/"` keeps deep links working on a
 * hard refresh behind the server's SPA fallback.
 *
 * In dev, `/api` is proxied to the Rust server (`mise run dev:server`).
 */
const apiTarget = process.env["ZETTEL_API_URL"] ?? "http://127.0.0.1:8080";

/**
 * In the place of ProseMirror's history, which the editor does not have, and which one import of
 * `@tiptap/core` would bring into its first file: see the module itself.
 */
const noHistory = fileURLToPath(new URL("src/editor/noHistory.ts", import.meta.url));

/** In the place of ProseMirror's commands for lists, for the same reason: see the module itself. */
const noLists = fileURLToPath(new URL("src/editor/noLists.ts", import.meta.url));

/** In the place of three modules of Yjs' library, for the same reason: see the module itself. */
const plainLib0 = fileURLToPath(new URL("src/editor/plainLib0.ts", import.meta.url));

/**
 * What the first file holds besides the entry and all that it imports: what every form and every
 * notice is drawn with, and what every screen asks the server for a list with, with all that those
 * import. No line of the entry asks for them, but each screen that somebody sees first has a form, a
 * notice or a list, and apart they would be a few small files more for each: the quick note and the
 * page of a visitor have a cap of their own that says so (`scripts/bundle-size.ts`).
 */
const inFirstToo = [
  "/src/api/list.ts",
  "/@tanstack/react-query/build/modern/useQuery.js",
  "/src/ui/tones.ts",
  "/@base-ui/utils/useId.mjs",
  "/@base-ui/react/internals/useOpenChangeComplete.mjs",
  "/@base-ui/react/internals/resolveRenderedId.mjs",
  "/@base-ui/react/internals/createBaseUIEventDetails.mjs",
  "/@base-ui/react/internals/reason-parts.mjs",
];

/**
 * What somebody reads blocks with where nothing is written: a visitor with a public link, an older
 * version of a page, a comment. With it are the two small things that only the first two of those
 * use besides. Left to itself the bundler puts together what the same screens load, so a third
 * reader of blocks cuts those two off into files of their own, which a visitor then fetches one by
 * one, and the next reader cuts again. Named here, they are one file whoever reads. Nothing that
 * these import comes with them, and the parts of a block that are fetched when one is shown stay
 * files of their own.
 *
 * Whoever else imports one of these loads all of them: a screen that every page shows asks for
 * its lists without `infiniteQueryOptions` (`features/comments/queries.ts`).
 */
const readersShare = [
  "/src/features/blocks/address.ts",
  "/src/features/blocks/block.tsx",
  "/src/features/blocks/blocks.css",
  "/src/features/blocks/blocks.tsx",
  "/src/features/blocks/drawn.tsx",
  "/src/features/blocks/folds.tsx",
  "/src/features/blocks/inline.tsx",
  "/src/features/blocks/leaves.tsx",
  "/src/features/blocks/link-leaves.tsx",
  "/src/features/blocks/looks.ts",
  "/src/features/blocks/parts.css",
  "/src/features/blocks/scroll-stop.tsx",
  "/src/features/blocks/shown.tsx",
  "/src/features/blocks/waiting.tsx",
  "/lucide-react/dist/esm/icons/chevron-left.mjs",
  "/@tanstack/react-query/build/modern/infiniteQueryOptions.js",
];

/** The ones that no module of the build was. A file that is renamed, here or in a library, leaves one. */
const nobodys = new Set([...inFirstToo, ...readersShare]);

/** Whether a module is one of `files`, which are then known to be somebody's. */
function isOneOf(files: readonly string[], id: string): boolean {
  const named = files.find((file) => id.endsWith(file));
  if (named !== undefined) nobodys.delete(named);
  return named !== undefined;
}

const isInFirst = (id: string): boolean => isOneOf(inFirstToo, id) || id.endsWith("/src/main.tsx");

/**
 * A visitor with a public link has no account and writes nothing. The page that starts with
 * `VISITOR` loads no code of comments on top of what every first screen loads (`EVERYBODY`).
 */
const EVERYBODY = "/index.html";
const VISITOR = "/src/features/visitor/app.tsx";
const notForVisitors = ["/src/features/comments/", "/src/editor/comment/"];

/**
 * Stops a build in which a name of `inFirstToo` or of `readersShare` is nobody's any more, and one
 * in which a visitor would load a file with something of `notForVisitors` in it.
 */
const namedFiles: Plugin = {
  name: "zettel:named-files",
  apply: "build",
  generateBundle(_options, bundle) {
    if (nobodys.size > 0) {
      this.error(`vite.config.ts: no module of the build is ${[...nobodys].join(" or ")}`);
    }
    const files = new Map(
      Object.values(bundle).flatMap((file): [string, BuiltFile][] => {
        if (file.type !== "chunk") return [];
        const { fileName, modules, imports, facadeModuleId: starts } = file;
        return [[fileName, { modules: Object.keys(modules), imports, starts }]];
      }),
    );
    const first = new Set(loadedWith(files, EVERYBODY));
    const theirs = loadedWith(files, VISITOR).filter(
      (id) => !first.has(id) && notForVisitors.some((part) => id.includes(part)),
    );
    if (theirs.length > 0) {
      this.error(`vite.config.ts: a visitor with a public link would load ${theirs.join(", ")}`);
    }
  },
};

const build = buildOf();

/** For the server, which tells an open tab by it whether it has another app by now (`Info.ui`). */
const buildFile: Plugin = {
  name: "zettel:build-file",
  apply: "build",
  generateBundle() {
    this.emitFile({ type: "asset", fileName: "build.txt", source: build });
  },
};

/** The library names the third of them by its file, from beside it, where no alias finds it. */
const plainEnvironment: Plugin = {
  name: "zettel:plain-environment",
  apply: "build",
  enforce: "pre",
  resolveId(source, importer) {
    const isInside = source === "./environment.js" && importer?.includes("/lib0/") === true;
    return isInside || source === "lib0/environment" ? plainLib0 : null;
  },
};

export default defineConfig({
  base: "/",
  define: { __ZETTEL_BUILD__: JSON.stringify(build) },
  plugins: [react(), tailwindcss(), namedFiles, buildFile, plainEnvironment],
  resolve: {
    alias: {
      // The same alias as `paths` in tsconfig.app.json.
      "@": fileURLToPath(new URL("src", import.meta.url)),
      "@tiptap/pm/history": noHistory,
      "prosemirror-history": noHistory,
      "@tiptap/pm/schema-list": noLists,
      "prosemirror-schema-list": noLists,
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
      // The entry and all that it imports are one file, `inFirstToo` with them. Left to itself the
      // bundler cuts them into as many as there are sets of screens that share a part of them, and
      // cuts anew with every screen that is added: each cut is another request, and bytes that
      // compress worse apart. `readersShare` are one file for the same reason, and only they.
      output: {
        codeSplitting: {
          groups: [
            { name: "first", test: isInFirst },
            {
              name: "blocks",
              test: (id) => isOneOf(readersShare, id),
              includeDependenciesRecursively: false,
            },
          ],
        },
      },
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
