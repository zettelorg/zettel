/**
 * The files of the repository, for the tests of this folder. A file outside this package is read here and
 * nowhere else, and only one that is on the list of what the jobs of the desktop app are run for
 * (`scripts/tested.ts`): for a file that is not on it, CI would leave the test out when the file changes.
 */
import { readFileSync } from "node:fs";

import { tested } from "../scripts/tested.ts";

/** The root of the repository. */
export const REPO = new URL("../../", import.meta.url);

/** A file by its path from the root, with the ends of line that it has in the repository on every system. */
export function fromRepo(path: string): string {
  if (!tested(path)) {
    throw new Error(`${path} is not in TESTED (desktop/scripts/tested.ts), so no test may read it`);
  }
  return readFileSync(new URL(path, REPO), "utf8").replaceAll("\r\n", "\n");
}

/** The text of one job of a workflow: from its name, two spaces in, to the next line that is as far in. */
export function job(text: string, name: string): string {
  const lines = text.split("\n");
  const from = lines.indexOf(`  ${name}:`);
  if (from === -1) throw new Error(`no job ${name}`);
  const rest = lines.slice(from + 1);
  const end = rest.findIndex((line) => /^ {0,2}[^\s#]/.test(line));
  return rest.slice(0, end === -1 ? rest.length : end).join("\n");
}
