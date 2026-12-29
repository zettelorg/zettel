/**
 * Fetches the program of Electron. The install leaves it out, because no package runs a script of its
 * own there (`pnpm-workspace.yaml`). This runs the script that Electron brings for it: it fetches the
 * version of this package, and compares what it got with the checksums that came with the package
 * (`checksums.ts` says what else goes by them).
 */
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

/** With one of these set, the script would take the checksums from where it takes the program. */
const ELSEWHERE = ["electron_use_remote_checksums", "npm_config_electron_use_remote_checksums"];

const install = fileURLToPath(new URL("../node_modules/electron/install.js", import.meta.url));
const env = Object.fromEntries(
  Object.entries(process.env).filter(([name]) => !ELSEWHERE.includes(name)),
);
const { status } = spawnSync(process.execPath, [install], { stdio: "inherit", env });
process.exit(status ?? 1);
