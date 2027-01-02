import { Turns } from "../worker/turns";

import type { Grammar } from "./languages";
import type { Answer, Wanted } from "./protocol";
import type { Plain } from "./plain";
import { spawn } from "./spawn";
import type { Token } from "./tokens";

/**
 * How long the worker may answer nothing while it has code, before it is ended. Code of the longest
 * length that is read at all (`read.ts`) takes a grammar 15 ms on a fast machine. Code that is made
 * to take long takes it one to two seconds there, and nobody loses anything by not waiting for that.
 */
export const PATIENCE_MS = 2_000;

/**
 * The code of every text that is only read is read by one worker of its own, in turn
 * (`worker/turns.ts`). It is another worker than the one that draws diagrams, and another line: the
 * two are different files, of which a page fetches only what it shows, and a diagram that takes its
 * eight seconds does not hold the colours of the code back.
 */
const reader = new Turns<Wanted, Answer>({
  spawn,
  keyOf: ({ grammar, code }) => `${grammar}\n${code}`,
  patience: PATIENCE_MS,
});

export interface Asked {
  /** The pieces of the code, or why there are none to be had and it stays as it was typed. */
  colours: Promise<readonly Token[] | Plain>;
  /** Takes the question back while it waits its turn. */
  drop: () => void;
}

/**
 * Asks for the pieces of code that are drawn in a colour of their own. **This is how a text that is
 * only read gets them:** nothing there reads code in the page's thread, whoever wrote it.
 */
export function colours(grammar: Grammar, code: string): Asked {
  const { answer, drop } = reader.ask({ grammar, code });
  return { colours: answer.then((told) => (told.is === "done" ? told.done : told.is)), drop };
}
