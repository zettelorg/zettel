/**
 * Builds the app into `dist/`: the main process, the two scripts that run before a page, and the screen
 * that chooses a server. A script before a page runs in the sandbox and cannot load a second file, so
 * each of them is one file with everything in it.
 */
import { cp, mkdir, rm } from "node:fs/promises";
import { fileURLToPath } from "node:url";

import { build, type BuildOptions, type BuildResult } from "esbuild";

const desktop = new URL("..", import.meta.url);
const at = (path: string): string => fileURLToPath(new URL(path, desktop));

const common = {
  absWorkingDir: at("."),
  metafile: true as const,
  bundle: true,
  external: ["electron"],
  legalComments: "none",
  logLevel: "warning",
  sourcemap: false,
  target: "es2023",
} satisfies BuildOptions;

/**
 * What ships is the code of this folder, and Electron. A package that came along in a bundle would bring
 * its licence and its own requests with it, and nobody would have decided that.
 */
function onlyOurs({ metafile }: BuildResult<typeof common>): void {
  const others = Object.keys(metafile.inputs).filter((input) => !input.startsWith("src/"));
  if (others.length > 0) throw new Error(`the app would ship code of others: ${others.join(", ")}`);
}

/** The colours of the screen are the ones of the web app. */
const TOKENS = "../web/src/ui/styles/tokens.css";

await rm(at("dist"), { recursive: true, force: true });
await mkdir(at("dist/picker"), { recursive: true });
await Promise.all([
  build({
    ...common,
    entryPoints: [at("src/main/main.ts")],
    outfile: at("dist/main.cjs"),
    platform: "node",
    format: "cjs",
  }).then(onlyOurs),
  // `platform: "browser"`: one of these that asks for a part of Node does not build.
  build({
    ...common,
    entryPoints: {
      bridge: at("src/preload/bridge.ts"),
      "picker-preload": at("src/preload/picker.ts"),
    },
    outdir: at("dist"),
    outExtension: { ".js": ".cjs" },
    platform: "browser",
    format: "cjs",
  }).then(onlyOurs),
  build({
    ...common,
    external: [],
    entryPoints: [at("src/picker/picker.ts")],
    outfile: at("dist/picker/picker.js"),
    platform: "browser",
    format: "iife",
  }).then(onlyOurs),
  cp(at("src/picker/index.html"), at("dist/picker/index.html")),
  cp(at("src/picker/picker.css"), at("dist/picker/picker.css")),
  cp(at(TOKENS), at("dist/picker/tokens.css")),
  cp(at("build/app"), at("dist/icons"), { recursive: true }),
]);
