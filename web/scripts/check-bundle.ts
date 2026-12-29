/**
 * `mise run check:bundle`: fails when what `vite build` wrote is over a cap in `bundle-size.ts`.
 * Exit codes as for the ratchets: 0 within the caps, 1 over one, 2 nothing to measure.
 */
import { readdirSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { brotliCompressSync, gzipSync } from "node:zlib";

import { buildOf } from "./build-id.ts";
import { checkBundle, withSteadyNames } from "./bundle-size.ts";

const dist = join(import.meta.dirname, "../dist");

/**
 * WebAssembly in brotli, which every browser that runs it accepts, and everything else gzipped,
 * with the names in it as `withSteadyNames` makes them.
 */
function compressed(file: string, names: ReadonlySet<string>, build: string): Buffer {
  const bytes = readFileSync(join(dist, file));
  if (file.endsWith(".wasm")) return brotliCompressSync(bytes);
  return gzipSync(withSteadyNames(bytes.toString("utf8"), names, build), { level: 9 });
}

/** The compressed size of every script, stylesheet and WebAssembly file, by its path in `dist`. */
function compressedSizes(): Map<string, number> {
  const files = readdirSync(dist, { recursive: true, encoding: "utf8" });
  const names = new Set(files.map((file) => basename(file)));
  const build = buildOf();
  const measured = files.filter((file) => /\.(?:m?js|css|wasm)$/.test(file));
  return new Map(measured.map((file) => [file, compressed(file, names, build).length]));
}

try {
  const manifest: unknown = JSON.parse(readFileSync(join(dist, ".vite/manifest.json"), "utf8"));
  const { summary, problems } = checkBundle(manifest, compressedSizes());
  console.log(summary.join("\n"));
  if (problems.length > 0) {
    console.error(`\nThe bundle is too large (compressed):\n  ${problems.join("\n  ")}`);
    console.error("Load what the first page does not need with import(), or drop a dependency.");
    process.exitCode = 1;
  }
} catch (error) {
  console.error(`check-bundle: ${String(error)}`);
  process.exitCode = 2;
}
