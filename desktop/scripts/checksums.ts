/**
 * The checksum of every file of the pinned Electron, as its package of npm brings them, which the lockfile
 * holds by a checksum of its own. Both ways by which the program is fetched compare what they got, or what
 * they kept from an earlier time, with these: Electron's own installer for the tests (`electron.ts`), and
 * electron-builder for the packages (`packaging.ts`). So what is packed is the archive that was tested, and
 * none is taken on the word of the place that it was fetched from.
 */
import { readFileSync } from "node:fs";

const SHA256 = /^[0-9a-f]{64}$/;

export function electronChecksums(): Record<string, string> {
  const brought: unknown = JSON.parse(
    readFileSync(new URL("../node_modules/electron/checksums.json", import.meta.url), "utf8"),
  );
  if (typeof brought !== "object" || brought === null) {
    throw new Error("the package of Electron brings no checksums");
  }
  const sums: Record<string, string> = {};
  for (const [file, sum] of Object.entries(brought)) {
    if (typeof sum !== "string" || !SHA256.test(sum)) {
      throw new Error(`the package of Electron has no checksum for ${file}`);
    }
    sums[file] = sum;
  }
  return sums;
}
