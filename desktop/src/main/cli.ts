/** What the program was started for, and the switches it does not start with. */

/** How the systems know the app. On Windows a notification is shown for the app of this name. */
export const APP_ID = "io.github.zettelorg.zettel";
/** The program of the installed app on Linux and on Windows. On Linux a person can type it. */
export const PROGRAM = "zettel-desktop";
/** The argument that asks for quick capture. */
export const CAPTURE = "--capture";

/** What a start asks for. A second start hands this to the app that runs already. */
export type Start =
  /** Show the app. */
  | "open"
  /** Show quick capture. */
  | "capture"
  /** Print the version and end. */
  | "version";

const ASKS: Readonly<Record<string, Start>> = { [CAPTURE]: "capture", "--version": "version" };

/** Reads the arguments. Whatever is not one of ours is Chromium's to read, or nobody's. */
export function startOf(argv: readonly string[]): Start {
  for (const argument of argv) {
    const asked = Object.hasOwn(ASKS, argument) ? ASKS[argument] : undefined;
    if (asked !== undefined) return asked;
  }
  return "open";
}

/** What a second start handed over, read again: it comes from another process. */
export function startHandedOver(given: unknown): Start {
  if (typeof given !== "object" || given === null || !("start" in given)) return "open";
  return given.start === "capture" ? "capture" : "open";
}

/**
 * Switches of Chromium that take away a wall between a page and this computer. The app does not start with
 * one of them, so that nobody runs it for long without noticing, by a launcher that somebody changed.
 */
const WALLS = [
  "no-sandbox",
  "disable-seccomp-filter-sandbox",
  "disable-gpu-sandbox",
  "disable-web-security",
  "ignore-certificate-errors",
  "ignore-certificate-errors-spki-list",
  "allow-running-insecure-content",
  "disable-site-isolation-trials",
] as const;

/** Switches by which another program steers the app. A packaged app takes none of them. */
const STEERING = ["remote-debugging-port", "remote-debugging-pipe"] as const;

/** The switches that were given and that the app refuses to start with. */
export function refusedSwitches(given: (name: string) => boolean, packaged: boolean): string[] {
  const refused: readonly string[] = packaged ? [...WALLS, ...STEERING] : WALLS;
  return refused.filter(given);
}
