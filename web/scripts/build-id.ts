import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

/**
 * One text per state of the sources, the same on every machine: the UI drops what an earlier build
 * saved in the browser (`src/lib/build.ts`), since any change may have changed what it means.
 */
export function buildOf(): string {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const sources = readdirSync(`${root}src`, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => `${entry.parentPath}/${entry.name}`.slice(root.length));
  const hash = createHash("sha256");
  for (const file of ["package.json", "pnpm-lock.yaml", ...sources.sort()]) {
    hash.update(file).update(readFileSync(`${root}${file}`));
  }
  return hash.digest("hex").slice(0, 16);
}
