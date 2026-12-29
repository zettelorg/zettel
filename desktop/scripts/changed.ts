/**
 * `mise run ci:desktop:changed`, a step of CI: tells the workflow whether the jobs of the desktop app have
 * something to test in this run (`tested.ts`). It needs the commit of the run with its parents, and installs
 * nothing: it imports what Node has.
 */
import { appendFileSync } from "node:fs";

import { ROOT } from "./steps.ts";
import { decide, OUTPUT, repositoryIn } from "./tested.ts";

const { answer, why } = decide(process.env, repositoryIn(ROOT));
process.stdout.write(`${OUTPUT}=${answer}: ${why}\n`);
const output = process.env["GITHUB_OUTPUT"] ?? "";
if (output !== "") appendFileSync(output, `${OUTPUT}=${answer}\n`);
