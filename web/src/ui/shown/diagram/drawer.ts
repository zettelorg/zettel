import { Turns } from "../worker/turns";

import type { Answer, Wanted } from "./protocol";
import { spawn } from "./spawn";

/**
 * How long the worker may answer nothing while it has a source, before it is ended. The diagrams
 * that our tests draw take a tenth of a second on a fast machine, one of 300 boxes less, and the
 * largest that were tried in earnest under two seconds; a slow phone takes some four times as long.
 * A source that is made to take long takes minutes.
 */
export const PATIENCE_MS = 8_000;

/**
 * Every diagram of this tab is drawn by one worker, in turn (`worker/turns.ts`). A source that was
 * ended is the same source in other colours, too.
 */
export const drawer = new Turns<Wanted, Answer>({
  spawn,
  keyOf: ({ source }) => source,
  patience: PATIENCE_MS,
});
