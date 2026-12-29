/**
 * Fetches the program of Electron. The install leaves it out, because no package runs a script of its
 * own there (`pnpm-workspace.yaml`). This runs the script that Electron brings for it: it fetches the
 * version of this package, and compares what it got with the checksums that came with the package.
 */
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const install = fileURLToPath(new URL("../node_modules/electron/install.js", import.meta.url));
const { status } = spawnSync(process.execPath, [install], { stdio: "inherit" });
process.exit(status ?? 1);
