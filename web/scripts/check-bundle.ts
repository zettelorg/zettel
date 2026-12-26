/**
 * `mise run check:bundle`: fails when what `vite build` wrote is over a cap in `bundle-size.ts`.
 * Exit codes as for the ratchets: 0 within the caps, 1 over one, 2 nothing to measure.
 */
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { gzipSync } from "node:zlib";

import { checkBundle } from "./bundle-size.ts";

const dist = join(import.meta.dirname, "../dist");

/** The gzipped size of every script and stylesheet, by its path in `dist`. */
function gzippedSizes(): Map<string, number> {
  const files = readdirSync(dist, { recursive: true, encoding: "utf8" });
  const measured = files.filter((file) => /\.(?:m?js|css)$/.test(file));
  return new Map(
    measured.map((file) => [file, gzipSync(readFileSync(join(dist, file)), { level: 9 }).length]),
  );
}

try {
  const manifest: unknown = JSON.parse(readFileSync(join(dist, ".vite/manifest.json"), "utf8"));
  const { summary, problems } = checkBundle(manifest, gzippedSizes());
  console.log(summary.join("\n"));
  if (problems.length > 0) {
    console.error(`\nThe bundle is too large (gzipped):\n  ${problems.join("\n  ")}`);
    console.error("Load what the first page does not need with import(), or drop a dependency.");
    process.exitCode = 1;
  }
} catch (error) {
  console.error(`check-bundle: ${String(error)}`);
  process.exitCode = 2;
}
