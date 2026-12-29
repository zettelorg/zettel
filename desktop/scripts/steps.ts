/** What the scripts of this folder share: where things are, and how a step is run. */
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

/** The folder of this package, and the root of the repository above it. */
export const DESKTOP = fileURLToPath(new URL("..", import.meta.url));
export const ROOT = fileURLToPath(new URL("../..", import.meta.url));

const VERSION = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;

/**
 * The version of this build. A release is packaged with `ZETTEL_VERSION` from its git tag, as the server
 * is; the version in package.json says nothing.
 */
export function version(): string {
  const given = process.env["ZETTEL_VERSION"] ?? "";
  if (given === "") return "0.0.0-dev";
  if (!VERSION.test(given)) throw new Error(`ZETTEL_VERSION is no version: ${given}`);
  return given;
}

/** How a step ended: its code, and what it wrote if that was asked for. */
export interface Ended {
  readonly code: number | null;
  readonly out: string;
}

interface How {
  readonly cwd?: string;
  readonly env?: NodeJS.ProcessEnv;
  /** Keep what the step writes instead of showing it. */
  readonly quiet?: boolean;
  /** How long the step may take, in milliseconds. One that takes longer is ended, and has no code. */
  readonly within?: number;
}

/** Runs a program and waits for its end. */
export function run(program: string, given: readonly string[], how: How = {}): Promise<Ended> {
  return new Promise((resolve, reject) => {
    const child = spawn(program, given, {
      cwd: how.cwd ?? DESKTOP,
      env: how.env ?? process.env,
      stdio: how.quiet === true ? ["ignore", "pipe", "inherit"] : "inherit",
    });
    const out: Buffer[] = [];
    child.stdout?.on("data", (part: Buffer) => out.push(part));
    const late =
      how.within === undefined ? null : setTimeout(() => child.kill("SIGKILL"), how.within);
    child.on("error", reject);
    child.on("close", (code) => {
      if (late !== null) clearTimeout(late);
      resolve({ code, out: Buffer.concat(out).toString("utf8") });
    });
  });
}

/** Runs a step that has to succeed. */
export async function must(
  program: string,
  given: readonly string[],
  how: How = {},
): Promise<string> {
  const { code, out } = await run(program, given, how);
  if (code !== 0) throw new Error(`${program} ${given.join(" ")} ended with ${String(code)}`);
  return out;
}

/** Runs one of the scripts of this folder with the Node that runs this one. */
export function script(
  name: string,
  given: readonly string[] = [],
  how: How = {},
): Promise<string> {
  return must(process.execPath, [`${DESKTOP}scripts/${name}.ts`, ...given], how);
}

/** The systems that the app is packaged for. */
export type System = "linux" | "darwin" | "win32";

/** The system this runs on, if it is one of them. */
export function system(): System {
  const { platform } = process;
  if (platform === "linux" || platform === "darwin" || platform === "win32") return platform;
  throw new Error(`the app is not made for ${platform}`);
}
